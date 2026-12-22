import io
import sqlite3
import unittest
from contextlib import closing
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
        self.directory = Path(temporary).resolve()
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
