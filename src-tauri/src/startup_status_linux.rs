//! Internal GTK status operations. No startup path constructs a status view yet.
use crate::plugin_management::{
    session_close::{
        core::{Core, Effect, NativeAction, NativeBinding, Presentation},
        transport::{ControlCalls, Delivery},
    },
    Clock, ProtocolError,
};
use gtk::prelude::*;
use webkit2gtk::{glib::WeakRef, WebView, WebViewExt};

const LABEL: &str = "session-close-status";
const URL: &str = "tauri://localhost/close-status.html";

/// Kept on the GTK thread. The caller must have installed the native navigation
/// policy before loading the fixed entry, and must revoke on uncertainty.
pub(super) struct StatusView {
    view: WeakRef<WebView>,
    native: WeakRef<gtk::ApplicationWindow>,
    binding: NativeBinding,
    destroy_requested: bool,
}

impl StatusView {
    pub(super) fn bind_loaded(
        window: &tauri::Window,
        view: &WebView,
        binding: NativeBinding,
    ) -> Result<Self, ProtocolError> {
        let native = window
            .gtk_window()
            .map_err(|_| ProtocolError::Unavailable)?;
        if window.label() != LABEL || !Self::matches_entry(view, &native) {
            return Err(ProtocolError::Unavailable);
        }
        Ok(Self {
            view: view.downgrade(),
            native: native.downgrade(),
            binding,
            destroy_requested: false,
        })
    }

    fn matches_entry(view: &WebView, native: &gtk::ApplicationWindow) -> bool {
        !native.in_destruction()
            && view.toplevel().as_ref() == Some(native.upcast_ref::<gtk::Widget>())
            && view.uri().as_deref() == Some(URL)
    }

    pub(super) fn read<C: Clock>(
        &self,
        caller: &WebView,
        calls: &ControlCalls,
        core: &mut Core<C>,
        raw: &[u8],
    ) -> Result<Delivery, ProtocolError> {
        let native = self.native.upgrade().ok_or(ProtocolError::Unavailable)?;
        if self.destroy_requested
            || self.view.upgrade().as_ref() != Some(caller)
            || !Self::matches_entry(caller, &native)
        {
            return Err(ProtocolError::Unavailable);
        }
        calls.read_only_status(core, &self.binding, raw)
    }

    pub(super) fn show<C: Clock>(
        &self,
        core: &mut Core<C>,
        presentation: &Presentation,
    ) -> Result<Vec<Effect>, ProtocolError> {
        let native = self.native.upgrade().ok_or(ProtocolError::Unavailable)?;
        let view = self.view.upgrade().ok_or(ProtocolError::Unavailable)?;
        if self.destroy_requested || !Self::matches_entry(&view, &native) {
            return Err(ProtocolError::Unavailable);
        }
        core.check_status_presentation(presentation, &self.binding)?;
        native.show();
        core.status_presented(
            presentation,
            &self.binding,
            native.is_visible() && native.is_mapped(),
        )
    }

    /// Use from this window's native CloseRequested handler, which must prevent
    /// the default close. This path has no Core or host-cleanup access.
    pub(super) fn hide_on_close(&self) -> Result<(), ProtocolError> {
        let native = self.native.upgrade().ok_or(ProtocolError::Unavailable)?;
        native.hide();
        if native.is_visible() || native.is_mapped() {
            return Err(ProtocolError::Unavailable);
        }
        Ok(())
    }

    pub(super) fn retire<C: Clock>(
        &mut self,
        core: &mut Core<C>,
        effect: Effect,
        window: &tauri::Window,
    ) -> Result<(), ProtocolError> {
        let native = window
            .gtk_window()
            .map_err(|_| ProtocolError::Unavailable)?;
        if self.destroy_requested || self.native.upgrade().as_ref() != Some(&native) {
            return Err(ProtocolError::Unavailable);
        }
        let NativeAction::DestroyStatus { binding } = core.dispatch(effect)? else {
            return Err(ProtocolError::InvalidInput);
        };
        if !self.binding.matches(&binding, binding.document()) {
            return Err(ProtocolError::Stale);
        }
        self.destroy_requested = true;
        let success = window.destroy().is_ok();
        core.status_destroy_requested(&self.binding, success)?;
        if !success {
            return Err(ProtocolError::Unavailable);
        }
        Ok(())
    }

    /// Call only from the Destroyed callback captured for this exact registration.
    pub(super) fn destroyed<C: Clock>(
        &self,
        core: &mut Core<C>,
    ) -> Result<Vec<Effect>, ProtocolError> {
        core.status_destroyed(&self.binding)
    }
}
