import io
import sqlite3
import unittest
from contextlib import closing, contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

import verify

CHAPTER_FIVE = """{"type":"doc","content":[
    {"type":"heading","attrs":{"level":2},"content":[{"type":"text","text":"A: Harbor approach"}]},
    {"type":"paragraph","content":[{"type":"text","text":"The harbor lights came into view just before dawn."}]},
    {"type":"pageEnd"},
    {"type":"paragraph","content":[{"type":"text","text":"The next passage starts here."}]}
]}"""
CHAPTER_SIX = """{"type":"doc","content":[
    {"type":"heading","attrs":{"level":2},"content":[{"type":"text","text":"At the quay"}]},
    {"type":"paragraph","content":[{"type":"text","text":"The crew tied up before breakfast."}]}
]}"""
OUTLINE = '["chapter-six","chapter-five"]'


class VerifyProjectTest(unittest.TestCase):
    def setUp(self):
        temporary = self.enterContext(TemporaryDirectory())
        self.root = Path(temporary).resolve()
        self.directory = self.root / "project"
        self.directory.mkdir()
        self.database = self.directory / "trial.sqlite3"
        self.writer = self.enterContext(closing(sqlite3.connect(self.database)))
        self.writer.execute("""CREATE TABLE project (
            id INTEGER PRIMARY KEY CHECK (id=1), revision INTEGER NOT NULL,
            outline TEXT NOT NULL, chapter_five TEXT NOT NULL, chapter_six TEXT NOT NULL
        )""")
        self.writer.execute(
            "INSERT INTO project VALUES (1, 2, ?, ?, ?)",
            (OUTLINE, CHAPTER_FIVE, CHAPTER_SIX),
        )
        self.child = Mock()
        self.child.poll.return_value = None

    def test_save_and_resume_observe_only_committed_snapshots(self):
        markers = []

        def record_marker(child, directory, name):
            markers.append(name)

        def release(child, directory, name):
            markers.append(name)
            self.writer.commit()

        with patch.object(verify, "wait_for_marker", record_marker):
            with patch.object(verify, "send_marker", release):
                verify.exercise_save(self.child, self.directory)
                self.writer.execute(
                    "UPDATE project SET revision = 3, chapter_five = ? WHERE id = 1",
                    (
                        CHAPTER_FIVE.replace(
                            "A: Harbor approach", "D: A: Harbor approach"
                        ),
                    ),
                )
                log = io.BytesIO(
                    b"project-save-trial:resumed\nproject-save-trial:resumed-finished\n"
                )
                verify.exercise_resume(self.child, self.directory, log)

        self.assertEqual(
            markers,
            [
                "paused-2",
                "edited-while-paused",
                "release-2",
                "finished",
                "paused-3",
                "release-3",
            ],
        )

    @contextmanager
    def busy_contender(self, stdout, *, on_launch=None, on_stop=None):
        self.writer.commit()
        (self.directory / "writer.lock").touch()
        log = self.root / "writer-busy.log"
        contender = Mock()
        contender.poll.return_value = None

        @contextmanager
        def launch(binary, directory, phase, log_path):
            self.assertEqual(directory, self.directory)
            self.assertEqual(phase, "resume")
            self.assertIsNone(self.child.poll())
            log_path.write_bytes(stdout)
            try:
                if on_launch is not None:
                    on_launch()
                yield contender
            finally:
                contender.poll.return_value = -15
                if on_stop is not None:
                    on_stop()

        with patch.object(verify, "application", launch):
            try:
                yield log
            finally:
                self.assertEqual(contender.poll(), -15)

    def test_idle_owner_survives_busy_contender(self):
        with self.busy_contender(b"project-save-trial:writer-busy\r\n") as log:
            verify.exercise_writer_busy(
                self.root / "app", self.directory, log, self.child
            )
        self.assertIsNone(self.child.poll())

    def test_busy_requires_an_exact_checkpoint_and_rejects_successful_resume(self):
        stdout = (
            b"prefix project-save-trial:writer-busy\n"
            b"project-save-trial:writer-busy suffix\n"
            b"project-save-trial:resumed\n"
        )
        with self.busy_contender(stdout) as log:
            with self.assertRaisesRegex(
                verify.TrialError, "unexpected checkpoint.*:resumed"
            ):
                verify.exercise_writer_busy(
                    self.root / "app", self.directory, log, self.child
                )

    def test_busy_rejects_an_entry_present_only_while_contender_is_running(self):
        sidecar = self.directory / "extra-sidecar"
        with self.busy_contender(
            b"project-save-trial:writer-busy\n",
            on_launch=sidecar.touch,
            on_stop=sidecar.unlink,
        ) as log:
            with self.assertRaisesRegex(
                verify.TrialError, "writer-busy checkpoint.*extra-sidecar"
            ):
                verify.exercise_writer_busy(
                    self.root / "app", self.directory, log, self.child
                )
        self.assertFalse(sidecar.exists())

    def test_busy_rejects_changed_bytes_after_contender_stops(self):
        nested = self.directory / "nested"
        nested.mkdir()
        payload = nested / "payload"
        payload.write_bytes(b"original")

        def change_payload():
            payload.write_bytes(b"modified")

        with self.busy_contender(
            b"project-save-trial:writer-busy\n", on_stop=change_payload
        ) as log:
            with self.assertRaisesRegex(
                verify.TrialError, "contender stops.*changed=.*payload"
            ):
                verify.exercise_writer_busy(
                    self.root / "app", self.directory, log, self.child
                )

    def test_busy_rejects_an_owner_that_exits_during_contender_cleanup(self):
        def exit_owner():
            self.child.poll.return_value = 0

        with self.busy_contender(
            b"project-save-trial:writer-busy\n", on_stop=exit_owner
        ) as log:
            with self.assertRaisesRegex(
                verify.TrialError, "contender stops.*exited early"
            ):
                verify.exercise_writer_busy(
                    self.root / "app", self.directory, log, self.child
                )

    def test_rejects_mixed_or_invalid_project_payloads(self):
        self.writer.commit()
        cases = (
            ("outline", '["chapter-five","chapter-six"]', "outline mismatch"),
            ("outline", '["chapter-six","chapter-six"]', "outline mismatch"),
            (
                "chapter_five",
                CHAPTER_FIVE.replace("A: ", "B: A: "),
                "chapter_five mismatch",
            ),
            ("chapter_five", '{"type":"doc","content":[]}', "chapter_five mismatch"),
            (
                "chapter_six",
                CHAPTER_SIX.replace("breakfast", "lunch"),
                "chapter_six mismatch",
            ),
            ("chapter_six", CHAPTER_SIX.encode(), "chapter_six to be SQLite TEXT"),
        )
        for column, invalid, message in cases:
            with self.subTest(column=column, message=message):
                self.writer.execute(f"UPDATE project SET {column} = ?", (invalid,))
                self.writer.commit()
                with self.assertRaisesRegex(verify.TrialError, message):
                    verify.check_project(self.child, self.database, "test snapshot", 2)
                self.writer.execute(
                    "UPDATE project SET outline = ?, chapter_five = ?, chapter_six = ?",
                    (OUTLINE, CHAPTER_FIVE, CHAPTER_SIX),
                )
                self.writer.commit()
