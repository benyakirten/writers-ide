use std::{
    env,
    fs::{self, File},
    io::{self, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use tempfile::TempDir;

#[cfg(feature = "git2-package-trial")]
mod embedded;
#[cfg(feature = "git2-package-trial")]
mod recovery;
#[cfg(feature = "git2-package-trial")]
pub(super) use recovery::RecoveryHistory;
#[cfg(all(test, feature = "git2-package-trial"))]
pub(super) use recovery::BYTE_BUDGET_EXCEEDED;

use super::{
    has_ancestor, open_dir, read_at_most, read_small_file, TrialResult, CHAPTERS, DOCUMENT_LIMIT,
    FIVE, MANIFEST, MANIFEST_LIMIT, SIX,
};

const OID_LENGTH: usize = 40;
const LOOSE_LIMIT: usize = DOCUMENT_LIMIT + 16 * 1024;
const COMMIT_LIMIT: usize = 4096;
const TREE_LIMIT: usize = 512;
const GIT_TIME_LIMIT: Duration = Duration::from_secs(10);
pub(super) const INDEX_LIMIT: usize = 64 * 1024;
pub(super) const INDEX: &str = "index";
const INDEX_ENTRIES_LIMIT: usize = 1024;
pub(super) const INDEX_DIRTY: &str =
    "The Git staging index differs from the saved revision. Nothing was replaced.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::project_save_trial) enum Backend {
    #[default]
    Command,
    #[cfg(feature = "git2-package-trial")]
    Embedded,
}

pub(super) struct Files {
    pub(super) manifest: Vec<u8>,
    pub(super) chapter_five: Vec<u8>,
    pub(super) chapter_six: Vec<u8>,
}

pub(super) fn loose_heads(source_git: &Dir) -> TrialResult<Dir> {
    for name in ["commondir", "packed-refs"] {
        refuse_entry(source_git, name)?;
    }
    let refs = open_dir(source_git, "refs")?;
    Ok(open_dir(&refs, "heads")?)
}

pub(super) fn read_main(heads: &Dir) -> TrialResult<String> {
    let saved_ref = read_small_file(heads, "main", OID_LENGTH + 1)?;
    let commit = parse_oid_line(&saved_ref)?;
    Ok(commit.to_owned())
}

pub(super) fn loose_objects(source_git: &Dir) -> TrialResult<Dir> {
    let objects = open_dir(source_git, "objects")?;
    check_object_layout(&objects)?;
    Ok(objects)
}

pub(super) fn read_snapshot(
    root: &Dir,
    source_id: (u64, u64),
    backend: Backend,
) -> TrialResult<(String, Files)> {
    let snapshot = SnapshotObjects::open(root, source_id, backend)?;
    let [five, six] = snapshot.chapter_ids()?;
    let files = Files {
        manifest: snapshot.read_manifest()?,
        chapter_five: snapshot.read_body(&five)?,
        chapter_six: snapshot.read_body(&six)?,
    };
    Ok((snapshot.commit, files))
}

pub(super) struct SnapshotObjects {
    git: IsolatedGit,
    pub(super) commit: String,
    #[cfg(feature = "git2-package-trial")]
    tree: String,
    chapters: String,
    manifest: String,
}

impl SnapshotObjects {
    pub(super) fn open(root: &Dir, source_id: (u64, u64), backend: Backend) -> TrialResult<Self> {
        let source_git = open_dir(root, ".git")?;
        let heads = loose_heads(&source_git)?;
        let commit = read_main(&heads)?;
        let source_objects = loose_objects(&source_git)?;
        let git = IsolatedGit::new(source_objects, source_id, backend)?;
        let commit_bytes = git.read(&commit, "commit", COMMIT_LIMIT)?;
        let tree = commit_tree(&commit_bytes)?;
        let root_tree = git.read(tree, "tree", TREE_LIMIT)?;
        let [chapters, manifest] =
            read_tree(&root_tree, [("40000", CHAPTERS), ("100644", MANIFEST)])?;
        Ok(Self {
            git,
            commit,
            #[cfg(feature = "git2-package-trial")]
            tree: tree.to_owned(),
            chapters,
            manifest,
        })
    }

    pub(super) fn read_manifest(&self) -> TrialResult<Vec<u8>> {
        self.git.read(&self.manifest, "blob", MANIFEST_LIMIT)
    }

    pub(super) fn chapter_ids(&self) -> TrialResult<[String; 2]> {
        let chapters = self.git.read(&self.chapters, "tree", TREE_LIMIT)?;
        read_tree(&chapters, [("100644", FIVE), ("100644", SIX)])
    }

    pub(super) fn read_body(&self, id: &str) -> TrialResult<Vec<u8>> {
        self.git.read(id, "blob", DOCUMENT_LIMIT)
    }

    #[cfg(feature = "git2-package-trial")]
    pub(super) fn index_matches(&self, original: &[u8]) -> TrialResult<bool> {
        let Engine::Embedded(engine) = &self.git.engine else {
            return Err("Catalog verification requires embedded Git.".into());
        };
        engine.index_matches(self.git.scratch.path(), &self.tree, original)
    }
}

fn refuse_entry(dir: &Dir, name: &str) -> TrialResult<()> {
    match dir.symlink_metadata(name) {
        Ok(_) => Err("Packed, linked-worktree, and alternate Git stores are not supported.".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn check_object_layout(objects: &Dir) -> TrialResult<()> {
    match objects.symlink_metadata("info") {
        Ok(_) => {
            let info = open_dir(objects, "info")?;
            refuse_entry(&info, "alternates")?;
            refuse_entry(&info, "http-alternates")?;
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    match objects.symlink_metadata("pack") {
        Ok(_) => {
            let pack = open_dir(objects, "pack")?;
            if pack.entries()?.next().is_some() {
                return Err("Packed Git objects are not supported.".into());
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn parse_oid_line(bytes: &[u8]) -> TrialResult<&str> {
    let oid = bytes
        .strip_suffix(b"\n")
        .ok_or("Invalid Git object ID line.")?;
    oid_text(oid)
}

pub(super) fn oid_text(bytes: &[u8]) -> TrialResult<&str> {
    if bytes.len() != OID_LENGTH
        || !bytes
            .iter()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err("Expected a full lowercase Git object ID.".into());
    }
    Ok(std::str::from_utf8(bytes)?)
}

fn commit_tree(commit: &[u8]) -> TrialResult<&str> {
    let (tree_line, _) = commit
        .split_at_checked(OID_LENGTH + 6)
        .ok_or("Invalid commit tree header.")?;
    let tree = tree_line
        .strip_prefix(b"tree ")
        .and_then(|line| line.strip_suffix(b"\n"))
        .ok_or("Invalid commit tree header.")?;
    oid_text(tree)
}

fn read_tree(mut tree: &[u8], entries: [(&str, &str); 2]) -> TrialResult<[String; 2]> {
    let mut ids = [String::new(), String::new()];
    for ((mode, name), id) in entries.into_iter().zip(&mut ids) {
        let header = format!("{mode} {name}\0");
        tree = tree
            .strip_prefix(header.as_bytes())
            .ok_or("Unexpected saved Git tree layout.")?;
        let (hash, rest) = tree
            .split_at_checked(OID_LENGTH / 2)
            .ok_or("Truncated saved Git tree.")?;
        *id = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        tree = rest;
    }
    if !tree.is_empty() {
        return Err("Unexpected extra entries in the saved Git tree.".into());
    }
    Ok(ids)
}

pub(super) struct PreparedCommit {
    git: IsolatedGit,
    objects: [WrittenObject; 6],
    base_tree: String,
}

struct WrittenObject {
    id: String,
    kind: &'static str,
    limit: usize,
}

impl PreparedCommit {
    pub(super) fn build(
        backend: Backend,
        source_objects: Dir,
        source_id: (u64, u64),
        base: &str,
        manifest: &[u8],
        chapter_five: &[u8],
        chapter_six: &[u8],
    ) -> TrialResult<Self> {
        oid_text(base.as_bytes())?;
        let git = IsolatedGit::new(source_objects, source_id, backend)?;
        // Stage the parent commit and its trees for commit-tree and index comparison.
        // They are not part of the set of objects to publish.
        let base_bytes = git.read(base, "commit", COMMIT_LIMIT)?;
        let base_tree = commit_tree(&base_bytes)?.to_owned();
        let root = git.read(&base_tree, "tree", TREE_LIMIT)?;
        let [chapters, _] = read_tree(&root, [("40000", CHAPTERS), ("100644", MANIFEST)])?;
        let chapters = git.read(&chapters, "tree", TREE_LIMIT)?;
        read_tree(&chapters, [("100644", FIVE), ("100644", SIX)])?;
        let manifest = git.write_blob(manifest, MANIFEST_LIMIT)?;
        let five = git.write_blob(chapter_five, DOCUMENT_LIMIT)?;
        let six = git.write_blob(chapter_six, DOCUMENT_LIMIT)?;
        let chapters = git.write_tree([(FIVE, &five.id, false), (SIX, &six.id, false)])?;
        let root = git.write_tree([
            (CHAPTERS, &chapters.id, true),
            (MANIFEST, &manifest.id, false),
        ])?;
        let commit = git.write_commit(&root.id, base)?;
        Ok(Self {
            git,
            objects: [manifest, five, six, chapters, root, commit],
            base_tree,
        })
    }

    pub(super) fn id(&self) -> &str {
        &self.objects[5].id
    }

    pub(super) fn replacement_index(&self, original: &[u8]) -> TrialResult<Vec<u8>> {
        #[cfg(feature = "git2-package-trial")]
        if let Engine::Embedded(engine) = &self.git.engine {
            return engine.replacement_index(
                self.git.scratch.path(),
                &self.base_tree,
                &self.objects[4].id,
                original,
            );
        }
        let path = self.git.scratch.path().join(INDEX);
        self.git.run(&["read-tree", &self.base_tree], b"", 0)?;
        let expected = self.git.index_entries()?;
        fs::write(&path, original)?;
        let actual = self.git.index_entries().map_err(|_| INDEX_DIRTY)?;
        if actual != expected {
            return Err(INDEX_DIRTY.into());
        }
        // Do not carry flags or extensions from the selected repository into the new index.
        fs::remove_file(path)?;
        self.git.run(&["read-tree", &self.objects[4].id], b"", 0)?;
        let scratch = Dir::open_ambient_dir(self.git.scratch.path(), ambient_authority())?;
        read_small_file(&scratch, INDEX, INDEX_LIMIT)
    }

    pub(super) fn publish_objects(&self) -> TrialResult<()> {
        for object in &self.objects {
            self.publish_object(object)?;
        }
        Ok(())
    }

    fn publish_object(&self, object: &WrittenObject) -> TrialResult<()> {
        let (prefix, name) = object.id.split_at(2);
        let scratch = Dir::open_ambient_dir(self.git.scratch.path(), ambient_authority())?;
        let scratch_objects = open_dir(&scratch, "objects")?;
        let scratch_bucket = open_dir(&scratch_objects, prefix)?;
        let compressed = read_small_file(&scratch_bucket, name, LOOSE_LIMIT)?;

        let source = &self.git.source_objects;
        match source.create_dir(prefix) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        let bucket = open_dir(source, prefix)?;
        if self.check_existing_object(&bucket, name, object, &compressed)? {
            return Ok(());
        }
        let lock_name = format!("{name}.lock");
        let staged = StagedFile::new(&bucket, &lock_name, &compressed)?;
        if !self.check_existing_object(&bucket, name, object, &compressed)? {
            staged.publish(name)?;
        }
        Ok(())
    }

    fn check_existing_object(
        &self,
        bucket: &Dir,
        name: &str,
        object: &WrittenObject,
        compressed: &[u8],
    ) -> TrialResult<bool> {
        match bucket.symlink_metadata(name) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        }
        let existing = read_small_file(bucket, name, LOOSE_LIMIT)?;
        if existing != compressed {
            // Git can encode the same object using a different compression level. Verify
            // its contents instead of replacing an existing object.
            let expected = self.git.read_local(&object.id, object.kind, object.limit)?;
            let actual = self.git.read(&object.id, object.kind, object.limit)?;
            if actual != expected {
                return Err("An existing loose Git object has unexpected contents.".into());
            }
        }
        Ok(true)
    }
}

// Only remove locks we created. In particular, never clear main.lock from another writer.
pub(super) struct StagedFile<'a> {
    dir: &'a Dir,
    name: &'a str,
    published: bool,
}

impl<'a> StagedFile<'a> {
    pub(super) fn new(dir: &'a Dir, name: &'a str, bytes: &[u8]) -> TrialResult<Self> {
        let (staged, mut file) = Self::create(dir, name)?;
        let result = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        result?;
        Ok(staged)
    }

    pub(super) fn create(dir: &'a Dir, name: &'a str) -> TrialResult<(Self, cap_std::fs::File)> {
        let mut options = OpenOptions::new();
        options
            .write(true)
            .create_new(true)
            .follow(FollowSymlinks::No);
        let file = dir.open_with(name, &options)?;
        let staged = Self {
            dir,
            name,
            published: false,
        };
        Ok((staged, file))
    }

    pub(super) fn publish(mut self, destination: &str) -> TrialResult<()> {
        self.dir.rename(self.name, self.dir, destination)?;
        self.published = true;
        Ok(())
    }
}

impl Drop for StagedFile<'_> {
    fn drop(&mut self) {
        if !self.published {
            let _ = self.dir.remove_file(self.name);
        }
    }
}

enum Engine {
    Command {
        program: PathBuf,
        deadline: Instant,
    },
    #[cfg(feature = "git2-package-trial")]
    Embedded(embedded::Embedded),
}

struct IsolatedGit {
    source_objects: Dir,
    scratch: TempDir,
    engine: Engine,
}

fn scratch_repository(source_id: (u64, u64)) -> TrialResult<TempDir> {
    let temp_parent = env::temp_dir().canonicalize()?;
    let directory = Dir::open_ambient_dir(&temp_parent, ambient_authority())?;
    if has_ancestor(&directory, source_id)? {
        return Err("The application temporary folder is inside the Git sample.".into());
    }
    let scratch = tempfile::Builder::new()
        .prefix("wide-git-inspect-")
        .tempdir_in(temp_parent)?;
    let path = scratch.path();
    // Do not make any repository metadata from the picked folder available to Git.
    fs::create_dir(path.join("objects"))?;
    fs::create_dir(path.join("refs"))?;
    fs::write(path.join("HEAD"), b"ref: refs/heads/main\n")?;
    Ok(scratch)
}

impl IsolatedGit {
    fn new(source_objects: Dir, source_id: (u64, u64), backend: Backend) -> TrialResult<Self> {
        let scratch = scratch_repository(source_id)?;
        let path = scratch.path();
        let engine = match backend {
            Backend::Command => Engine::Command {
                program: git_program()?,
                deadline: Instant::now() + GIT_TIME_LIMIT,
            },
            #[cfg(feature = "git2-package-trial")]
            Backend::Embedded => Engine::Embedded(embedded::Embedded::open(path)?),
        };
        Ok(Self {
            source_objects,
            scratch,
            engine,
        })
    }

    fn read(&self, id: &str, kind: &str, limit: usize) -> TrialResult<Vec<u8>> {
        let (prefix, filename) = id.split_at(2);
        let source = open_dir(&self.source_objects, prefix)?;
        let compressed = read_small_file(&source, filename, LOOSE_LIMIT)?;
        let bucket = self.scratch.path().join("objects").join(prefix);
        fs::create_dir_all(&bucket)?;
        fs::write(bucket.join(filename), compressed)?;
        self.read_local(id, kind, limit)
    }

    fn read_local(&self, id: &str, kind: &str, limit: usize) -> TrialResult<Vec<u8>> {
        #[cfg(feature = "git2-package-trial")]
        if let Engine::Embedded(engine) = &self.engine {
            return engine.read(id, kind, limit);
        }
        // Git's batch metadata request reads the loose header without allocating the body.
        // Only request the body after checking its type and declared uncompressed size.
        let input = format!("{id}\n");
        let info = self.run(&["cat-file", "--batch-check"], input.as_bytes(), 128)?;
        let head = format!("{id} {kind} ");
        let size = std::str::from_utf8(&info)?
            .strip_prefix(&head)
            .and_then(|info| info.strip_suffix('\n'))
            .and_then(|size| size.parse::<usize>().ok())
            .filter(|size| *size <= limit)
            .ok_or("Git object has an unexpected type or exceeds its size limit.")?;
        let body = self.run(&["cat-file", kind, id], b"", size)?;
        if body.len() != size {
            return Err("Unexpected Git object length.".into());
        }
        // Do not trust the filename alone to bind these bytes to the pinned object ID.
        let hash = self.run(
            &["hash-object", "--no-filters", "-t", kind, "--stdin"],
            &body,
            OID_LENGTH + 1,
        )?;
        if hash.strip_suffix(b"\n") != Some(id.as_bytes()) {
            return Err("Loose Git object does not match its object ID.".into());
        }
        Ok(body)
    }

    fn index_entries(&self) -> TrialResult<Vec<u8>> {
        // Include staged modes and blob IDs, skip/assume flags, and any recorded resolution.
        self.run(
            &["ls-files", "-v", "--stage", "--resolve-undo", "-z"],
            b"",
            INDEX_ENTRIES_LIMIT,
        )
    }

    fn write_blob(&self, bytes: &[u8], limit: usize) -> TrialResult<WrittenObject> {
        let id = match &self.engine {
            Engine::Command { .. } => {
                self.write_command(&["hash-object", "-w", "--no-filters", "--stdin"], bytes)?
            }
            #[cfg(feature = "git2-package-trial")]
            Engine::Embedded(engine) => engine.write_blob(bytes)?,
        };
        Ok(WrittenObject {
            id,
            kind: "blob",
            limit,
        })
    }

    fn write_tree(&self, entries: [(&str, &str, bool); 2]) -> TrialResult<WrittenObject> {
        let id = match &self.engine {
            Engine::Command { .. } => {
                let mut input = Vec::new();
                for (name, id, directory) in entries {
                    let mode = if directory {
                        "040000 tree"
                    } else {
                        "100644 blob"
                    };
                    writeln!(input, "{mode} {id}\t{name}")?;
                }
                self.write_command(&["mktree"], &input)?
            }
            #[cfg(feature = "git2-package-trial")]
            Engine::Embedded(engine) => engine.write_tree(entries)?,
        };
        Ok(WrittenObject {
            id,
            kind: "tree",
            limit: TREE_LIMIT,
        })
    }

    fn write_commit(&self, tree: &str, base: &str) -> TrialResult<WrittenObject> {
        let id = match &self.engine {
            Engine::Command { .. } => self.write_command(
                &[
                    "-c",
                    "user.name=WIDE Snapshot Trial",
                    "-c",
                    "user.email=trial@example.invalid",
                    "commit-tree",
                    tree,
                    "-p",
                    base,
                    "-m",
                    "Save trial snapshot",
                ],
                b"",
            )?,
            #[cfg(feature = "git2-package-trial")]
            Engine::Embedded(engine) => engine.write_commit(tree, base)?,
        };
        Ok(WrittenObject {
            id,
            kind: "commit",
            limit: COMMIT_LIMIT,
        })
    }

    fn write_command(&self, args: &[&str], input: &[u8]) -> TrialResult<String> {
        let output = self.run(args, input, OID_LENGTH + 1)?;
        Ok(parse_oid_line(&output)?.to_owned())
    }

    fn run(&self, args: &[&str], input: &[u8], output_limit: usize) -> TrialResult<Vec<u8>> {
        let (program, deadline) = match &self.engine {
            Engine::Command { program, deadline } => (program, *deadline),
            #[cfg(feature = "git2-package-trial")]
            Engine::Embedded(_) => {
                return Err("The embedded Git trial cannot run Git commands.".into())
            }
        };
        if Instant::now() >= deadline {
            return Err("The isolated Git operation timed out.".into());
        }
        let path = self.scratch.path();
        let mut stdin = tempfile::tempfile_in(path)?;
        stdin.write_all(input)?;
        stdin.rewind()?;
        let mut stdout = tempfile::tempfile_in(path)?;
        let command = isolated_command(program, path);
        let mut child = command_for_object(command, args, stdin, stdout.try_clone()?)
            .spawn()
            .map_err(|error| format!("Could not start Git: {error}"))?;
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(_)) => return Err("Git refused an isolated sample operation.".into()),
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
                outcome => {
                    let _ = child.kill();
                    let _ = child.wait();
                    outcome?;
                    return Err("The isolated Git operation timed out.".into());
                }
            }
        }
        stdout.rewind()?;
        let bytes = read_at_most(stdout, output_limit)?;
        if bytes.len() > output_limit {
            return Err("Git returned more data than expected.".into());
        }
        Ok(bytes)
    }
}

fn command_for_object(mut command: Command, args: &[&str], stdin: File, stdout: File) -> Command {
    command
        .args([
            "--no-pager",
            "--no-replace-objects",
            "--git-dir=.",
            "--bare",
        ])
        .args(args)
        .stdin(stdin)
        .stdout(stdout)
        .stderr(Stdio::null());
    command
}

pub(super) fn git_program() -> TrialResult<PathBuf> {
    let path = env::var_os("PATH").ok_or("Git is required on the application PATH.")?;
    let executable = if cfg!(windows) { "git.exe" } else { "git" };
    env::split_paths(&path)
        .filter(|entry| entry.is_absolute())
        .map(|entry| entry.join(executable))
        .find(|path| path.is_file())
        .ok_or_else(|| "Git is required on the application PATH.".into())
}

pub(super) fn isolated_command(program: &Path, working_dir: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .current_dir(working_dir)
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", working_dir.join("no-global-config"))
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C");
    #[cfg(windows)]
    if let Some(system_root) = env::var_os("SystemRoot") {
        command.env("SystemRoot", system_root);
    }
    command
}
