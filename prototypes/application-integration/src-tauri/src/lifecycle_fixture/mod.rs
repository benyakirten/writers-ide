//! Opt-in, plugin-free native lifecycle smoke. No registry owner is constructed.
mod assertions;
mod catalog;
mod driver;
mod native;
mod replacement;
mod replacement_assertions;
mod report;
pub mod wire;

use crate::owned::OwnedParent;
pub use native::{lifecycle_status, lifecycle_workspace};
pub use report::required_assertions;
use std::path::PathBuf;

pub const IMPLEMENTED: &[&str] = &[
    "l01-cancel",
    "l01-stale",
    "l01-window-control",
    "l02-lost-reply",
    "l03-fast",
    "l04-hidden",
    "l04-other-application",
    "l05-failure",
    "l05-pending",
    "l05-stall",
    "l06-front",
    "l06-native",
    "l06-destroy",
    "l06-old-incarnation-replay",
    "l07-completion-loss",
    "l07-destroy-during-create",
    "l08-reopen-frontend",
    "l08-reopen-native",
    "l09-before-create",
    "l09-during-create",
    "l09-before-admit",
    "l09-before-show",
    "l09-show-success",
    "l09-show-uncertain",
    "l10-last-window",
    "l10-fixture-quit",
];
pub struct Arguments {
    pub owned: OwnedParent,
    pub variant: String,
}
impl Arguments {
    pub fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut arguments = arguments.into_iter();
        let (mut parent, mut run_id, mut variant) = (None, None, None);
        while let Some(argument) = arguments.next() {
            let value = arguments.next().ok_or("selector value required")?;
            match argument.as_str() {
                "--parent" if parent.is_none() => parent = Some(PathBuf::from(value)),
                "--run-id" if run_id.is_none() => run_id = Some(value),
                "--lifecycle-variant" if variant.is_none() => variant = Some(value),
                _ => return Err("unknown or repeated lifecycle selector".into()),
            }
        }
        let variant = variant.ok_or("--lifecycle-variant required")?;
        let catalog = catalog::load()?;
        if !catalog.variants.iter().any(|case| case.id == variant) {
            return Err("unknown lifecycle variant ID".into());
        }
        let owned = OwnedParent::validate(
            parent.ok_or("--parent required")?,
            run_id.ok_or("--run-id required")?,
            false,
        )?;
        Ok(Self { owned, variant })
    }
}
fn manual(variant: &str) -> bool {
    matches!(
        variant,
        "l01-window-control" | "l04-other-application" | "l05-stall"
    )
}
fn implemented_disposition(variant: &str) -> Option<&'static str> {
    if !IMPLEMENTED.contains(&variant) {
        return None;
    }
    if matches!(variant, "l05-failure" | "l05-pending" | "l05-stall")
        || replacement::incomplete(variant)
    {
        Some("expected-incomplete")
    } else {
        Some("graceful")
    }
}
fn finish_not_run(arguments: &Arguments) -> Result<(), String> {
    let mut recorder = report::Recorder::new(&arguments.owned, &arguments.variant);
    recorder.report.gates.push("variant-not-implemented".into());
    recorder.finish(&arguments.owned, "not-run", None)?;
    Err("selected lifecycle variant is not implemented; not-run report retained".into())
}
/// Called only by the fixture binary's exclusive lifecycle selector branch.
pub fn run() -> Result<(), String> {
    let arguments = Arguments::parse(std::env::args().skip(1))?;
    if !IMPLEMENTED.contains(&arguments.variant.as_str()) {
        return finish_not_run(&arguments);
    }
    native::run(arguments)
}
#[cfg(test)]
mod replacement_tests;
#[cfg(test)]
mod tests;
