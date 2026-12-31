use super::*;
use crate::plugin_native::{activation::Opening, fixture::PROJECT, wire::READ_BYTES};
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::TempDir;

const CHAPTER: &str = "chapters/one.json";
const BODY: &[u8] = &[42; 16_384];

struct Tree {
    scratch: TempDir,
    root: PathBuf,
    driver: Driver,
    start: Start,
    token: String,
    sequence: u32,
}

impl Tree {
    fn new() -> Self {
        let mut tree = Self::pending();
        confirm(&mut tree.start, &tree.token);
        tree
    }

    fn pending() -> Self {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path().join("project");
        fs::create_dir_all(root.join("chapters")).unwrap();
        fs::write(root.join(CHAPTER), BODY).unwrap();
        fs::write(root.join("project.json"), b"{}").unwrap();
        fs::write(root.join(".notes"), CONTENT).unwrap();
        fs::write(root.join(".gitignore"), b"ignored.bin").unwrap();
        fs::write(root.join("ignored.bin"), CONTENT).unwrap();
        fs::write(root.join("empty"), []).unwrap();
        fs::write(root.join("café %2F.txt"), CONTENT).unwrap();
        fs::write(scratch.path().join("outside"), b"outside").unwrap();
        let mut start = Start::new();
        let token = start.attach();
        let project = disk::Project::bind(
            start.opening.as_ref().unwrap(),
            &scratch,
            &[
                CHAPTER,
                "project.json",
                ".notes",
                "ignored.bin",
                "empty",
                "café %2F.txt",
                "chapters",
                "internal",
                "external",
                "linked/one.json",
                "hard",
                "fifo",
                "missing",
            ],
            &["chapters"],
        )
        .unwrap();
        let driver = Driver {
            source: Source::Disk(Arc::new(project)),
            ..Driver::default()
        };
        Self {
            scratch,
            root,
            driver,
            start,
            token,
            sequence: 0,
        }
    }

    async fn submit(&mut self, path: &str, hold: Option<Pause>) -> oneshot::Receiver<Response> {
        self.sequence += 1;
        let raw = json!({"v":1,"op":"read","requestId":self.sequence.to_string(),"credential":self.token,"path":path});
        self.driver
            .submit(&mut self.start, &raw.to_string(), hold)
            .await
    }

    async fn read(&mut self, path: &str) -> Response {
        let result = self.submit(path, None).await;
        drain(&mut self.driver, self.start.now).await;
        result.await.unwrap()
    }
}

#[test]
fn waits_for_confirmation_and_suppresses_completed_disk_bytes_after_close() {
    run(async {
        let mut tree = Tree::pending();
        let (hold, reached, resume) = pause();
        let result = tree.submit(CHAPTER, Some(hold)).await;
        tree.driver.tick(tree.start.now).await;
        assert!(tree.driver.jobs[0].worker.is_none());
        confirm(&mut tree.start, &tree.token);
        tree.driver.tick(tree.start.now).await;
        reached.await.unwrap();
        resume.send(()).unwrap();
        let worker = tree.driver.jobs[0].worker.as_ref().unwrap();
        while !worker.is_finished() {
            tokio::task::yield_now().await;
        }
        tree.start.opening = None;
        drain(&mut tree.driver, tree.start.now).await;
        failure(result.await.unwrap(), "revoked");
    });
}

#[test]
fn reads_exact_binary_names_and_enforces_byte_boundary() {
    run(async {
        let mut tree = Tree::new();
        for path in [".notes", "ignored.bin", "café %2F.txt"] {
            assert_eq!(tree.read(path).await.unwrap(), CONTENT);
        }
        assert_eq!(tree.read(CHAPTER).await.unwrap(), BODY);
        assert_eq!(tree.read("project.json").await.unwrap(), b"{}");
        assert!(tree.read("empty").await.unwrap().is_empty());
        let file = fs::File::create(tree.root.join("empty")).unwrap();
        file.set_len(READ_BYTES as u64).unwrap();
        let bytes = tree.read("empty").await.unwrap();
        assert_eq!(bytes.len(), READ_BYTES);
        assert!(bytes.iter().all(|byte| *byte == 0));
        drop(bytes);
        file.set_len(READ_BYTES as u64 + 1).unwrap();
        failure(tree.read("empty").await, "limit-exceeded");
    });
}

#[test]
fn private_names_are_indistinguishable_from_missing_even_when_in_the_test_table() {
    run(async {
        let mut tree = Tree::new();
        let private = [
            ".git/config",
            "chapters/.GiT/objects/data",
            ".writers-ide-project",
            "writers-ide.writer.lock",
            "chapters/.wide-stage-123",
            ".wide-private/index.sqlite",
            ".wide-private/index.sqlite-wal",
            ".wide-private/index.sqlite-shm",
            ".wide-private/index.sqlite-journal",
        ];
        // Deliberately misconfigure the name table to test the independent exclusion check.
        let project = disk::Project::bind(
            tree.start.opening.as_ref().unwrap(),
            &tree.scratch,
            &private,
            &[],
        )
        .unwrap();
        tree.driver.source = Source::Disk(Arc::new(project));
        for path in private {
            failure(tree.read(path).await, "not-found");
            let target = tree.root.join(path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(&target, b"not public").unwrap();
            failure(tree.read(path).await, "not-found");
        }
        for alias in [
            ".GIT/config",
            ".WRITERS-IDE-PROJECT",
            "chapters/.WIDE-STAGE-123",
            "PROJECT.JSON",
            "cafe\u{301} %2F.txt",
        ] {
            failure(tree.read(alias).await, "not-found");
        }
    });
}

#[test]
fn rejects_nonportable_paths_and_does_not_discover_new_names() {
    run(async {
        let mut tree = Tree::new();
        for path in [
            "",
            ".",
            "..",
            "../outside",
            "chapters/../project.json",
            "./empty",
            "chapters//one.json",
            "/etc/passwd",
            "C:/file",
            "\\\\server\\file",
            "name:stream",
            "a\0b",
            "a\nb",
            "file.",
            "file ",
            "NUL.txt",
            "COM1",
            "empty/",
        ] {
            failure(tree.read(path).await, "invalid-input");
        }
        for path in ["x".repeat(1025), "x/".repeat(16) + "leaf"] {
            failure(tree.read(&path).await, "limit-exceeded");
        }
        fs::write(tree.root.join("new"), CONTENT).unwrap();
        for path in ["new", "missing", "PROJECT.JSON", "cafe\u{301} %2F.txt"] {
            failure(tree.read(path).await, "not-found");
        }
    });
}

#[test]
fn refuses_links_directories_and_fifo_without_a_writer() {
    run(async {
        let mut tree = Tree::new();
        let root = &tree.root;
        symlink("project.json", root.join("internal")).unwrap();
        symlink("../outside", root.join("external")).unwrap();
        symlink("chapters", root.join("linked")).unwrap();
        fs::hard_link(tree.scratch.path().join("outside"), root.join("hard")).unwrap();
        fs::hard_link(root.join(".notes"), root.join("other")).unwrap();
        let status = std::process::Command::new("mkfifo")
            .arg(root.join("fifo"))
            .status()
            .unwrap();
        assert!(status.success());
        for path in [
            "internal",
            "external",
            "linked/one.json",
            "hard",
            ".notes",
            "chapters",
            "fifo",
        ] {
            failure(tree.read(path).await, "unsupported-entry");
        }
        assert_eq!(tree.read(CHAPTER).await.unwrap(), BODY);
    });
}

#[test]
fn unrelated_opening_and_list_only_never_dispatch_a_worker() {
    run(async {
        let mut tree = Tree::new();
        let mut other = Start::new();
        let credential = other.attach();
        confirm(&mut other, &credential);
        let result = tree
            .driver
            .submit(&mut other, &message(&credential, 1), None)
            .await;
        assert!(tree.driver.jobs.is_empty());
        failure(result.await.unwrap(), "permission-denied");
        let mut list = Start::with(&component(&[ProjectFilesList]), Secure);
        let key = list.attach();
        confirm(&mut list, &key);
        let project = disk::Project::bind(
            list.opening.as_ref().unwrap(),
            &tree.scratch,
            &[CHAPTER],
            &["chapters"],
        )
        .unwrap();
        tree.driver.source = Source::Disk(Arc::new(project));
        let raw = message(&key, 1).replace("fixture.bin", CHAPTER);
        let denied = tree.driver.submit(&mut list, &raw, None).await;
        assert!(tree.driver.jobs.is_empty());
        failure(denied.await.unwrap(), "permission-denied");
        let other = Opening::new(PROJECT);
        fs::rename(&tree.root, tree.scratch.path().join("old")).unwrap();
        symlink("old", &tree.root).unwrap();
        assert!(matches!(
            disk::Project::bind(&other, &tree.scratch, &[], &[]),
            Err(Code::UnsupportedEntry)
        ));
    });
}

fn change(root: &Path, kind: &str) {
    let file = root.join(CHAPTER);
    match kind {
        "truncate" => fs::write(file, b"short").unwrap(),
        "grow" => fs::write(file, vec![0; BODY.len() + 1]).unwrap(),
        "edit" => {
            use std::os::unix::fs::FileExt;
            let handle = fs::OpenOptions::new().write(true).open(file).unwrap();
            handle.write_all_at(b"changed", 0).unwrap();
            handle
                .set_modified(std::time::SystemTime::UNIX_EPOCH)
                .unwrap();
        }
        "delete" => fs::remove_file(file).unwrap(),
        "link" => fs::hard_link(file, root.join("alias")).unwrap(),
        "replace" => {
            fs::write(root.join("next"), BODY).unwrap();
            fs::rename(root.join("next"), file).unwrap();
        }
        "parent" | "symlink" => {
            fs::rename(root.join("chapters"), root.join("old")).unwrap();
            if kind == "parent" {
                fs::create_dir(root.join("chapters")).unwrap();
                fs::rename(root.join("old/one.json"), file).unwrap();
            } else {
                symlink("old", root.join("chapters")).unwrap();
            }
        }
        "root" => {
            fs::rename(root, root.with_file_name("old")).unwrap();
            fs::create_dir(root).unwrap();
            fs::rename(
                root.with_file_name("old").join("chapters"),
                root.join("chapters"),
            )
            .unwrap();
        }
        _ => unreachable!(),
    }
}

#[test]
fn rejects_changes_after_the_first_chunk_without_returning_partial_bytes() {
    run(async {
        for kind in [
            "truncate", "grow", "edit", "delete", "link", "replace", "parent", "symlink", "root",
        ] {
            let mut tree = Tree::new();
            let (hold, reached, resume) = pause();
            let result = tree.submit(CHAPTER, Some(hold)).await;
            tree.driver.tick(tree.start.now).await;
            reached.await.unwrap();
            change(&tree.root, kind);
            resume.send(()).unwrap();
            drain(&mut tree.driver, tree.start.now).await;
            failure(result.await.unwrap(), "file-changed");
        }
    });
}

#[test]
fn stops_during_disk_io_hold_their_reservation_until_cleanup() {
    run(async {
        for reason in ["cancelled", "deadline-exceeded", "close", "revoke"] {
            let mut tree = Tree::new();
            let (mut hold, reached, resume) = pause();
            let (observer, observed) = oneshot::channel();
            hold.observed = Some(observer);
            let result = tree.submit(CHAPTER, Some(hold)).await;
            tree.driver.tick(tree.start.now).await;
            reached.await.unwrap();
            let (name, code) = match reason {
                "cancelled" => {
                    let raw = json!({"v":1,"op":"cancel","credential":tree.token,"requestId":"1"});
                    tree.driver
                        .control(&mut tree.start, &raw.to_string())
                        .unwrap();
                    (reason, Code::Cancelled)
                }
                "deadline-exceeded" => {
                    tree.start.now += Duration::from_secs(30);
                    (reason, Code::DeadlineExceeded)
                }
                "close" => {
                    tree.start.opening = None;
                    ("revoked", Code::Revoked)
                }
                _ => {
                    assert_eq!(
                        tree.start.authorization.revalidate(Secure, &[]),
                        Err(Code::PermissionDenied)
                    );
                    ("revoked", Code::Revoked)
                }
            };
            tree.driver.tick(tree.start.now).await;
            failure(result.await.unwrap(), name);
            assert_eq!(tree.driver.jobs.len(), 1);
            if code != Code::Revoked {
                let (other, started, finish) = pause();
                let second = tree.submit(CHAPTER, Some(other)).await;
                tree.driver.tick(tree.start.now).await;
                started.await.unwrap();
                let excess = tree.submit(CHAPTER, None).await;
                failure(excess.await.unwrap(), "limit-exceeded");
                finish.send(()).unwrap();
                resume.send(()).unwrap();
                drain(&mut tree.driver, tree.start.now).await;
                assert_eq!(second.await.unwrap().unwrap(), BODY);
                assert_eq!(tree.read(CHAPTER).await.unwrap(), BODY);
            } else {
                resume.send(()).unwrap();
                drain(&mut tree.driver, tree.start.now).await;
            }
            assert_eq!(observed.await.unwrap(), Err(code));
        }
    });
}
