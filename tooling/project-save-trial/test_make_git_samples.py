import json
import os
import subprocess
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from git_snapshot import GitTrial, VisibleDifference
from verify import expected_chapter_five, expected_chapter_six

SCRIPT = Path(__file__).with_name("make_git_samples.py")
CHAPTER_FIVE = "chapters/chapter-five.json"


class MakeGitSamplesTest(unittest.TestCase):
    def setUp(self):
        temporary = self.enterContext(
            TemporaryDirectory(prefix="wide-git-samples-test-")
        )
        self.parent = Path(temporary).resolve()
        self.root = self.parent / "WIDE Git Samples"

    def run_cli(self, parent):
        env = dict(
            os.environ, GIT_DEFAULT_HASH="sha256", GIT_DEFAULT_REF_FORMAT="reftable"
        )
        return subprocess.run(
            [sys.executable, "-B", str(SCRIPT), "--parent", str(parent)],
            env=env,
            capture_output=True,
            text=True,
            timeout=30,
        )

    def test_generates_saved_samples_and_changes_only_the_second_visible_heading(self):
        result = self.run_cli(self.parent)
        self.assertEqual(result.returncode, 0, result.stderr)
        clean = self.root / "Clean Sample"
        different = self.root / "Different Visible File"
        self.assertEqual(result.stdout.splitlines(), [str(clean), str(different)])
        self.assertEqual(set(self.root.iterdir()), {clean, different})

        for folder, differences, status in (
            (clean, (), b""),
            (
                different,
                (VisibleDifference(CHAPTER_FIVE, "changed"),),
                b" M chapters/chapter-five.json\n",
            ),
        ):
            with self.subTest(folder=folder.name):
                marker = folder / ".wide-git-sample"
                self.assertEqual(marker.read_bytes(), b"wide-git-inspect-sample-v1\n")
                trial = GitTrial(folder)
                commit, saved = trial.reopen()
                ref = trial.git_dir / "refs" / "heads" / "main"
                self.assertEqual(ref.read_bytes(), f"{commit}\n".encode("ascii"))
                self.assertRegex(commit, r"^[0-9a-f]{40}$")
                loose_commit = trial.git_dir / "objects" / commit[:2] / commit[2:]
                self.assertTrue(loose_commit.is_file())
                self.assertTrue((trial.git_dir / "index").is_file())
                saved_tree = trial.git("rev-parse", f"{commit}^{{tree}}")
                index_tree = trial.git("write-tree")
                self.assertEqual(index_tree, saved_tree)
                self.assertEqual(
                    trial.git("diff", "--cached", "--name-only", commit, "--"), b""
                )
                self.assertEqual(trial.inspect_saved().differences, differences)
                self.assertEqual(trial.git("status", "--porcelain"), status)

                outline = json.loads(saved["project.json"])["chapters"]
                self.assertEqual(
                    [chapter["id"] for chapter in outline],
                    ["chapter-six", "chapter-five"],
                )
                self.assertEqual(
                    json.loads(saved[CHAPTER_FIVE]), expected_chapter_five(2)
                )
                self.assertEqual(
                    json.loads(saved["chapters/chapter-six.json"]),
                    expected_chapter_six(),
                )
                visible_five = json.loads((folder / CHAPTER_FIVE).read_bytes())
                expected = expected_chapter_five(2)
                if differences:
                    expected["content"][0]["content"][0]["text"] = (
                        "Unsaved visible heading"
                    )
                self.assertEqual(visible_five, expected)

    def test_refuses_existing_destination_without_touching_its_files(self):
        self.root.mkdir()
        marker = self.root / "keep.txt"
        marker.write_bytes(b"user content")
        result = self.run_cli(self.parent)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(str(self.root), result.stderr)
        self.assertEqual(list(self.root.iterdir()), [marker])
        self.assertEqual(marker.read_bytes(), b"user content")

    def test_refuses_missing_parent(self):
        missing = self.parent / "missing"
        result = self.run_cli(missing)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(missing.exists())


if __name__ == "__main__":
    unittest.main()
