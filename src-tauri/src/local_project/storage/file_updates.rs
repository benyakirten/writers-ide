use cap_std::fs::Dir;

use super::{disk, disk::Staged, Project, Result};

pub(super) const SETTINGS_DIR: &str = "writers-ide-settings";
const INTERVAL: &str = "file-update-interval";
const MAX_SECONDS: u32 = 3_600;
const INTERVAL_BYTES: usize = 5;

impl Project {
    pub(in crate::local_project) fn file_update_interval(&self) -> Result<Option<u32>> {
        let (_, layout) = self.write_layout()?;
        if disk::absent(&layout.git, SETTINGS_DIR)? {
            return Ok(None);
        }
        let dir = disk::directory(&layout.git, SETTINGS_DIR)?;
        if disk::absent(&dir, INTERVAL)? {
            return Ok(None);
        }
        let bytes = disk::read(&dir, INTERVAL, INTERVAL_BYTES)?;
        if bytes == b"off\n" {
            return Ok(None);
        }
        let value = std::str::from_utf8(&bytes)?
            .strip_suffix('\n')
            .ok_or("Invalid project file update interval.")?;
        let seconds = value.parse::<u32>()?;
        validate(Some(seconds))?;
        Ok(Some(seconds))
    }

    pub(in crate::local_project) fn set_file_update_interval(
        &self,
        seconds: Option<u32>,
    ) -> Result<()> {
        validate(seconds)?;
        let (_, layout) = self.write_layout()?;
        if disk::absent(&layout.git, SETTINGS_DIR)? {
            if seconds.is_none() {
                return Ok(());
            }
            layout.git.create_dir(SETTINGS_DIR)?;
        }
        let dir = disk::directory(&layout.git, SETTINGS_DIR)?;
        let bytes = seconds.map_or_else(|| "off\n".into(), |seconds| format!("{seconds}\n"));
        write_interval(&dir, bytes.as_bytes())
    }
}

fn validate(seconds: Option<u32>) -> Result<()> {
    if seconds.is_some_and(|seconds| !(1..=MAX_SECONDS).contains(&seconds)) {
        return Err("The project file update interval must be between 1 and 3600 seconds.".into());
    }
    Ok(())
}

fn write_interval(dir: &Dir, bytes: &[u8]) -> Result<()> {
    if disk::absent(dir, INTERVAL)? {
        return Staged::temporary(dir, bytes)?.publish_new(INTERVAL, bytes);
    }
    let (old, identity) = disk::read_identified(dir, INTERVAL, INTERVAL_BYTES)?;
    if old != bytes {
        Staged::temporary(dir, bytes)?.replace(INTERVAL, &old, identity, bytes)?;
    }
    Ok(())
}
