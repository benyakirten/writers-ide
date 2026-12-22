"""Compare the three library adapters using disposable repositories."""

import os
import shutil
import subprocess
import tempfile
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from threading import Barrier

BACKENDS = ("git2", "gix", "grit")
MAIN = "refs/heads/main"
MANIFEST = "project.json"
FIVE = "chapters/chapter-five.json"
SIX = "chapters/chapter-six.json"
FILES = (MANIFEST, FIVE, SIX)
BINARY = (
    Path(__file__).resolve().parent
    / "target"
    / "debug"
    / ("git-backend-trial.exe" if os.name == "nt" else "git-backend-trial")
)


def file_bytes(root):
    return {name: (root / name).read_bytes() for name in FILES}


class GitBackendTest(unittest.TestCase):
    def setUp(self):
        parent = tempfile.TemporaryDirectory(prefix="wide-git-backend-")
        self.addCleanup(parent.cleanup)
        self.parent = Path(parent.name)
        empty = self.parent / "empty-path"
        empty.mkdir()
        self.git = shutil.which("git")
        self.worker_env = {"PATH": str(empty), "HOME": str(self.parent)}
        if os.name == "nt":
            self.worker_env["SystemRoot"] = os.environ["SystemRoot"]
        self.oracle_env = {
            **self.worker_env,
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": str(self.parent / "no-git-config"),
        }
        self.assertIsNone(shutil.which("git", path=str(empty)))
        self.assertIsNone(shutil.which("grit", path=str(empty)))
        self.assertTrue(BINARY.is_file(), f"Build the trial first: {BINARY}")

    def call(self, backend, root, *args):
        return subprocess.run(
            [BINARY, backend, root, *args],
            cwd=self.parent,
            env=self.worker_env,
            capture_output=True,
            text=True,
            timeout=15,
        )

    def worker(self, backend, root, *args, expected=0):
        result = self.call(backend, root, *args)
        self.assertEqual(result.returncode, expected, (backend, args, result))
        return result.stdout.strip()

    def oracle(self, root, *args):
        return subprocess.check_output(
            [self.git, "--no-pager", "-C", root, *args],
            env=self.oracle_env,
            stderr=subprocess.PIPE,
            timeout=15,
        )

    def export(self, backend, root, commit, label):
        destination = self.parent / f"{backend}-{label}"
        self.worker(backend, root, "export", commit, destination)
        return file_bytes(destination)

    def test_save_and_reopen_without_git_on_path(self):
        for backend in BACKENDS:
            with self.subTest(backend=backend):
                root = self.parent / backend
                base = self.worker(backend, root, "init")
                original = file_bytes(root)
                self.assertEqual(self.worker(backend, root, "head"), base)
                saved = self.worker(backend, root, "save", base, "edited")
                self.assertNotEqual(saved, base)
                self.assertEqual(self.worker(backend, root, "head"), saved)
                content = self.export(backend, root, saved, "reopened")
                self.assertEqual(content, file_bytes(root))
                self.assertIn(b"Edited heading", content[FIVE])
                self.assertLess(
                    content[MANIFEST].index(b"chapter-six"),
                    content[MANIFEST].index(b"chapter-five"),
                )
                self.assertEqual(content[SIX], original[SIX])
                self.assertEqual(self.export(backend, root, base, "previous"), original)

    def test_failure_before_publish_and_after_commit(self):
        for backend in BACKENDS:
            with self.subTest(backend=backend):
                root = self.parent / backend
                base = self.worker(backend, root, "init")
                original = file_bytes(root)
                self.worker(
                    backend, root, "stop-before-publish", base, "edited", expected=42
                )
                self.assertEqual(self.worker(backend, root, "head"), base)
                self.assertEqual(file_bytes(root), original)
                self.assertEqual(self.export(backend, root, base, "before"), original)

                # The chapter refreshes first. Force the subsequent manifest refresh to fail.
                obstacle = root / "project.json.wide-tmp"
                obstacle.mkdir()
                committed = self.worker(
                    backend, root, "save", base, "edited", expected=43
                )
                self.assertNotEqual(committed, base)
                self.assertEqual(self.worker(backend, root, "head"), committed)
                self.assertTrue(obstacle.is_dir())
                visible = file_bytes(root)
                recovered = self.export(backend, root, committed, "recovered")
                self.assertEqual(visible[MANIFEST], original[MANIFEST])
                self.assertNotEqual(recovered[MANIFEST], visible[MANIFEST])
                self.assertEqual(recovered[FIVE], visible[FIVE])
                self.assertIn(b"Edited heading", recovered[FIVE])
                self.assertEqual(recovered[SIX], original[SIX])

    def test_stale_update_and_competing_publishers(self):
        for backend in BACKENDS:
            with self.subTest(backend=backend):
                root = self.parent / backend
                base = self.worker(backend, root, "init")
                self.worker(backend, root, "publish", "unborn", base, expected=1)
                initial = file_bytes(root)
                edited = self.worker(backend, root, "prepare", base, "edited")
                alternate = self.worker(backend, root, "prepare", base, "alternate")
                self.assertNotEqual(edited, alternate)
                start = Barrier(2, timeout=5)

                def publish(commit):
                    start.wait()
                    return self.call(backend, root, "publish", base, commit)

                with ThreadPoolExecutor(max_workers=2) as pool:
                    candidates = [edited, alternate]
                    results = list(pool.map(publish, candidates))
                codes = [result.returncode for result in results]
                self.assertEqual(sorted(codes), [0, 1], results)
                winner = candidates[codes.index(0)]
                loser = candidates[codes.index(1)]
                self.assertEqual(self.worker(backend, root, "head"), winner)
                self.worker(backend, root, "publish", base, loser, expected=1)
                self.assertEqual(self.worker(backend, root, "head"), winner)
                self.assertEqual(file_bytes(root), initial)

    def test_git_oracle_and_packed_repository(self):
        if not self.git:
            self.skipTest("Git is needed only for the independent oracle")
        for backend in BACKENDS:
            with self.subTest(backend=backend):
                root = self.parent / backend
                base = self.worker(backend, root, "init")
                self.assertEqual(
                    self.oracle(root, "rev-parse", "HEAD").decode().strip(), base
                )
                for name in FILES:
                    self.assertEqual(
                        self.oracle(root, "show", f"{base}:{name}"),
                        (root / name).read_bytes(),
                    )
                # A standard Git index gives a baseline for the status observation.
                self.oracle(root, "reset", "--mixed", "HEAD")
                self.assertEqual(
                    self.oracle(root, "status", "--porcelain", "--untracked-files=no"),
                    b"",
                )
                self.oracle(root, "gc", "--quiet")
                self.oracle(root, "pack-refs", "--all")
                self.assertTrue(
                    list((root / ".git" / "objects" / "pack").glob("*.pack"))
                )
                self.assertFalse(
                    (root / ".git" / "objects" / base[:2] / base[2:]).exists()
                )
                self.assertFalse((root / ".git" / MAIN).exists())
                original = self.export(backend, root, base, "packed")
                self.assertEqual(original, file_bytes(root))

                # Ordinary Git advances the packed branch between Prepare and Publish.
                prepared = self.worker(backend, root, "prepare", base, "edited")
                other = self.worker(backend, root, "prepare", base, "alternate")
                self.oracle(root, "update-ref", MAIN, other, base)
                self.worker(backend, root, "publish", base, prepared, expected=1)
                self.assertEqual(self.worker(backend, root, "head"), other)
                self.assertEqual(file_bytes(root), original)
                self.oracle(root, "update-ref", MAIN, base, other)
                self.oracle(root, "pack-refs", "--all")
                self.assertFalse((root / ".git" / MAIN).exists())

                saved = self.worker(backend, root, "save", base, "edited")
                self.assertEqual(
                    self.oracle(root, "rev-parse", "HEAD^1").decode().strip(), base
                )
                self.assertEqual(
                    self.oracle(root, "rev-parse", "HEAD").decode().strip(), saved
                )
                reopened = self.export(backend, root, saved, "after-pack")
                self.assertEqual(reopened, file_bytes(root))
                for name in FILES:
                    self.assertEqual(
                        self.oracle(root, "show", f"{saved}:{name}"), reopened[name]
                    )
                status = self.oracle(
                    root, "status", "--porcelain", "--untracked-files=no"
                )
                self.assertEqual(
                    status, b"MM chapters/chapter-five.json\nMM project.json\n"
                )
                print(
                    f"{backend}: standard Git reports the two saved paths as MM with an unchanged index"
                )


if __name__ == "__main__":
    unittest.main(verbosity=2)
