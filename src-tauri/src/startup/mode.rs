use tauri::{utils::config::FrontendDist, Context, Wry};

pub(crate) const BOOTSTRAP: &str = "startup-bootstrap.html";
const FRONTEND: &str = "../build-close-safety";
const OPT_IN: &str = include_str!("../../tauri.close-safety.conf.json");
pub(crate) const MANUSCRIPT_DIST: &str = "../node_modules/.cache/word-processing-fixture";
pub(crate) const MANUSCRIPT_ID: &str = "com.writers-ide.manuscript-benchmark";
pub(crate) const MANUSCRIPT_PRODUCT: &str = "WIDE Manuscript Benchmark";

pub(crate) fn check(context: &Context<Wry>) -> Result<(), &'static str> {
    let config = context.config();
    let manuscript_dist = matches!(
        &config.build.frontend_dist,
        Some(FrontendDist::Directory(path)) if path == std::path::Path::new(MANUSCRIPT_DIST)
    );
    let manuscript_id = config.identifier == MANUSCRIPT_ID;
    let manuscript_product = config.product_name.as_deref() == Some(MANUSCRIPT_PRODUCT);
    let manuscript = cfg!(feature = "manuscript-window-benchmark");
    if manuscript != manuscript_dist
        || manuscript != manuscript_id
        || manuscript != manuscript_product
    {
        return Err("manuscript-window-benchmark feature and config must agree");
    }

    let dedicated_dist = matches!(
        &config.build.frontend_dist,
        Some(FrontendDist::Directory(path)) if path == std::path::Path::new(FRONTEND)
    );
    let bootstrap = context.assets().get(&BOOTSTRAP.into());
    let managed = cfg!(feature = "session-close-safety");
    if managed != dedicated_dist || managed != bootstrap.is_some() {
        return Err("session-close-safety feature, config and frontend build must agree");
    }
    if !managed {
        return Ok(());
    }
    let expected: serde_json::Value = serde_json::from_str(OPT_IN).expect("checked opt-in config");
    let approved_app: tauri::utils::config::AppConfig =
        serde_json::from_value(expected["app"].clone()).expect("checked opt-in app config");
    let actual = serde_json::to_value(&config.app).map_err(|_| "unreadable startup app config")?;
    let approved = serde_json::to_value(approved_app).expect("checked opt-in app config");
    if tauri::is_dev()
        || config.build.dev_url.is_some()
        || actual != approved
        || context.assets().get(&"index.html".into()).is_none()
    {
        return Err("session-close-safety requires the packaged app and its exact window and security config");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn selected_build_mode_agrees_without_constructing_a_window() {
        let mut context = crate::startup_context();
        assert_eq!(super::check(&context), Ok(()));
        if !cfg!(feature = "manuscript-window-benchmark") {
            let original = context.config().identifier.clone();
            context.config_mut().identifier = super::MANUSCRIPT_ID.into();
            assert!(super::check(&context).is_err());
            context.config_mut().identifier = original;
        }
        if cfg!(feature = "session-close-safety") {
            context.config_mut().app.security.csp = None;
            assert!(super::check(&context).is_err());
            context.config_mut().build.frontend_dist = None;
        } else {
            context.config_mut().build.frontend_dist =
                Some(super::FrontendDist::Directory(super::FRONTEND.into()));
        }
        assert!(super::check(&context).is_err());
    }
}
