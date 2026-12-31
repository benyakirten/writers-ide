//! Only generated test trees. A request can select an exact name, never a project root.
use super::{Bytes, Code, Pause, Work};
use crate::{
    plugin_integrity::{validate_path, IntegrityError, IntegrityLimits},
    plugin_native::{
        activation::Opening,
        wire::{reply, READ_BYTES},
    },
    plugin_registry::ProjectId,
};
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt, OpenOptionsSyncExt};
use cap_std::fs::{Dir, File, Metadata, MetadataExt, OpenOptions};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
    sync::Weak,
};
use tempfile::TempDir;

const ROOT: &str = "project";
type Identity = (u64, u64);

fn identity(metadata: &Metadata) -> Identity {
    (metadata.dev(), metadata.ino())
}

fn lookup(error: io::Error) -> Code {
    match error.kind() {
        io::ErrorKind::NotFound => Code::NotFound,
        io::ErrorKind::NotADirectory => Code::UnsupportedEntry,
        _ if error.raw_os_error() == Some(libc::ELOOP) => Code::UnsupportedEntry,
        _ => Code::Io,
    }
}

fn recheck(code: Code) -> Code {
    match code {
        Code::NotFound | Code::UnsupportedEntry => Code::FileChanged,
        _ => code,
    }
}

fn reserved(name: &str) -> bool {
    let folded = name.to_ascii_lowercase();
    // .wide-private is a synthetic database directory, not a storage format decision.
    matches!(
        folded.as_str(),
        ".git" | ".writers-ide-project" | "writers-ide.writer.lock" | ".wide-private"
    ) || folded.starts_with(".wide-stage-")
}

fn validate(path: &str) -> Result<(), Code> {
    let limits = IntegrityLimits {
        max_path_bytes: 1024,
        max_depth: 16,
        ..IntegrityLimits::default()
    };
    validate_path(path, &limits).map_err(|error| match error {
        IntegrityError::LimitExceeded { .. } => Code::LimitExceeded,
        _ => Code::InvalidInput,
    })?;
    if path.split('/').any(reserved) {
        return Err(Code::NotFound);
    }
    Ok(())
}

fn directory(parent: &Dir, name: &str) -> Result<Dir, Code> {
    let before = parent.symlink_metadata(name).map_err(lookup)?;
    if !before.is_dir() {
        return Err(Code::UnsupportedEntry);
    }
    let opened = parent.open_dir_nofollow(name).map_err(lookup)?;
    let actual = opened.dir_metadata().map_err(|_| Code::Io)?;
    if !actual.is_dir() || identity(&actual) != identity(&before) {
        return Err(Code::FileChanged);
    }
    Ok(opened)
}

#[derive(PartialEq, Eq)]
struct Stamp {
    id: Identity,
    length: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Stamp {
    fn inspect(metadata: Metadata) -> Result<Self, Code> {
        if !metadata.is_file() || metadata.nlink() != 1 {
            return Err(Code::UnsupportedEntry);
        }
        Ok(Self {
            id: identity(&metadata),
            length: metadata.len(),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        })
    }

    fn verify(&self, metadata: Metadata) -> Result<(), Code> {
        let current = Self::inspect(metadata).map_err(recheck)?;
        if current != *self {
            return Err(Code::FileChanged);
        }
        Ok(())
    }
}

pub(super) struct Project {
    opening: Weak<ProjectId>,
    parent: Dir,
    root: Dir,
    names: BTreeSet<String>,
    directories: BTreeMap<String, Identity>,
}

impl Project {
    // Only the test generator provides these names. Never enumerate a directory for a read.
    pub(super) fn bind(
        opening: &Opening,
        scratch: &TempDir,
        names: &[&str],
        directories: &[&str],
    ) -> Result<Self, Code> {
        let parent =
            Dir::open_ambient_dir(scratch.path(), cap_std::ambient_authority()).map_err(lookup)?;
        let root = directory(&parent, ROOT)?;
        let mut ids = BTreeMap::new();
        for path in directories {
            validate(path)?;
            let mut current = root.try_clone().map_err(|_| Code::Io)?;
            for name in path.split('/') {
                current = directory(&current, name)?;
            }
            ids.insert(
                (*path).to_owned(),
                identity(&current.dir_metadata().map_err(|_| Code::Io)?),
            );
        }
        let names = names.iter().map(|name| (*name).to_owned()).collect();
        Ok(Self {
            opening: opening.identity(),
            parent,
            root,
            names,
            directories: ids,
        })
    }

    pub(super) fn check_opening(&self, opening: Option<&Opening>) -> Result<(), Code> {
        let actual = opening.ok_or(Code::Revoked)?;
        if !self.opening.ptr_eq(&actual.identity()) {
            return Err(Code::PermissionDenied);
        }
        Ok(())
    }

    fn locate<'a>(&self, work: &Work, path: &'a str) -> Result<(Dir, &'a str), Code> {
        work.check()?;
        let mut current = directory(&self.parent, ROOT).map_err(recheck)?;
        let current_id = identity(&current.dir_metadata().map_err(|_| Code::Io)?);
        if current_id != identity(&self.root.dir_metadata().map_err(|_| Code::Io)?) {
            return Err(Code::FileChanged);
        }
        let mut parts = path.split('/');
        let leaf = parts.next_back().ok_or(Code::InvalidInput)?;
        let mut prefix = String::new();
        for name in parts {
            work.check()?;
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(name);
            current = directory(&current, name)?;
            let actual = identity(&current.dir_metadata().map_err(|_| Code::Io)?);
            if self.directories.get(&prefix) != Some(&actual) {
                return Err(Code::FileChanged);
            }
        }
        Ok((current, leaf))
    }

    pub(super) fn read(&self, work: &Work, path: &str, pause: Option<Pause>) -> Bytes {
        work.check()?;
        validate(path)?;
        if !self.names.contains(path) {
            return Err(Code::NotFound);
        }
        let (parent, leaf) = self.locate(work, path)?;
        work.check()?;
        let before = Stamp::inspect(parent.symlink_metadata(leaf).map_err(lookup)?)?;
        let mut options = OpenOptions::new();
        options.read(true).follow(FollowSymlinks::No).nonblock(true);
        let file = parent
            .open_with(leaf, &options)
            .map_err(lookup)
            .map_err(recheck)?;
        before.verify(file.metadata().map_err(|_| Code::Io)?)?;
        let bytes = read_chunks(&file, before.length, work, pause)?;
        work.check()?;
        let (current, name) = self.locate(work, path).map_err(recheck)?;
        before.verify(
            current
                .symlink_metadata(name)
                .map_err(lookup)
                .map_err(recheck)?,
        )?;
        before.verify(file.metadata().map_err(|_| Code::Io)?)?;
        work.check()?;
        reply::read(bytes)
    }
}

fn read_chunks(mut file: &File, length: u64, work: &Work, mut pause: Option<Pause>) -> Bytes {
    if length > READ_BYTES as u64 {
        return Err(Code::LimitExceeded);
    }
    work.check()?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length as usize)
        .map_err(|_| Code::LimitExceeded)?;
    let mut chunk = [0u8; 8192];
    loop {
        work.check()?;
        let count = match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(Code::Io),
        };
        if bytes.len() + count > length as usize {
            return Err(Code::FileChanged);
        }
        bytes.extend_from_slice(&chunk[..count]);
        if let Some(hold) = pause.take() {
            hold.checkpoint(work)?;
        }
    }
    if bytes.len() != length as usize {
        return Err(Code::FileChanged);
    }
    Ok(bytes)
}
