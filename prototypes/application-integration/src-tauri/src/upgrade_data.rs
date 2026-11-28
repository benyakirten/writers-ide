//! Closed disposable inputs and logical evidence shared by the seed and campaign.
use crate::owned::UpgradeScenario;
use rusqlite::{types::Value, Connection};
use std::{collections::BTreeMap, fs, path::Path};

pub fn populate(c: &Connection, scenario: UpgradeScenario) -> rusqlite::Result<()> {
    c.execute_batch("PRAGMA foreign_keys=ON;
        UPDATE host_settings SET permission_mode='trust',repair_conflict_policy='ask-before-replacing-update';
        INSERT INTO packages(id,namespace,name,installation_revision) VALUES(7,'fixture','sentinel',4);
        INSERT INTO components(id,package_id,local_id) VALUES(11,7,'sentinel');
        INSERT INTO package_version_history VALUES(7,'1.0.0','writers-ide.file-set/1',zeroblob(32));
        INSERT INTO project_registrations VALUES(13,'Sentinel project','unix',X'2F66697874757265','fixture',X'1234',5);
        INSERT INTO permission_approvals VALUES(11,'project.files.read','project','project',13,'explicit');
        INSERT INTO permission_denials VALUES(11,'external.open','http-https','application',NULL);
        INSERT INTO recovered_permission_approvals VALUES(11,'project.files.list','project','project',13,1,1);
        INSERT INTO component_enablement_defaults VALUES(11,1);
        INSERT INTO project_component_overrides VALUES(13,11,0);
        UPDATE sqlite_sequence SET seq=100 WHERE name IN ('packages','components','project_registrations');")?;
    if scenario == UpgradeScenario::Current {
        c.execute_batch(
            "UPDATE host_settings SET command_max_caller_pending=9,command_resource_revision=3",
        )?;
    }
    if scenario == UpgradeScenario::BytesFull {
        // Leave free pages in a valid database. No extra schema object survives.
        c.execute_batch("CREATE TABLE fixture_padding(bytes BLOB); INSERT INTO fixture_padding VALUES(zeroblob(8000000)); DROP TABLE fixture_padding;")?;
    }
    Ok(())
}
pub fn seed_evidence(parent: &Path, scenario: UpgradeScenario) -> std::io::Result<()> {
    let dir = parent.join("registry-upgrade-backups");
    match scenario {
        UpgradeScenario::Occupied
        | UpgradeScenario::CountFull
        | UpgradeScenario::BytesFull
        | UpgradeScenario::Current => {
            fs::create_dir(&dir)?;
            fs::create_dir(dir.join("attempt-1"))?;
            match scenario {
                UpgradeScenario::Occupied => fs::write(
                    dir.join("attempt-1/occupied-evidence"),
                    b"retained obstruction; never overwrite",
                )?,
                UpgradeScenario::CountFull => {
                    fs::create_dir(dir.join("attempt-2"))?;
                    fs::write(dir.join("attempt-2/registry.sqlite"), b"partial")?;
                }
                UpgradeScenario::BytesFull | UpgradeScenario::Current => {
                    let file = fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(dir.join("attempt-1/registry.sqlite"))?;
                    file.set_len(8 * 1024 * 1024)?;
                    if scenario == UpgradeScenario::Current {
                        fs::create_dir(dir.join("attempt-2"))?;
                        let file = fs::OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(dir.join("attempt-2/registry.sqlite"))?;
                        file.set_len(8 * 1024 * 1024)?;
                    }
                }
                _ => unreachable!(),
            }
        }
        _ => {}
    }
    Ok(())
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Baseline {
    pub generation: String,
    pub schema_version: i64,
    pub common_records_sha256: String,
}
pub fn logical_sha256(value: &Logical) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(format!("{value:?}").as_bytes()))
}
pub fn write_baseline(path: &Path, schema_version: i64) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let generation = path
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let parent = path.parent().unwrap().parent().unwrap().parent().unwrap();
    let baseline = Baseline {
        generation,
        schema_version,
        common_records_sha256: logical_sha256(&logical(path, true)?),
    };
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(parent.join("upgrade-baseline.json"))?;
    file.write_all(&serde_json::to_vec(&baseline)?)?;
    file.sync_all()?;
    Ok(())
}
pub type Logical = BTreeMap<String, Vec<Vec<Value>>>;
pub fn logical(path: &Path, common_only: bool) -> rusqlite::Result<Logical> {
    let c = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut tables =
        c.prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name")?;
    let names = tables
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut result = BTreeMap::new();
    for name in names {
        let columns = if common_only && name == "host_settings" {
            "singleton,permission_mode,repair_conflict_policy"
        } else if common_only && name == "registry_metadata" {
            "singleton,identity_namespace"
        } else {
            "*"
        };
        let mut q = c.prepare(&format!(
            "SELECT {columns} FROM \"{}\"",
            name.replace('"', "\"\"")
        ))?;
        let n = q.column_count();
        let mut rows = q
            .query_map([], |r| {
                (0..n)
                    .map(|i| r.get(i))
                    .collect::<rusqlite::Result<Vec<Value>>>()
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.sort_by_key(|r| format!("{r:?}"));
        result.insert(name, rows);
    }
    Ok(result)
}
pub fn database(root: &Path) -> std::io::Result<std::path::PathBuf> {
    // Evidence only. Actual opening always uses the strict shared selector.
    let mut paths = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            paths.push(entry.path().join("registry.sqlite"));
        }
    }
    if paths.len() != 1 {
        return Err(std::io::Error::other(
            "fixture requires exactly one seeded generation",
        ));
    }
    Ok(paths.remove(0))
}
