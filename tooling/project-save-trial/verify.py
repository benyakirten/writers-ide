#!/usr/bin/env python3
"""Verify the opt-in desktop save trial against its committed SQLite state."""

import argparse
import json
import os
import sqlite3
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


def text_block(kind, text, **fields):
    return {"type": kind, **fields, "content": [{"type": "text", "text": text}]}


def expected_document(prefix):
    # Keep this independent of the writer and in sync with the authored sample.
    return {
        "type": "doc",
        "content": [
            text_block("heading", f"{prefix}Harbor approach", attrs={"level": 2}),
            text_block(
                "paragraph", "The harbor lights came into view just before dawn."
            ),
            {"type": "pageEnd"},
            text_block("paragraph", "The next passage starts here."),
        ],
    }


def check_chapter(child, database, label, revision=None, prefix=None):
    with stage(label):
        require_running(child)
        uri = f"{database.as_uri()}?mode=ro"
        with closing(sqlite3.connect(uri, uri=True, timeout=SQLITE_TIMEOUT)) as reader:
            cursor = reader.execute(
                "SELECT id, revision, document FROM chapter LIMIT 2"
            )
            rows = cursor.fetchall()

        if revision is None:
            if rows:
                raise TrialError(f"expected no committed chapter, got {rows!r}")
        else:
            if len(rows) != 1 or rows[0][:2] != (1, revision):
                raise TrialError(
                    f"expected only chapter 1 at revision {revision}, got {rows!r}"
                )
            saved_json = rows[0][2]
            if not isinstance(saved_json, str):
                raise TrialError("expected the stored document to be SQLite TEXT")
            actual = json.loads(saved_json)
            expected = expected_document(prefix)
            if actual != expected:
                raise TrialError(
                    f"authored document mismatch: expected {expected!r}, got {actual!r}"
                )
        require_running(child)


def exercise_trial(child, directory):
    database = directory / "trial.sqlite3"
    wait_for_marker(child, directory, "paused-1")
    wait_for_marker(child, directory, "edited-while-paused")
    check_chapter(child, database, "read before first commit")
    send_marker(child, directory, "release-1")

    wait_for_marker(child, directory, "observed-first-commit")
    check_chapter(child, database, "read after first commit", 1, "A: ")
    send_marker(child, directory, "checked-first")

    wait_for_marker(child, directory, "paused-2")
    check_chapter(child, database, "read before second commit", 1, "A: ")
    send_marker(child, directory, "release-2")

    wait_for_marker(child, directory, "finished")
    check_chapter(child, database, "read after second commit", 2, "B: A: ")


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


def print_log(log_path):
    try:
        with log_path.open("rb") as log:
            size = log.seek(0, os.SEEK_END)
            log.seek(max(0, size - LOG_TAIL_BYTES))
            output = log.read(LOG_TAIL_BYTES).decode("utf-8", errors="replace")
    except OSError as error:
        print(f"Application log unavailable: {error}", file=sys.stderr)
        return
    label = "Application log tail" if size > LOG_TAIL_BYTES else "Application log"
    print(f"{label}:\n{output.rstrip() or '(empty)'}", file=sys.stderr)


def run(binary):
    with TemporaryDirectory(prefix="wide-project-save-trial-") as temporary:
        root = Path(temporary).resolve()
        directory = root / "project"
        log_path = root / "application.log"
        try:
            with stage("launch application"):
                directory.mkdir()
                env = os.environ.copy()
                env["WIDE_PROJECT_SAVE_TRIAL_DIR"] = str(directory)
                with log_path.open("wb") as log:
                    child = subprocess.Popen(
                        [str(binary.resolve())],
                        env=env,
                        stdin=subprocess.DEVNULL,
                        stdout=log,
                        stderr=subprocess.STDOUT,
                    )
            try:
                exercise_trial(child, directory)
            finally:
                stop_child(child)
        except TrialError as error:
            print(f"Project save trial failed: {error}", file=sys.stderr)
            print_log(log_path)
            return 1
    print("Project save trial passed: both commits and both paused states verified.")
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
