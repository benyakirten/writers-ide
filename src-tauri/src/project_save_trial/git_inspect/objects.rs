use std::{
    env,
    fs::{self, File},
    io::{self, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use cap_std::{ambient_authority, fs::Dir};
use tempfile::TempDir;

use super::{
    has_ancestor, open_dir, read_at_most, read_small_file, TrialResult, CHAPTERS, DOCUMENT_LIMIT,
    FIVE, MANIFEST, MANIFEST_LIMIT, SIX,
};

const OID_LENGTH: usize = 40;
const LOOSE_LIMIT: usize = DOCUMENT_LIMIT + 16 * 1024;
const COMMIT_LIMIT: usize = 4096;
const TREE_LIMIT: usize = 512;
const GIT_TIME_LIMIT: Duration = Duration::from_secs(10);

pub(super) struct Files {
    pub(super) manifest: Vec<u8>,
    pub(super) chapter_five: Vec<u8>,
    pub(super) chapter_six: Vec<u8>,
}

pub(super) fn read_snapshot(root: &Dir, source_id: (u64, u64)) -> TrialResult<(String, Files)> {
    let source_git = open_dir(root, ".git")?;
    for name in ["commondir", "packed-refs"] {
        refuse_entry(&source_git, name)?;
    }
    let refs = open_dir(&source_git, "refs")?;
    let heads = open_dir(&refs, "heads")?;
    let saved_ref = read_small_file(&heads, "main", OID_LENGTH + 1)?;
    let commit = saved_ref
        .strip_suffix(b"\n")
        .ok_or("Invalid loose main ref.")?;
    let commit = oid_text(commit)?;

    let source_objects = open_dir(&source_git, "objects")?;
    check_object_layout(&source_objects)?;
    let git = IsolatedGit::new(source_objects, source_id)?;
    // Follow only the pinned commit, its two trees, and the three known blobs.
    let commit_bytes = git.read(commit, "commit", COMMIT_LIMIT)?;
    let root_tree = commit_tree(&commit_bytes)?;
    let root_tree = git.read(root_tree, "tree", TREE_LIMIT)?;
    let [chapters, manifest] = read_tree(&root_tree, [("40000", CHAPTERS), ("100644", MANIFEST)])?;
    let chapters = git.read(&chapters, "tree", TREE_LIMIT)?;
    let [five, six] = read_tree(&chapters, [("100644", FIVE), ("100644", SIX)])?;
    let files = Files {
        manifest: git.read(&manifest, "blob", MANIFEST_LIMIT)?,
        chapter_five: git.read(&five, "blob", DOCUMENT_LIMIT)?,
        chapter_six: git.read(&six, "blob", DOCUMENT_LIMIT)?,
    };
    Ok((commit.to_owned(), files))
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

fn oid_text(bytes: &[u8]) -> TrialResult<&str> {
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

struct IsolatedGit {
    source_objects: Dir,
    scratch: TempDir,
    program: PathBuf,
    deadline: Instant,
}

impl IsolatedGit {
    fn new(source_objects: Dir, source_id: (u64, u64)) -> TrialResult<Self> {
        let program = git_program()?;
        let temp_parent = env::temp_dir().canonicalize()?;
        let directory = Dir::open_ambient_dir(&temp_parent, ambient_authority())?;
        if has_ancestor(&directory, source_id)? {
            return Err("The application temporary folder is inside the Git sample.".into());
        }
        let scratch = tempfile::Builder::new()
            .prefix("wide-git-inspect-")
            .tempdir_in(temp_parent)?;
        let path = scratch.path();
        fs::create_dir(path.join("objects"))?;
        fs::create_dir(path.join("refs"))?;
        fs::write(path.join("HEAD"), b"ref: refs/heads/main\n")?;
        // This is a synthetic bare repository. No config, hooks, index, alternates, or refs
        // from the picked repository are made available to Git.
        Ok(Self {
            source_objects,
            scratch,
            program,
            deadline: Instant::now() + GIT_TIME_LIMIT,
        })
    }

    fn read(&self, id: &str, kind: &str, limit: usize) -> TrialResult<Vec<u8>> {
        let (prefix, filename) = id.split_at(2);
        let source = open_dir(&self.source_objects, prefix)?;
        let compressed = read_small_file(&source, filename, LOOSE_LIMIT)?;
        let bucket = self.scratch.path().join("objects").join(prefix);
        fs::create_dir_all(&bucket)?;
        fs::write(bucket.join(filename), compressed)?;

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

    fn run(&self, args: &[&str], input: &[u8], output_limit: usize) -> TrialResult<Vec<u8>> {
        if Instant::now() >= self.deadline {
            return Err("Reading the Git sample timed out.".into());
        }
        let path = self.scratch.path();
        let mut stdin = tempfile::tempfile_in(path)?;
        stdin.write_all(input)?;
        stdin.rewind()?;
        let mut stdout = tempfile::tempfile_in(path)?;
        let command = isolated_command(&self.program, path);
        let mut child = command_for_object(command, args, stdin, stdout.try_clone()?)
            .spawn()
            .map_err(|error| format!("Could not start Git: {error}"))?;
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(_)) => return Err("Git refused a loose sample object.".into()),
                Ok(None) if Instant::now() < self.deadline => {
                    thread::sleep(Duration::from_millis(5))
                }
                outcome => {
                    let _ = child.kill();
                    let _ = child.wait();
                    outcome?;
                    return Err("Reading the Git sample timed out.".into());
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
