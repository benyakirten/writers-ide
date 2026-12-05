use serde::Deserialize;
use std::{fs, path::PathBuf};

pub const MARKER: &str = ".application-integration-owner.json";
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Marker {
    schema: u8,
    run_id: String,
}
#[derive(Clone)]
pub struct OwnedParent {
    pub parent: PathBuf,
    pub run_id: String,
    pub inspect: bool,
    pub resource_denial_policy: bool,
    pub shutdown_scenario: Option<ShutdownScenario>,
    pub upgrade_scenario: Option<UpgradeScenario>,
    pub enablement_scenario: Option<EnablementScenario>,
}
impl OwnedParent {
    pub fn arguments() -> Result<Self, String> {
        Self::parse_arguments(std::env::args().skip(1))
    }
    pub fn parse_arguments(arguments: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut args = arguments.into_iter();
        let (mut parent, mut run_id, mut inspect) = (None, None, false);
        let mut resource_denial_policy = false;
        let mut shutdown_scenario = None;
        let mut upgrade_scenario = None;
        let mut enablement_scenario = None;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--parent" if parent.is_none() => parent = args.next().map(PathBuf::from),
                "--run-id" if run_id.is_none() => run_id = args.next(),
                "--inspect-ownership" if !inspect => inspect = true,
                "--shutdown-scenario" if shutdown_scenario.is_none() => {
                    shutdown_scenario = Some(ShutdownScenario::parse(
                        &args.next().ok_or("scenario required")?,
                    )?);
                }
                "--upgrade-scenario" if upgrade_scenario.is_none() => {
                    upgrade_scenario = Some(UpgradeScenario::parse(
                        &args.next().ok_or("scenario required")?,
                    )?);
                }
                value if value.starts_with("--enablement=") && enablement_scenario.is_none() => {
                    enablement_scenario = Some(EnablementScenario::parse(&value[13..])?);
                }
                "--resource-denial-policy" if !resource_denial_policy => {
                    resource_denial_policy = true
                }
                _ => return Err("unknown or repeated fixture argument".into()),
            }
        }
        let mut owned = Self::validate(
            parent.ok_or("--parent required")?,
            run_id.ok_or("--run-id required")?,
            inspect,
        )?;
        owned.resource_denial_policy = resource_denial_policy;
        if shutdown_scenario.is_some() && (inspect || resource_denial_policy) {
            return Err("shutdown scenarios require a separate ordinary disposable run".into());
        }
        if upgrade_scenario.is_some()
            && (inspect || resource_denial_policy || shutdown_scenario.is_some())
        {
            return Err("upgrade scenarios require an exclusive disposable run".into());
        }
        if enablement_scenario.is_some()
            && (inspect
                || resource_denial_policy
                || shutdown_scenario.is_some()
                || upgrade_scenario.is_some())
        {
            return Err("enablement scenarios require an exclusive disposable run".into());
        }
        owned.enablement_scenario = enablement_scenario;
        owned.upgrade_scenario = upgrade_scenario;
        owned.shutdown_scenario = shutdown_scenario;
        Ok(owned)
    }
    pub fn validate(parent: PathBuf, run_id: String, inspect: bool) -> Result<Self, String> {
        if !crate::owned::marker(&run_id) || !parent.is_absolute() || parent.parent().is_none() {
            return Err("absolute owned parent and lowercase 32-hex run ID required".into());
        }
        let metadata = fs::symlink_metadata(&parent).map_err(|_| "parent missing")?;
        if !metadata.is_dir()
            || metadata.is_symlink()
            || fs::canonicalize(&parent).map_err(|_| "canonical parent")? != parent
        {
            return Err("parent must be an existing canonical non-link directory".into());
        }
        let path = parent.join(MARKER);
        let metadata = fs::symlink_metadata(&path).map_err(|_| "ownership marker missing")?;
        if !metadata.is_file() || metadata.is_symlink() || metadata.len() > 256 {
            return Err("invalid ownership marker metadata".into());
        }
        let value: Marker = serde_json::from_slice(&fs::read(path).map_err(|_| "marker read")?)
            .map_err(|_| "invalid ownership marker")?;
        if value.schema != 1 || value.run_id != run_id {
            return Err("ownership marker mismatch".into());
        }
        Ok(Self {
            parent,
            run_id,
            inspect,
            resource_denial_policy: false,
            shutdown_scenario: None,
            upgrade_scenario: None,
            enablement_scenario: None,
        })
    }
    pub fn root(&self) -> PathBuf {
        self.parent.join("registry")
    }
    pub fn replacement_root(&self) -> PathBuf {
        self.parent.join("replacement-registry")
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShutdownScenario {
    Slow,
    Failure,
    ActiveSave,
    Force,
}
impl ShutdownScenario {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "slow" => Ok(Self::Slow),
            "failure" => Ok(Self::Failure),
            "active-save" => Ok(Self::ActiveSave),
            "force" => Ok(Self::Force),
            _ => Err("unknown shutdown scenario".into()),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Slow => "slow",
            Self::Failure => "failure",
            Self::ActiveSave => "active-save",
            Self::Force => "force",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpgradeScenario {
    Upgrade,
    Current,
    Unknown,
    Occupied,
    CountFull,
    BytesFull,
}
impl UpgradeScenario {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "upgrade" => Ok(Self::Upgrade),
            "current" => Ok(Self::Current),
            "unknown" => Ok(Self::Unknown),
            "occupied" => Ok(Self::Occupied),
            "count-full" => Ok(Self::CountFull),
            "bytes-full" => Ok(Self::BytesFull),
            _ => Err("unknown upgrade scenario".into()),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Upgrade => "upgrade",
            Self::Current => "current",
            Self::Unknown => "unknown",
            Self::Occupied => "occupied",
            Self::CountFull => "count-full",
            Self::BytesFull => "bytes-full",
        }
    }
    pub fn ready(self) -> bool {
        matches!(self, Self::Upgrade | Self::Current)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnablementScenario {
    Normal,
    Faults,
}
impl EnablementScenario {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "normal" => Ok(Self::Normal),
            "faults" => Ok(Self::Faults),
            _ => Err("unknown enablement scenario".into()),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Faults => "faults",
        }
    }
}
pub fn marker(text: &str) -> bool {
    text.len() == 32
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub fn random_marker() -> String {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("fixture requires system randomness");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enablement_arguments_are_exclusive_before_opening() {
        let dir = tempfile::tempdir().unwrap();
        let path = fs::canonicalize(dir.path()).unwrap();
        let id = "a".repeat(32);
        fs::write(
            path.join(MARKER),
            format!("{{\"schema\":1,\"runId\":\"{id}\"}}"),
        )
        .unwrap();
        let base = vec![
            "--parent".into(),
            path.to_str().unwrap().into(),
            "--run-id".into(),
            id,
        ];
        for scenario in ["normal", "faults"] {
            let mut args = base.clone();
            args.push(format!("--enablement={scenario}"));
            let parsed = OwnedParent::parse_arguments(args.clone()).unwrap();
            assert_eq!(parsed.enablement_scenario.unwrap().name(), scenario);
            for extra in [
                vec!["--enablement=normal"],
                vec!["--inspect-ownership"],
                vec!["--resource-denial-policy"],
                vec!["--shutdown-scenario", "slow"],
                vec!["--upgrade-scenario", "current"],
            ] {
                let mut mixed = args.clone();
                mixed.extend(extra.into_iter().map(String::from));
                assert!(OwnedParent::parse_arguments(mixed).is_err());
            }
        }
        let mut invalid = base;
        invalid.push("--enablement=unknown".into());
        assert!(OwnedParent::parse_arguments(invalid).is_err());
    }
    #[test]
    fn owned_marker_is_mandatory_and_exact() {
        let dir = tempfile::tempdir().unwrap();
        let path = fs::canonicalize(dir.path()).unwrap();
        let id = "a".repeat(32);
        assert!(OwnedParent::validate(path.clone(), id.clone(), false).is_err());
        fs::write(
            path.join(MARKER),
            format!("{{\"schema\":1,\"runId\":\"{id}\"}}"),
        )
        .unwrap();
        assert!(OwnedParent::validate(path.clone(), id, false).is_ok());
        assert!(OwnedParent::validate(path, "b".repeat(32), false).is_err());
    }
}
