use crate::{
    enablement_broker::EnablementBroker,
    wire::{self, Reply},
};
use std::sync::{Arc, Mutex};

#[cfg(test)]
#[path = "enablement_router_tests.rs"]
mod tests;

/// Stable Tauri state. In-flight requests own their captured broker across awaits.
pub(crate) struct EnablementRouter {
    state: Mutex<Route>,
}
struct Route {
    current: Arc<EnablementBroker>,
    stopping: bool,
    controlled_replacement: bool,
}

pub(crate) struct ControlledReplacement {
    router: Arc<EnablementRouter>,
}
impl Drop for ControlledReplacement {
    fn drop(&mut self) {
        let mut state = self.router.state.lock().unwrap_or_else(|e| e.into_inner());
        state.controlled_replacement = false;
    }
}

impl EnablementRouter {
    pub(crate) fn new(broker: Arc<EnablementBroker>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(Route {
                current: broker,
                stopping: false,
                controlled_replacement: false,
            }),
        })
    }
    pub(crate) fn capture(&self) -> Arc<EnablementBroker> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .current
            .clone()
    }
    /// Only the native campaign may authorize the intentional windowless interval.
    pub(crate) fn begin_controlled_replacement(
        self: &Arc<Self>,
        retired: &Arc<EnablementBroker>,
    ) -> Reply<ControlledReplacement> {
        if !retired.cleanup_succeeded() {
            return Err(wire::error(
                "denied",
                "Drain the retired broker before window replacement",
            ));
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.stopping || state.controlled_replacement || !Arc::ptr_eq(&state.current, retired) {
            return Err(wire::error(
                "closed",
                "Controlled replacement is not available",
            ));
        }
        state.controlled_replacement = true;
        Ok(ControlledReplacement {
            router: self.clone(),
        })
    }
    /// Native campaign only; the caller also drains settings/registry and destroys old documents.
    pub(crate) fn replace(
        &self,
        retired: &Arc<EnablementBroker>,
        fresh: Arc<EnablementBroker>,
    ) -> Reply<()> {
        if !retired.cleanup_succeeded() {
            return Err(wire::error(
                "denied",
                "Drain the retired broker before replacement",
            ));
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.stopping || !Arc::ptr_eq(&state.current, retired) {
            return Err(wire::error(
                "closed",
                "Router is stopping or the expected broker changed",
            ));
        }
        let old = std::mem::replace(&mut state.current, fresh);
        drop(state);
        drop(old);
        Ok(())
    }
    pub(crate) fn stop_admission(&self) {
        self.stop_for_exit(Some(0), false);
    }
    pub(crate) fn stop_for_exit(&self, code: Option<i32>, windowless: bool) {
        let broker = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            // Last-window closure has no exit code. Explicit native exit requests
            // must still retire the route, even during a controlled transition.
            if code.is_none() && windowless && state.controlled_replacement {
                return;
            }
            state.stopping = true;
            state.current.clone()
        };
        broker.stop_admission();
    }
}
