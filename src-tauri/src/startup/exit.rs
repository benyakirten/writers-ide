use crate::plugin_management::{
    lifecycle::{CloseTag, Effect as ModelEffect, ExitPermit},
    session_close::core::{Core, Effect, NativeAction},
    Clock,
};

// Labels only check the inventory. The GTK adapter separately checks the
// registered incarnations before requesting destruction.
pub(super) fn exact_inventory<'a>(
    labels: impl Iterator<Item = &'a str>,
    workspace: &str,
    status: Option<&str>,
) -> bool {
    let mut workspace_seen = false;
    let mut status_seen = false;
    for label in labels {
        if label == workspace && !workspace_seen {
            workspace_seen = true;
        } else if Some(label) == status && !status_seen {
            status_seen = true;
        } else {
            return false;
        }
    }
    workspace_seen && status_seen == status.is_some()
}

pub(super) fn one_effect(effects: Vec<Effect>) -> Result<Effect, ()> {
    let mut effects = effects.into_iter();
    if effects.len() != 1 {
        return Err(());
    }
    effects.next().ok_or(())
}

pub(crate) fn dispatch_exit<C: Clock>(
    core: &mut Core<C>,
    effects: Vec<Effect>,
    tag: &CloseTag,
) -> Result<ExitPermit, ()> {
    match core.dispatch(one_effect(effects)?) {
        Ok(NativeAction::Lifecycle(ModelEffect::Exit { permit }))
            if &permit.tag == tag && !permit.unfinished_cleanup =>
        {
            Ok(permit)
        }
        _ => Err(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_requires_the_workspace_and_only_the_optional_registered_status() {
        for (labels, status, expected) in [
            (&["workspace"][..], None, true),
            (&["workspace", "status"][..], None, false),
            (&["status", "workspace"][..], Some("status"), true),
            (&["workspace"][..], Some("status"), false),
            (&["status"][..], Some("status"), false),
            (&["workspace", "other"][..], Some("status"), false),
            (&["workspace", "status", "other"][..], Some("status"), false),
            (&["workspace", "workspace"][..], Some("status"), false),
        ] {
            assert_eq!(
                exact_inventory(labels.iter().copied(), "workspace", status),
                expected
            );
        }
    }
}
