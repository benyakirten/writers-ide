use std::{
    fs::{File as StdFile, TryLockError},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

#[cfg(unix)]
use cap_fs_ext::OpenOptionsSyncExt;
use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, File, Metadata, OpenOptions},
};

use super::{format, Result};

pub(super) type Identity = (u64, u64);
pub(super) const WRITER: &str = "writers-ide.writer.lock";

fn identity(metadata: &Metadata) -> Identity {
    (metadata.dev(), metadata.ino())
}

pub(super) fn dir_id(dir: &Dir) -> Result<Identity> {
    Ok(identity(&dir.dir_metadata()?))
}

pub(super) fn native_dir(path: &Path) -> Result<Dir> {
    if !path.is_absolute() {
        return Err("Select an absolute project folder using the native picker.".into());
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        let prefix = path.components().next();
        if !matches!(prefix, Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return Err("Select a local drive, not a network or device path.".into());
        }
    }
    let mut components = path.components().peekable();
    let mut root = PathBuf::new();
    while let Some(Component::Prefix(_) | Component::RootDir) = components.peek() {
        root.push(components.next().expect("peeked component").as_os_str());
    }
    let mut dir = Dir::open_ambient_dir(&root, ambient_authority())?;
    for component in components {
        match component {
            Component::Normal(name) => dir = directory(&dir, name)?,
            _ => return Err("Project paths must not contain parent traversal.".into()),
        }
    }
    Ok(dir)
}

pub(super) fn directory(parent: &Dir, name: impl AsRef<Path>) -> Result<Dir> {
    let dir = parent.open_dir_nofollow(name)?;
    if is_link(&dir.dir_metadata()?) {
        return Err("Linked project directories are not supported.".into());
    }
    Ok(dir)
}

pub(super) fn inside(dir: &Dir, ancestor: Identity) -> Result<bool> {
    let mut current = dir.try_clone()?;
    for _ in 0..256 {
        let id = dir_id(&current)?;
        if id == ancestor {
            return Ok(true);
        }
        let parent = current.open_parent_dir(ambient_authority())?;
        if dir_id(&parent)? == id {
            return Ok(false);
        }
        current = parent;
    }
    Err("Too many ancestor folders.".into())
}

pub(super) fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use cap_fs_ext::OsMetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn regular(metadata: &Metadata) -> Result<Identity> {
    if !metadata.is_file() || is_link(metadata) || metadata.nlink() != 1 {
        return Err("Expected a regular project file without links.".into());
    }
    Ok(identity(metadata))
}

fn open_file(dir: &Dir, name: &str, write: bool) -> Result<(File, Identity)> {
    let before = regular(&dir.symlink_metadata(name)?)?;
    let mut options = OpenOptions::new();
    options.read(true).write(write).follow(FollowSymlinks::No);
    #[cfg(unix)]
    options.nonblock(true);
    let file = dir.open_with(name, &options)?;
    let id = regular(&file.metadata()?)?;
    if id != before {
        return Err("A project file was replaced while opening it.".into());
    }
    Ok((file, id))
}

pub(super) fn read(dir: &Dir, name: &str, limit: usize) -> Result<Vec<u8>> {
    Ok(read_identified(dir, name, limit)?.0)
}

pub(super) fn read_identified(dir: &Dir, name: &str, limit: usize) -> Result<(Vec<u8>, Identity)> {
    let (file, id) = open_file(dir, name, false)?;
    let metadata = file.metadata()?;
    #[cfg(unix)]
    {
        use cap_std::fs::MetadataExt;
        if metadata.mode() & 0o111 != 0 {
            return Err("Executable project files are not supported.".into());
        }
    }
    if metadata.len() > limit as u64 {
        return Err(format!("Project file {name} exceeds its size limit.").into());
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(format!("Project file {name} exceeds its size limit.").into());
    }
    if regular(&dir.symlink_metadata(name)?)? != id {
        return Err("A project file was replaced while reading it.".into());
    }
    Ok((bytes, id))
}

pub(super) fn remove_identified(dir: &Dir, name: &str, expected: Identity) -> Result<()> {
    let metadata = dir.symlink_metadata(name)?;
    if regular(&metadata)? != expected {
        return Err(format!("Project file {name} was replaced outside the app.").into());
    }
    // As with rename, the identity check and unlink are not atomic against outside writers.
    dir.remove_file(name)?;
    Ok(())
}

pub(super) fn absent(dir: &Dir, name: &str) -> Result<bool> {
    match dir.symlink_metadata(name) {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn allow_entries(dir: &Dir, allowed: impl Fn(&str) -> bool) -> Result<()> {
    for entry in dir.entries()? {
        let entry = entry?;
        if !entry.file_name().to_str().is_some_and(&allowed) {
            return Err(format!("Unexpected project entry: {:?}.", entry.file_name()).into());
        }
    }
    Ok(())
}

fn create_file(dir: &Dir, name: &str) -> Result<File> {
    let mut options = OpenOptions::new();
    options
        .write(true)
        .create_new(true)
        .follow(FollowSymlinks::No);
    Ok(dir.open_with(name, &options)?)
}

pub(super) fn write_new(dir: &Dir, name: &str, bytes: &[u8]) -> Result<()> {
    let mut file = create_file(dir, name)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

pub(super) struct Writer {
    _file: StdFile,
    id: Identity,
}

impl Writer {
    pub(super) fn acquire(git: &Dir) -> Result<Self> {
        let (file, id) = open_file(git, WRITER, true)?;
        let file = file.into_std();
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err("This project already has a writer.".into())
            }
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
        let writer = Self { _file: file, id };
        writer.verify(git)?;
        Ok(writer)
    }

    pub(super) fn verify(&self, git: &Dir) -> Result<()> {
        let metadata = git.symlink_metadata(WRITER)?;
        if regular(&metadata)? != self.id || metadata.len() != 0 {
            return Err("The project writer lock changed outside the app.".into());
        }
        Ok(())
    }
}

// Git lock names coordinate with other Git writers. Random staging names are used for
// files that have no Git lock protocol. Only remove a staging entry still owned by us.
pub(super) struct Staged<'a> {
    dir: &'a Dir,
    name: String,
    id: Identity,
    _file: File,
    renamed: bool,
}

impl<'a> Staged<'a> {
    pub(super) fn new(dir: &'a Dir, name: String, bytes: &[u8]) -> Result<Self> {
        let staged = Self::write_bytes(dir, name, bytes)?;
        #[cfg(test)]
        let _phase = super::write_profile::Phase::prior_detail("prior_detail_sync_scratch_object");
        staged._file.sync_all()?;
        Ok(staged)
    }

    fn write_bytes(dir: &'a Dir, name: String, bytes: &[u8]) -> Result<Self> {
        #[cfg(test)]
        let _phase = super::write_profile::Phase::prior_detail(
            "prior_detail_create_and_write_scratch_object",
        );
        let file = create_file(dir, &name)?;
        let id = regular(&file.metadata()?)?;
        let mut staged = Self {
            dir,
            name,
            id,
            _file: file,
            renamed: false,
        };
        staged._file.write_all(bytes)?;
        Ok(staged)
    }

    pub(super) fn temporary(dir: &'a Dir, bytes: &[u8]) -> Result<Self> {
        let name = format!(".wide-stage-{}", format::random_id()?);
        Self::new(dir, name, bytes)
    }

    pub(super) fn verify(&self, bytes: &[u8]) -> Result<()> {
        let (actual, id) = read_identified(self.dir, &self.name, bytes.len())?;
        if id != self.id || actual != bytes {
            return Err("A staged project file changed outside the app.".into());
        }
        Ok(())
    }

    pub(super) fn publish_new(self, destination: &str, bytes: &[u8]) -> Result<()> {
        self.verify(bytes)?;
        self.dir.hard_link(&self.name, self.dir, destination)?;
        Ok(())
    }

    pub(super) fn replace(
        mut self,
        destination: &str,
        old: &[u8],
        id: Identity,
        new: &[u8],
    ) -> Result<()> {
        self.verify(new)?;
        let (actual, actual_id) = read_identified(self.dir, destination, old.len())?;
        if actual_id != id || actual != old {
            return Err(format!("Project file {destination} changed outside the app.").into());
        }
        // There is no portable compare-and-rename against an uncooperative writer.
        // The check above and Git's lock protocol protect the expected destination.
        self.dir.rename(&self.name, self.dir, destination)?;
        self.renamed = true;
        Ok(())
    }
}

// A read copy is removed when the reader finishes. Unlike Staged, it cannot publish files.
pub(super) struct ScratchReadCopy<'a> {
    _staged: Staged<'a>,
}

impl<'a> ScratchReadCopy<'a> {
    pub(super) fn new(dir: &'a Dir, name: String, bytes: &[u8], sync: bool) -> Result<Self> {
        let staged = if sync {
            Staged::new(dir, name, bytes)?
        } else {
            Staged::write_bytes(dir, name, bytes)?
        };
        Ok(Self { _staged: staged })
    }
}

impl Drop for Staged<'_> {
    fn drop(&mut self) {
        if self.renamed {
            return;
        }
        if let Ok(metadata) = self.dir.symlink_metadata(&self.name) {
            if !is_link(&metadata) && identity(&metadata) == self.id {
                let _ = self.dir.remove_file(&self.name);
            }
        }
    }
}
