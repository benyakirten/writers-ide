import json
import unittest
from contextlib import contextmanager
from multiprocessing import get_context
from pathlib import Path
from subprocess import CalledProcessError
from tempfile import TemporaryDirectory

from git_snapshot import (
    FILES,
    REF,
    GitTrial,
    VisibleDifference,
    VisibleFilesDiffer,
    capture,
)
from verify import expected_chapter_five, expected_chapter_six

ORIGINAL = ["chapter-five", "chapter-six"]
MOVED = ["chapter-six", "chapter-five"]


def chapter_five(heading):
    chapter = expected_chapter_five(2)
    chapter["content"][0]["content"][0]["text"] = heading
    return chapter


def run_writer(folder, base, snapshot, stop_at, pipe):
    def checkpoint(phase):
        if phase == stop_at:
            pipe.send(phase)
            if pipe.recv() != "continue":
                raise ValueError("Unexpected test instruction")

    with pipe:
        GitTrial(folder).save(snapshot, base, checkpoint)


def folder_contents(folder):
    entries = {}
    for entry in folder.rglob("*"):
        name = entry.relative_to(folder).as_posix()
        if entry.is_symlink():
            entries[name] = ("link", entry.readlink())
        elif entry.is_dir():
            entries[name] = ("directory",)
        else:
            entries[name] = ("file", entry.read_bytes())
    return entries


class GitSnapshotTest(unittest.TestCase):
    def setUp(self):
        directory = self.enterContext(TemporaryDirectory(prefix="wide-git-test-"))
        self.folder = Path(directory)
        self.trial = GitTrial(self.folder)
        self.trial.initialize()
        self.initial = capture(
            ORIGINAL, chapter_five("Harbor approach"), expected_chapter_six()
        )
        self.base = self.trial.save(self.initial, None)
        self.next = capture(
            MOVED, chapter_five("A: Harbor approach"), expected_chapter_six()
        )

    @contextmanager
    def paused_writer(self, snapshot, stop_at):
        context = get_context("spawn")
        parent, child = context.Pipe()
        with parent, child:
            process = context.Process(
                target=run_writer,
                args=(self.folder, self.base, snapshot, stop_at, child),
            )
            process.start()
            child.close()
            try:
                self.assertTrue(parent.poll(15), f"Writer did not reach {stop_at}")
                self.assertEqual(parent.recv(), stop_at)
                yield process, parent
            finally:
                if process.is_alive():
                    process.terminate()
                process.join(5)
                if process.is_alive():
                    process.kill()
                    process.join(5)
                process.close()

    def assert_saved_copy(self, report, expected):
        root = Path(self.enterContext(TemporaryDirectory(prefix="wide-git-copy-")))
        destination = root / "Saved snapshot"
        before = folder_contents(self.folder)
        self.trial.export_saved_copy(report, destination)
        copied = {name: (destination / name).read_bytes() for name in expected}
        self.assertEqual(copied, expected)
        entries = set(folder_contents(destination))
        self.assertEqual(entries, set(expected) | {"chapters"})
        self.assertEqual(folder_contents(self.folder), before)

    def test_captured_text_and_outline_are_visible_without_git(self):
        order = MOVED.copy()
        chapter = chapter_five("A: Harbor approach")
        snapshot = capture(order, chapter, expected_chapter_six())
        with self.paused_writer(snapshot, "before-publish") as (writer, pipe):
            chapter["content"][0]["content"][0]["text"] = "B: Unsaved"
            order.reverse()
            self.assertEqual(self.trial.reopen(), (self.base, self.initial))
            pipe.send("continue")
            writer.join(15)
            self.assertEqual(writer.exitcode, 0)

        commit, saved = self.trial.reopen()
        self.assertEqual(saved, self.next)
        self.assertNotEqual(commit, self.base)
        manifest = json.loads((self.folder / "project.json").read_bytes())
        self.assertEqual(
            [chapter["title"] for chapter in manifest["chapters"]],
            ["Chapter Six", "Chapter Five"],
        )
        five = manifest["chapters"][1]
        contents = json.loads((self.folder / five["path"]).read_bytes())
        self.assertEqual(contents, chapter_five("A: Harbor approach"))
        self.assertEqual(self.trial.visible(), self.next)
        self.assertEqual(
            set(path.name for path in (self.folder / "chapters").iterdir()),
            {"chapter-five.json", "chapter-six.json"},
        )
        self.assertEqual(self.trial.git("status", "--porcelain"), b"")
        self.assertEqual(self.trial.inspect_saved().differences, ())
        self.assertEqual(self.trial.read_commit(self.base), self.initial)
        sixth_path = FILES[1]
        self.assertEqual(
            self.trial.git("rev-parse", f"{self.base}:{sixth_path}"),
            self.trial.git("rev-parse", f"{commit}:{sixth_path}"),
        )

    def test_stop_before_ref_update_reopens_previous_commit(self):
        with self.paused_writer(self.next, "before-publish"):
            self.assertEqual(self.trial.reopen(), (self.base, self.initial))
        reader = GitTrial(self.folder)
        self.assertEqual(reader.reopen(), (self.base, self.initial))
        report = reader.inspect_saved()
        self.assertEqual(report.commit, self.base)
        self.assertEqual(report.differences, ())
        self.assert_saved_copy(report, self.initial)
        self.assertEqual(self.trial.visible(), self.initial)

    def test_stop_after_ref_update_reopens_commit_despite_stale_files(self):
        with self.paused_writer(self.next, "after-publish"):
            self.assertEqual(self.trial.visible(), self.initial)
        reader = GitTrial(self.folder)
        commit, reopened = reader.reopen()
        self.assertNotEqual(commit, self.base)
        self.assertEqual(reopened, self.next)
        report = reader.inspect_saved()
        self.assertEqual(report.commit, commit)
        self.assertEqual(
            report.differences,
            (
                VisibleDifference(FILES[0], "changed"),
                VisibleDifference("project.json", "changed"),
            ),
        )
        self.assert_saved_copy(report, self.next)
        self.assertEqual(self.trial.visible(), self.initial)
        with self.assertRaises(VisibleFilesDiffer):
            self.trial.save(self.next, commit)
        self.assertEqual(self.trial.saved_commit(), commit)

    def test_stop_during_worktree_update_reopens_without_mixing_files(self):
        with self.paused_writer(self.next, f"visible:{FILES[0]}"):
            pass
        visible = self.trial.visible()
        self.assertEqual(visible[FILES[0]], self.next[FILES[0]])
        self.assertEqual(visible["project.json"], self.initial["project.json"])
        reader = GitTrial(self.folder)
        commit, reopened = reader.reopen()
        self.assertEqual(reopened, self.next)
        report = reader.inspect_saved()
        self.assertEqual(report.commit, commit)
        self.assertEqual(
            report.differences, (VisibleDifference("project.json", "changed"),)
        )
        self.assert_saved_copy(report, self.next)
        self.assertEqual(self.trial.visible(), visible)

    def test_ref_change_rejects_stale_save(self):
        alternate = capture(
            ORIGINAL, chapter_five("Alternate save"), expected_chapter_six()
        )
        other = self.trial.build_commit(alternate, self.base)

        def publish_other(phase):
            if phase == "before-publish":
                self.trial.git("update-ref", REF, other, self.base)

        with self.assertRaises(CalledProcessError):
            self.trial.save(self.next, self.base, publish_other)
        self.assertEqual(self.trial.reopen(), (other, alternate))
        self.assertEqual(self.trial.visible(), self.initial)

    def test_save_refuses_a_visible_file_change_without_overwriting_it(self):
        changed_file = self.folder / FILES[0]
        changed_file.write_bytes(b"outside the trial\n")
        (self.folder / FILES[1]).unlink()
        report = self.trial.inspect_saved()
        self.assertEqual(report.commit, self.base)
        self.assertEqual(
            report.differences,
            (
                VisibleDifference(FILES[0], "changed"),
                VisibleDifference(FILES[1], "missing"),
            ),
        )
        self.assert_saved_copy(report, self.initial)
        with self.assertRaises(VisibleFilesDiffer):
            self.trial.save(self.next, self.base)
        self.assertEqual(changed_file.read_bytes(), b"outside the trial\n")
        self.assertEqual(self.trial.reopen(), (self.base, self.initial))

    def test_copy_uses_the_inspected_commit_after_a_new_save(self):
        report = self.trial.inspect_saved()
        advanced = self.trial.save(self.next, self.base)
        self.assertNotEqual(report.commit, advanced)
        self.assert_saved_copy(report, self.initial)
        self.assertEqual(self.trial.reopen(), (advanced, self.next))

    def test_copy_refuses_existing_destination_and_source_subfolder(self):
        root = Path(self.enterContext(TemporaryDirectory(prefix="wide-git-copy-")))
        existing = root / "Existing folder"
        existing.mkdir()
        before = folder_contents(self.folder)
        report = self.trial.inspect_saved()
        with self.assertRaises(FileExistsError):
            self.trial.export_saved_copy(report, existing)
        existing_file = root / "Existing file"
        existing_file.write_bytes(b"keep this file")
        with self.assertRaises(FileExistsError):
            self.trial.export_saved_copy(report, existing_file)
        with self.assertRaises(ValueError):
            self.trial.export_saved_copy(report, self.folder / "chapters" / "Recovery")
        self.assertEqual(list(existing.iterdir()), [])
        self.assertEqual(existing_file.read_bytes(), b"keep this file")
        self.assertEqual(folder_contents(self.folder), before)

    def test_report_distinguishes_non_file_from_missing(self):
        destination = self.folder / FILES[0]
        destination.unlink()
        destination.mkdir()
        report = self.trial.inspect_saved()
        self.assertEqual(
            report.differences, (VisibleDifference(FILES[0], "not-a-file"),)
        )
        self.assert_saved_copy(report, self.initial)


if __name__ == "__main__":
    unittest.main()
