use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use cap_std::fs::Dir;
use git2::{Config, Index, IndexEntry, IndexTime, ObjectType, Oid, Repository};

#[cfg(test)]
use super::write_profile::Phase;
use super::{
    disk::{self, Identity, ScratchReadCopy, Staged},
    file_updates::SETTINGS_DIR,
    format,
    history_caret::HistoryCaret,
    Result,
};

const CONFIG: &[u8] = b"[core]\n\trepositoryformatversion = 0\n\tbare = false\n";
const HEAD: &[u8] = b"ref: refs/heads/main\n";
const LOOSE_LIMIT: usize = format::DOCUMENT_LIMIT + 128 * 1024;
pub(super) const INDEX_LIMIT: usize = 2 * 1024 * 1024;
const COMMIT_LIMIT: usize = 4096;
pub(super) const HISTORY_REFS: &str = "writers-ide-history";
const TREE_LIMIT: usize = format::MAX_CHAPTERS * 80;
const REGULAR: &[u8] = b"100644";
const DIRECTORY: &[u8] = b"40000";

pub(super) struct Layout {
    pub(super) git: Dir,
    pub(super) heads: Dir,
    pub(super) objects: Dir,
    pub(super) chapters: Dir,
    pub(super) ids: [Identity; 5],
}

impl Layout {
    pub(super) fn initialize(root: &Dir) -> Result<Self> {
        root.create_dir(".git")?;
        root.create_dir(format::CHAPTERS)?;
        let git = disk::directory(root, ".git")?;
        initialize_git(&git, CONFIG)?;
        disk::write_new(&git, disk::WRITER, b"")?;
        Self::directories(root)
    }

    fn directories(root: &Dir) -> Result<Self> {
        let git = disk::directory(root, ".git")?;
        let refs = disk::directory(&git, "refs")?;
        let heads = disk::directory(&refs, "heads")?;
        let objects = disk::directory(&git, "objects")?;
        let chapters = disk::directory(root, format::CHAPTERS)?;
        let ids = [
            disk::dir_id(&git)?,
            disk::dir_id(&refs)?,
            disk::dir_id(&heads)?,
            disk::dir_id(&objects)?,
            disk::dir_id(&chapters)?,
        ];
        Ok(Self {
            git,
            heads,
            objects,
            chapters,
            ids,
        })
    }

    pub(super) fn open(root: &Dir) -> Result<Self> {
        if disk::read(root, format::MARKER, format::MARKER_BYTES.len())? != format::MARKER_BYTES {
            return Err("This folder is not a Writer's IDE desktop project.".into());
        }
        let layout = Self::directories(root)?;
        disk::allow_entries(&layout.git, |name| {
            matches!(
                name,
                "HEAD"
                    | "config"
                    | "refs"
                    | "objects"
                    | "index"
                    | "index.lock"
                    | disk::WRITER
                    | SETTINGS_DIR
            )
        })?;
        let refs = disk::directory(&layout.git, "refs")?;
        disk::allow_entries(&refs, |name| matches!(name, "heads" | HISTORY_REFS))?;
        disk::allow_entries(&layout.heads, |name| matches!(name, "main" | "main.lock"))?;
        disk::allow_entries(&layout.objects, |name| format::hex(name, 2))?;
        verify_head(&layout.git)?;
        if disk::read(&layout.git, "config", CONFIG.len())? != CONFIG {
            return Err(
                "Unsupported Git configuration or HEAD. Expected the app-managed main branch."
                    .into(),
            );
        }
        Ok(layout)
    }

    pub(super) fn main(&self) -> Result<(Oid, Vec<u8>, Identity)> {
        read_main(&self.heads)
    }
}

pub(super) fn verify_head(git: &Dir) -> Result<()> {
    if disk::read(git, "HEAD", HEAD.len())? != HEAD {
        return Err("Expected the app-managed main branch.".into());
    }
    Ok(())
}

pub(super) fn read_main(heads: &Dir) -> Result<(Oid, Vec<u8>, Identity)> {
    let (bytes, id) = disk::read_identified(heads, "main", 41)?;
    let text = std::str::from_utf8(&bytes)?;
    let hex = text
        .strip_suffix('\n')
        .ok_or("Invalid main branch reference.")?;
    if !format::hex(hex, 40) {
        return Err("Invalid main branch reference.".into());
    }
    Ok((Oid::from_str(hex)?, bytes, id))
}

fn initialize_git(git: &Dir, config: &[u8]) -> Result<()> {
    git.create_dir("objects")?;
    git.create_dir("refs")?;
    disk::directory(git, "refs")?.create_dir("heads")?;
    disk::write_new(git, "config", config)?;
    disk::write_new(git, "HEAD", HEAD)?;
    Ok(())
}

// libgit2 only sees these process-owned scratch files. Selected Git config, alternates,
// plugins and worktree paths never reach its repository or index APIs.
pub(super) struct Scratch {
    path: PathBuf,
    dir: Option<Dir>,
    objects: Dir,
}

pub(super) struct ScratchReader<'a> {
    scratch: &'a Scratch,
    sync_copy: bool,
}

impl Scratch {
    pub(super) fn new() -> Result<Self> {
        let parent_path = std::env::temp_dir().canonicalize()?;
        let parent = disk::native_dir(&parent_path)?;
        let name = format!("wide-project-{}", format::random_id()?);
        let options = cap_std::fs::DirBuilder::new();
        #[cfg(unix)]
        let options = {
            use cap_std::fs::DirBuilderExt;
            let mut options = options;
            options.mode(0o700);
            options
        };
        parent.create_dir_with(&name, &options)?;
        let dir = disk::directory(&parent, &name)?;
        let init = initialize_git(
            &dir,
            b"[core]\n\trepositoryformatversion = 0\n\tbare = true\n",
        )
        .and_then(|()| disk::directory(&dir, "objects"));
        match init {
            Ok(objects) => Ok(Self {
                path: parent_path.join(name),
                dir: Some(dir),
                objects,
            }),
            Err(error) => {
                let _ = dir.remove_open_dir_all();
                Err(error)
            }
        }
    }

    #[cfg(test)]
    pub(super) fn test_path(&self) -> &std::path::Path {
        &self.path
    }

    fn repo(&self) -> Result<Repository> {
        let repo = Repository::open_bare(&self.path)?;
        repo.set_config(&Config::new()?)?;
        Ok(repo)
    }

    pub(super) fn reader(&self) -> ScratchReader<'_> {
        ScratchReader {
            scratch: self,
            sync_copy: true,
        }
    }

    pub(super) fn prior_snapshot_reader(&self) -> ScratchReader<'_> {
        // Save never needs these process-owned read copies after returning or after a crash.
        #[cfg(test)]
        let sync_copy = super::write_profile::force_prior_scratch_sync();
        #[cfg(not(test))]
        let sync_copy = false;
        ScratchReader {
            scratch: self,
            sync_copy,
        }
    }

    pub(super) fn read(
        &self,
        objects: &Dir,
        oid: Oid,
        kind: ObjectType,
        limit: usize,
    ) -> Result<Vec<u8>> {
        self.reader().read(objects, oid, kind, limit)
    }
}

impl ScratchReader<'_> {
    pub(super) fn read(
        &self,
        objects: &Dir,
        oid: Oid,
        kind: ObjectType,
        limit: usize,
    ) -> Result<Vec<u8>> {
        self.read_observed(objects, oid, kind, limit, |_| {})
    }

    pub(super) fn read_observed(
        &self,
        objects: &Dir,
        oid: Oid,
        kind: ObjectType,
        limit: usize,
        copied: impl FnOnce(usize),
    ) -> Result<Vec<u8>> {
        let name = oid.to_string();
        let (prefix, name) = name.split_at(2);
        #[cfg(test)]
        let phase = Phase::prior_detail("prior_detail_read_source_loose_object");
        let source = disk::directory(objects, prefix)?;
        let compressed = disk::read(&source, name, LOOSE_LIMIT)?;
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::prior_detail("prior_detail_prepare_scratch_bucket");
        let private = bucket(&self.scratch.objects, prefix)?;
        #[cfg(test)]
        drop(phase);

        let _file = ScratchReadCopy::new(&private, name.to_owned(), &compressed, self.sync_copy)?;
        copied(compressed.len());

        #[cfg(test)]
        let phase = Phase::prior_detail("prior_detail_open_scratch_repo_and_odb");
        let repo = self.scratch.repo()?;
        let odb = repo.odb()?;
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::prior_detail("prior_detail_read_object_header");
        let (size, actual_kind) = odb.read_header(oid)?;
        if size > limit || actual_kind != kind {
            return Err("Saved Git object has an unexpected type or size.".into());
        }
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::prior_detail("prior_detail_read_object");
        let object = odb.read(oid)?;
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::prior_detail("prior_detail_verify_object_and_hash");
        if object.len() != size
            || object.kind() != kind
            || Oid::hash_object(kind, object.data())? != oid
        {
            return Err("Saved Git object does not match its identity.".into());
        }
        #[cfg(test)]
        drop(phase);
        Ok(object.data().to_vec())
    }
}

impl Scratch {
    pub(super) fn store(&self, objects: &Dir, kind: ObjectType, bytes: &[u8]) -> Result<Oid> {
        let oid = Oid::hash_object(kind, bytes)?;
        let name = oid.to_string();
        let (prefix, name) = name.split_at(2);
        let target = bucket(objects, prefix)?;
        if !disk::absent(&target, name)? {
            if self.read(objects, oid, kind, bytes.len())? != bytes {
                return Err("An existing Git object has unexpected contents.".into());
            }
            return Ok(oid);
        }
        let repo = self.repo()?;
        let odb = repo.odb()?;
        if odb.write(kind, bytes)? != oid {
            return Err("Unexpected Git object ID from libgit2.".into());
        }
        let private = disk::directory(&self.objects, prefix)?;
        let compressed = disk::read(&private, name, LOOSE_LIMIT)?;
        private.remove_file(name)?;
        Staged::temporary(&target, &compressed)?.publish_new(name, &compressed)?;
        Ok(oid)
    }

    pub(super) fn index_matches(
        &self,
        bytes: &[u8],
        canonical: &[u8],
        files: &Files,
    ) -> Result<bool> {
        if bytes == canonical {
            return Ok(true);
        }
        // With identical v2 paths and flags, any extension would also increase the size.
        if bytes.len() != canonical.len() || !bytes.starts_with(b"DIRC\0\0\0\x02") {
            return Ok(false);
        }
        let name = format!("index-check-{}", format::random_id()?);
        let dir = self.dir.as_ref().expect("scratch is live");
        let _staged = Staged::new(dir, name.clone(), bytes)?;
        let index = Index::open(&self.path.join(name))?;
        if index.version() != 2 || index.len() != files.chapters.len() + 1 {
            return Ok(false);
        }
        let chapter_matches = files.chapters.iter().all(|(id, &oid)| {
            let path = format!("{}/{}", format::CHAPTERS, format::filename(id));
            index_entry_matches(&index, path.as_ref(), oid)
        });
        Ok(chapter_matches
            && index_entry_matches(&index, format::MANIFEST.as_ref(), files.manifest))
    }

    pub(super) fn index(&self, files: &Files) -> Result<Vec<u8>> {
        let name = format!("index-{}", format::random_id()?);
        let mut index = Index::open(&self.path.join(&name))?;
        index.set_version(2)?;
        for (id, oid) in &files.chapters {
            let path = format!("{}/{}", format::CHAPTERS, format::filename(id));
            add_index_entry(&mut index, path, *oid)?;
        }
        add_index_entry(&mut index, format::MANIFEST.to_owned(), files.manifest)?;
        index.write()?;
        drop(index);
        let dir = self.dir.as_ref().expect("scratch is live");
        let bytes = disk::read(dir, &name, INDEX_LIMIT)?;
        dir.remove_file(name)?;
        Ok(bytes)
    }
}

impl Scratch {
    pub(super) fn close(&mut self) -> std::io::Result<()> {
        if let Some(dir) = self.dir.take() {
            dir.remove_open_dir_all()?;
        }
        Ok(())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

fn bucket(objects: &Dir, prefix: &str) -> Result<Dir> {
    match objects.create_dir(prefix) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    disk::directory(objects, prefix)
}

fn index_entry_matches(index: &Index, path: &std::path::Path, expected: Oid) -> bool {
    index.get_path(path, 0).is_some_and(|entry| {
        entry.id == expected
            && entry.mode == 0o100644
            && entry.flags as usize == entry.path.len()
            && entry.flags_extended == 0
    })
}

fn add_index_entry(index: &mut Index, path: String, id: Oid) -> Result<()> {
    index.add(&IndexEntry {
        ctime: IndexTime::new(0, 0),
        mtime: IndexTime::new(0, 0),
        dev: 0,
        ino: 0,
        mode: 0o100644,
        uid: 0,
        gid: 0,
        file_size: 0,
        id,
        flags: path.len() as u16,
        flags_extended: 0,
        path: path.into_bytes(),
    })?;
    Ok(())
}

#[derive(Clone)]
pub(super) struct Files {
    pub(super) manifest: Oid,
    pub(super) chapters: BTreeMap<String, Oid>,
}

pub(super) fn parent(scratch: &Scratch, objects: &Dir, commit: Oid) -> Result<Option<Oid>> {
    let bytes = scratch.read(objects, commit, ObjectType::Commit, COMMIT_LIMIT)?;
    parse_parent(&bytes)
}

pub(super) fn undo_edge(
    scratch: &Scratch,
    objects: &Dir,
    child: Oid,
) -> Result<(Option<Oid>, Option<HistoryCaret>)> {
    let bytes = scratch.read(objects, child, ObjectType::Commit, COMMIT_LIMIT)?;
    let parent = parse_parent(&bytes)?;
    Ok((parent, HistoryCaret::from_commit(&bytes)))
}

pub(super) fn read_caret(scratch: &Scratch, objects: &Dir, child: Oid) -> Option<HistoryCaret> {
    let bytes = scratch
        .prior_snapshot_reader()
        .read(objects, child, ObjectType::Commit, COMMIT_LIMIT)
        .ok()?;
    HistoryCaret::from_commit(&bytes)
}

fn parse_parent(bytes: &[u8]) -> Result<Option<Oid>> {
    let headers = bytes
        .split(|&byte| byte == b'\n')
        .take_while(|line| !line.is_empty());
    let mut parents = headers.filter_map(|line| line.strip_prefix(b"parent "));
    let parent = parents.next().map(std::str::from_utf8).transpose()?;
    if parents.next().is_some() || parent.is_some_and(|id| !format::hex(id, 40)) {
        return Err("Unsupported project history parent.".into());
    }
    Ok(parent.map(Oid::from_str).transpose()?)
}

impl Files {
    pub(super) fn read(scratch: &Scratch, objects: &Dir, pin: Oid) -> Result<Self> {
        Self::read_with(&scratch.reader(), objects, pin)
    }

    pub(super) fn read_with(reader: &ScratchReader<'_>, objects: &Dir, pin: Oid) -> Result<Self> {
        let commit = reader.read(objects, pin, ObjectType::Commit, COMMIT_LIMIT)?;
        let line = commit.split(|&b| b == b'\n').next().unwrap_or_default();
        let oid = line
            .strip_prefix(b"tree ")
            .ok_or("Invalid saved commit tree.")?;
        let oid = std::str::from_utf8(oid)?;
        if !format::hex(oid, 40) {
            return Err("Invalid saved commit tree ID.".into());
        }
        let tree = reader.read(objects, Oid::from_str(oid)?, ObjectType::Tree, TREE_LIMIT)?;
        let mut tree = tree.as_slice();
        let (name, chapters) = read_entry(&mut tree, DIRECTORY)?;
        if name != format::CHAPTERS {
            return Err("Unexpected saved chapter directory.".into());
        }
        let (name, manifest) = read_entry(&mut tree, REGULAR)?;
        if name != format::MANIFEST || !tree.is_empty() {
            return Err("Unexpected saved project tree.".into());
        }
        let chapter_tree = reader.read(objects, chapters, ObjectType::Tree, TREE_LIMIT)?;
        let mut tree = chapter_tree.as_slice();
        let mut chapters = BTreeMap::<String, Oid>::new();
        while !tree.is_empty() {
            let (name, oid) = read_entry(&mut tree, REGULAR)?;
            let id = name
                .strip_suffix(".json")
                .ok_or("Unexpected chapter filename.")?;
            if !format::hex(id, 32)
                || chapters
                    .last_key_value()
                    .is_some_and(|(last, _)| last.as_str() >= id)
            {
                return Err("Unexpected or unordered saved chapter entries.".into());
            }
            chapters.insert(id.to_owned(), oid);
        }
        Ok(Self { manifest, chapters })
    }

    pub(super) fn commit(
        &self,
        scratch: &Scratch,
        objects: &Dir,
        parent: Option<Oid>,
    ) -> Result<Oid> {
        self.commit_with_message(scratch, objects, parent, "Save project\n")
    }

    pub(super) fn commit_with_message(
        &self,
        scratch: &Scratch,
        objects: &Dir,
        parent: Option<Oid>,
        message: &str,
    ) -> Result<Oid> {
        let mut tree = Vec::new();
        for (id, oid) in &self.chapters {
            write_entry(&mut tree, REGULAR, &format::filename(id), *oid);
        }
        let chapters = scratch.store(objects, ObjectType::Tree, &tree)?;
        tree.clear();
        write_entry(&mut tree, DIRECTORY, format::CHAPTERS, chapters);
        write_entry(&mut tree, REGULAR, format::MANIFEST, self.manifest);
        let tree = scratch.store(objects, ObjectType::Tree, &tree)?;
        let mut commit = format!("tree {tree}\n");
        if let Some(parent) = parent {
            commit.push_str(&format!("parent {parent}\n"));
        }
        let seconds = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let author = format!("Writer's IDE <local@writers-ide.invalid> {seconds} +0000");
        commit.push_str(&format!("author {author}\ncommitter {author}\n\n"));
        if message.len() > COMMIT_LIMIT - commit.len() {
            return Err("Project commit message exceeds the commit size limit.".into());
        }
        commit.push_str(message);
        scratch.store(objects, ObjectType::Commit, commit.as_bytes())
    }
}

fn write_entry(tree: &mut Vec<u8>, mode: &[u8], name: &str, oid: Oid) {
    tree.extend_from_slice(mode);
    tree.push(b' ');
    tree.extend_from_slice(name.as_bytes());
    tree.push(0);
    tree.extend_from_slice(oid.as_bytes());
}

fn read_entry<'a>(tree: &mut &'a [u8], mode: &[u8]) -> Result<(&'a str, Oid)> {
    let rest = tree
        .strip_prefix(mode)
        .and_then(|rest| rest.strip_prefix(b" "))
        .ok_or("Unexpected Git tree mode.")?;
    let nul = rest
        .iter()
        .position(|&b| b == 0)
        .ok_or("Invalid Git tree entry.")?;
    let (name, rest) = rest.split_at(nul);
    let rest = &rest[1..];
    let (oid, rest) = rest
        .split_at_checked(20)
        .ok_or("Truncated Git tree entry.")?;
    *tree = rest;
    Ok((std::str::from_utf8(name)?, Oid::from_bytes(oid)?))
}
