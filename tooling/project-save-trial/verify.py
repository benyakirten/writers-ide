#!/usr/bin/env python3
"""Verify the opt-in desktop save, writer ownership, and reopen trial."""

import argparse
import hashlib
import json
import os
import shutil
import sqlite3
import stat
import subprocess
import sys
import time
from contextlib import closing, contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

MARKER_TIMEOUT = 30
POLL_INTERVAL = 0.05
SQLITE_TIMEOUT = 1
STOP_TIMEOUT = 3
LOG_TAIL_BYTES = 32 * 1024
DATABASE = "trial.sqlite3"
WRITER_BUSY = b"project-save-trial:writer-busy"
RESUMED = b"project-save-trial:resumed"
RESUMED_FINISHED = b"project-save-trial:resumed-finished"
REOPENED = b"project-save-trial:reopened"
REOPEN_REFUSED = b"project-save-trial:reopen-refused"
CHECKPOINTS = (WRITER_BUSY, RESUMED, RESUMED_FINISHED, REOPENED, REOPEN_REFUSED)
SAVED_OUTLINE = ["chapter-six", "chapter-five"]
CHAPTER_FIVE_HEADINGS = {2: "A: Harbor approach", 3: "D: A: Harbor approach"}


class TrialError(Exception):
    pass


@contextmanager
def stage(name):
    try:
        yield
    except KeyboardInterrupt as error:
        raise TrialError(f"{name}: interrupted") from error
    except (
        TrialError,
        OSError,
        ValueError,
        sqlite3.Error,
        subprocess.TimeoutExpired,
    ) as error:
        raise TrialError(f"{name}: {error}") from error


def require_running(child):
    status = child.poll()
    if status is not None:
        raise TrialError(f"application exited early (status {status})")


def wait_for_marker(child, directory, name):
    with stage(f"wait for {name}"):
        marker = directory / name
        deadline = time.monotonic() + MARKER_TIMEOUT
        while True:
            require_running(child)
            if marker.is_file():
                require_running(child)
                return
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TrialError(f"marker did not appear within {MARKER_TIMEOUT}s")
            time.sleep(min(POLL_INTERVAL, remaining))


def send_marker(child, directory, name):
    with stage(f"send {name}"):
        require_running(child)
        (directory / name).touch(exist_ok=False)


def wait_for_log_checkpoint(child, log, expected):
    with stage(f"wait for {expected.decode('ascii')}"):
        deadline = time.monotonic() + MARKER_TIMEOUT
        at_line_start = True
        while True:
            require_running(child)
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TrialError(f"checkpoint did not appear within {MARKER_TIMEOUT}s")

            line = log.readline(LOG_TAIL_BYTES)
            if line.endswith(b"\n"):
                checkpoint = line[:-2] if line.endswith(b"\r\n") else line[:-1]
                if at_line_start and checkpoint == expected:
                    require_running(child)
                    return
                if at_line_start and checkpoint in CHECKPOINTS:
                    raise TrialError(
                        f"unexpected checkpoint: {checkpoint.decode('ascii')}"
                    )
                at_line_start = True
            elif len(line) == LOG_TAIL_BYTES:
                at_line_start = False
            else:
                # Retry an incomplete line when more bytes have arrived.
                log.seek(-len(line), os.SEEK_CUR)
                time.sleep(min(POLL_INTERVAL, remaining))


def text_block(kind, text, **fields):
    return {"type": kind, **fields, "content": [{"type": "text", "text": text}]}


def expected_chapter_five(revision):
    # Keep this independent of the writer and in sync with the authored sample.
    return {
        "type": "doc",
        "content": [
            text_block("heading", CHAPTER_FIVE_HEADINGS[revision], attrs={"level": 2}),
            text_block(
                "paragraph", "The harbor lights came into view just before dawn."
            ),
            {"type": "pageEnd"},
            text_block("paragraph", "The next passage starts here."),
        ],
    }


def expected_chapter_six():
    return {
        "type": "doc",
        "content": [
            text_block("heading", "At the quay", attrs={"level": 2}),
            text_block("paragraph", "The crew tied up before breakfast."),
        ],
    }


def check_saved_json(column, saved_json, expected):
    if not isinstance(saved_json, str):
        raise TrialError(f"expected {column} to be SQLite TEXT")
    try:
        actual = json.loads(saved_json)
    except ValueError as error:
        raise TrialError(f"invalid JSON in {column}: {error}") from error
    if actual != expected:
        raise TrialError(f"{column} mismatch: expected {expected!r}, got {actual!r}")


def check_project(child, database, label, revision=None):
    with stage(label):
        require_running(child)
        uri = f"{database.as_uri()}?mode=ro"
        with closing(sqlite3.connect(uri, uri=True, timeout=SQLITE_TIMEOUT)) as reader:
            cursor = reader.execute(
                "SELECT id, revision, outline, chapter_five, chapter_six "
                "FROM project LIMIT 2"
            )
            rows = cursor.fetchall()

        if revision is None:
            if rows:
                raise TrialError(f"expected no committed project, got {rows!r}")
        else:
            if len(rows) != 1 or rows[0][:2] != (1, revision):
                raise TrialError(
                    f"expected only project 1 at revision {revision}, got {rows!r}"
                )
            _, _, outline, chapter_five, chapter_six = rows[0]
            check_saved_json("outline", outline, SAVED_OUTLINE)
            check_saved_json(
                "chapter_five", chapter_five, expected_chapter_five(revision)
            )
            check_saved_json("chapter_six", chapter_six, expected_chapter_six())
        require_running(child)


def exercise_save(child, directory):
    database = directory / DATABASE
    wait_for_marker(child, directory, "paused-2")
    wait_for_marker(child, directory, "edited-while-paused")
    check_project(child, database, "read before revision 2 commits")
    send_marker(child, directory, "release-2")

    wait_for_marker(child, directory, "finished")
    check_project(child, database, "read captured project after later edits", 2)


def exercise_resume(child, directory, log):
    database = directory / DATABASE
    wait_for_log_checkpoint(child, log, RESUMED)
    wait_for_marker(child, directory, "paused-3")
    check_project(child, database, "read revision 2 while revision 3 is staged", 2)
    send_marker(child, directory, "release-3")

    wait_for_log_checkpoint(child, log, RESUMED_FINISHED)
    check_project(child, database, "read committed revision 3 after resume", 3)


def stop_child(child):
    with stage("stop and reap application"):
        if child.poll() is not None:
            return
        child.terminate()
        try:
            child.wait(timeout=STOP_TIMEOUT)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait(timeout=STOP_TIMEOUT)


def stderr_path(log_path):
    return log_path.with_suffix(".stderr.log")


@contextmanager
def application(binary, directory, phase, log_path):
    with stage(f"launch application in {phase} phase"):
        env = os.environ.copy()
        env["WIDE_PROJECT_SAVE_TRIAL_DIR"] = str(directory)
        env["WIDE_PROJECT_SAVE_TRIAL_PHASE"] = phase
        with log_path.open("wb") as stdout, stderr_path(log_path).open("wb") as stderr:
            child = subprocess.Popen(
                [str(binary)],
                env=env,
                stdin=subprocess.DEVNULL,
                stdout=stdout,
                stderr=stderr,
            )
    try:
        yield child
    finally:
        stop_child(child)


def snapshot_directory(directory):
    entries = {}

    def visit(folder):
        for entry in folder.iterdir():
            relative = entry.relative_to(directory)
            metadata = entry.lstat()
            if stat.S_ISDIR(metadata.st_mode):
                entries[relative] = None
                visit(entry)
            elif stat.S_ISREG(metadata.st_mode):
                digest = hashlib.sha256()
                # Do not read a locked empty file. Its size already identifies its bytes.
                if metadata.st_size != 0:
                    with entry.open("rb") as file:
                        for chunk in iter(lambda: file.read(64 * 1024), b""):
                            digest.update(chunk)
                entries[relative] = digest.digest()
            else:
                raise TrialError(f"unexpected non-regular project entry: {relative}")

    visit(directory)
    return entries


def require_unchanged(directory, before, label):
    with stage(label):
        after = snapshot_directory(directory)
        added = sorted(after.keys() - before.keys())
        removed = sorted(before.keys() - after.keys())
        common = before.keys() & after.keys()
        changed = sorted(path for path in common if before[path] != after[path])
        if added or removed or changed:
            raise TrialError(
                f"project changed: added={added}, removed={removed}, changed={changed}"
            )


def exercise_writer_busy(binary, directory, log_path, owner):
    database = directory / DATABASE
    with stage("snapshot project before competing resume"):
        before = snapshot_directory(directory)
        if before.get(Path("writer.lock")) is None:
            raise TrialError("expected a regular writer.lock file")
        require_running(owner)

    with application(binary, directory, "resume", log_path) as contender:
        with log_path.open("rb") as log:
            wait_for_log_checkpoint(contender, log, WRITER_BUSY)
        check_project(
            owner, database, "read committed revision 2 with busy contender", 2
        )
        require_unchanged(directory, before, "check project at writer-busy checkpoint")
        with stage("check contender is still running"):
            require_running(contender)

    check_project(owner, database, "read committed revision 2 after contender stops", 2)
    require_unchanged(directory, before, "check project after busy contender stops")
    with stage("check original owner is still running"):
        require_running(owner)


def exercise_reopen(binary, directory, log_path, expected):
    with stage("snapshot project before read-only launch"):
        before = snapshot_directory(directory)
    with application(binary, directory, "reopen", log_path) as child:
        with log_path.open("rb") as log:
            wait_for_log_checkpoint(child, log, expected)
        require_unchanged(directory, before, "check project at reopen checkpoint")
        if expected == REOPENED:
            database = directory / DATABASE
            check_project(child, database, "read committed revision 3 after reopen", 3)
    require_unchanged(
        directory, before, "check project after read-only application stops"
    )


def prepare_refusal(source, directory, statement, parameters=()):
    with stage("prepare isolated refusal database"):
        directory.mkdir()
        database = directory / DATABASE
        shutil.copyfile(source, database)
        with closing(sqlite3.connect(database, timeout=SQLITE_TIMEOUT)) as connection:
            with connection:
                cursor = connection.execute(statement, parameters)
                if cursor.rowcount != 1:
                    raise TrialError("expected to change exactly one saved row")


def print_log(log_path, stream):
    try:
        with log_path.open("rb") as log:
            size = log.seek(0, os.SEEK_END)
            log.seek(max(0, size - LOG_TAIL_BYTES))
            output = log.read(LOG_TAIL_BYTES).decode("utf-8", errors="replace")
    except OSError as error:
        print(f"Application {stream} unavailable: {error}", file=sys.stderr)
        return
    label = f"Application {stream}"
    if size > LOG_TAIL_BYTES:
        label += " tail"
    print(f"{label}:\n{output.rstrip() or '(empty)'}", file=sys.stderr)


@contextmanager
def scenario(name, log_path, *related_logs):
    print(f"Project save trial: {name}", flush=True)
    try:
        with stage(name):
            yield
    except TrialError as error:
        print(f"Project save trial failed: {error}", file=sys.stderr)
        print_log(log_path, "stdout")
        print_log(stderr_path(log_path), "stderr")
        for related_log in related_logs:
            print_log(related_log, f"stdout ({related_log.name})")
            print_log(stderr_path(related_log), f"stderr ({related_log.name})")
        raise


def run(binary):
    binary = binary.resolve()
    with TemporaryDirectory(prefix="wide-project-save-trial-") as temporary:
        root = Path(temporary).resolve()
        directory = root / "project"
        save_log = root / "save.log"
        busy_log = root / "writer-busy.log"
        resume_log = root / "resume.log"
        reopen_log = root / "reopen.log"
        try:
            with scenario(
                "save revision 2 and refuse a competing writer while idle",
                save_log,
                busy_log,
            ):
                directory.mkdir()
                with application(binary, directory, "save", save_log) as owner:
                    exercise_save(owner, directory)
                    exercise_writer_busy(binary, directory, busy_log, owner)

            with scenario("resume from revision 2 and save revision 3", resume_log):
                with application(binary, directory, "resume", resume_log) as child:
                    with resume_log.open("rb") as log:
                        exercise_resume(child, directory, log)

            with scenario("reopen committed revision 3 read-only", reopen_log):
                exercise_reopen(binary, directory, reopen_log, REOPENED)

            source = directory / DATABASE
            refusals = (
                ("missing-row", "DELETE FROM project WHERE id = 1", ()),
                (
                    "invalid-chapter-five",
                    "UPDATE project SET chapter_five = ? WHERE id = 1",
                    ('{"type":"doc","content":[]}',),
                ),
                (
                    "duplicate-outline-ids",
                    "UPDATE project SET outline = ? WHERE id = 1",
                    ('["chapter-six","chapter-six"]',),
                ),
            )
            for name, statement, parameters in refusals:
                refusal_dir = root / name
                refusal_log = root / f"{name}.log"
                with scenario(f"refuse reopen: {name}", refusal_log):
                    prepare_refusal(source, refusal_dir, statement, parameters)
                    exercise_reopen(binary, refusal_dir, refusal_log, REOPEN_REFUSED)
        except TrialError:
            return 1
    print(
        "Project save trial passed: revision 2, idle writer exclusion, "
        "writer handoff and revision 3, read-only reopen, and all three refusals verified."
    )
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary", required=True, type=Path, help="trial-enabled desktop executable"
    )
    args = parser.parse_args()
    try:
        return run(args.binary)
    except OSError as error:
        print(
            f"Project save trial temporary directory failed: {error}", file=sys.stderr
        )
        return 1


if __name__ == "__main__":
    sys.exit(main())
