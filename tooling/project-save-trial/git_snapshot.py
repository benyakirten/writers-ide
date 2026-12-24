"""Disposable Git-backed snapshot comparison. Never open a user's repository."""

import json
import os
import stat
import subprocess
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Literal

REF = "refs/heads/main"
FILES = ("chapters/chapter-five.json", "chapters/chapter-six.json", "project.json")


class VisibleFilesDiffer(RuntimeError):
    pass


@dataclass(frozen=True)
class VisibleDifference:
    path: str
    kind: Literal["changed", "missing", "not-a-file"]


@dataclass(frozen=True)
class ReopenReport:
    commit: str
    differences: tuple[VisibleDifference, ...]


class GitTrial:
    def __init__(self, folder):
        self.folder = Path(folder).resolve()
        self.git_dir = self.folder / ".git"

    def git(self, *args, worktree=None, index=None, initialize=False):
        # Do not inherit repository overrides, templates, aliases or signing settings.
        env = {
            key: value
            for key, value in os.environ.items()
            if not key.startswith("GIT_")
        }
        env.update(
            GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_EDITOR="true"
        )
        if index is not None:
            env["GIT_INDEX_FILE"] = str(index)
        command = ["git", "--no-pager", "-C", str(self.folder)]
        if not initialize:
            command.extend(
                (f"--git-dir={self.git_dir}", f"--work-tree={worktree or self.folder}")
            )
        command.extend(
            (
                "-c",
                "user.name=WIDE Snapshot Trial",
                "-c",
                "user.email=trial@example.invalid",
            )
        )
        return subprocess.run(
            [*command, *args],
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            stdin=subprocess.DEVNULL,
            timeout=10,
            check=True,
        ).stdout

    def initialize(self):
        if any(self.folder.iterdir()):
            raise ValueError("The Git trial needs an empty disposable folder")
        self.git("init", "--template=", "--initial-branch=main", initialize=True)

    def saved_commit(self):
        return self.git("rev-parse", "--verify", REF).decode().strip()

    def read_commit(self, commit):
        return {name: self.git("show", f"{commit}:{name}") for name in FILES}

    def reopen(self):
        commit = self.saved_commit()
        project = self.read_commit(commit)
        return commit, project

    def inspect_saved(self) -> ReopenReport:
        commit, snapshot = self.reopen()
        differences = []
        for name, expected in snapshot.items():
            difference = self.inspect_file(name, expected)
            if difference is not None:
                differences.append(difference)
        return ReopenReport(commit, tuple(differences))

    def inspect_file(self, name, expected):
        target = self.folder / name
        if target.parent.is_symlink():
            return VisibleDifference(name, "not-a-file")
        try:
            metadata = target.lstat()
            if not stat.S_ISREG(metadata.st_mode):
                return VisibleDifference(name, "not-a-file")
            if metadata.st_size != len(expected):
                return VisibleDifference(name, "changed")
            with target.open("rb") as stream:
                visible = stream.read(len(expected) + 1)
        except FileNotFoundError:
            return VisibleDifference(name, "missing")
        except NotADirectoryError:
            return VisibleDifference(name, "not-a-file")
        if visible != expected:
            return VisibleDifference(name, "changed")
        return None

    def export_saved_copy(self, report: ReopenReport, destination) -> None:
        # Export the commit the reader inspected, not a newer branch tip or visible files.
        snapshot = self.read_commit(report.commit)
        requested = Path(destination)
        parent = requested.parent.resolve(strict=True)
        if parent.is_relative_to(self.folder):
            raise ValueError("Choose a destination outside the trial project")
        copy = parent / requested.name
        copy.mkdir()
        # FILES puts the manifest last. An interrupted copy need not be complete.
        (copy / "chapters").mkdir()
        for name, contents in snapshot.items():
            with (copy / name).open("xb") as stream:
                stream.write(contents)

    def visible(self):
        result = {}
        for name in FILES:
            target = self.folder / name
            try:
                result[name] = target.read_bytes()
            except FileNotFoundError:
                continue
        return result

    def build_commit(self, snapshot, base):
        if set(snapshot) != set(FILES):
            raise ValueError(
                "The Git trial expects exactly the manifest and two chapter bodies"
            )
        with TemporaryDirectory(prefix="wide-git-capture-") as temporary:
            root = Path(temporary)
            worktree = root / "capture"
            index = root / "index"
            for name, contents in snapshot.items():
                target = worktree / name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(contents)
            self.git("add", "--", *FILES, worktree=worktree, index=index)
            tree = self.git("write-tree", index=index).decode().strip()
            parent = ("-p", base) if base is not None else ()
            commit = self.git("commit-tree", tree, *parent, "-m", "Save trial snapshot")
        return commit.decode().strip()

    def require_visible(self, expected):
        if self.visible() != expected:
            raise VisibleFilesDiffer(
                "Visible chapter files differ; the trial did not replace them"
            )

    def save(self, snapshot, base, checkpoint=lambda _: None):
        previous = {} if base is None else self.read_commit(base)
        self.require_visible(previous)
        commit = self.build_commit(snapshot, base)
        checkpoint("before-publish")
        self.require_visible(previous)
        # Updating the saved ref is the commit point. Refuse if the base moved.
        self.git("update-ref", REF, commit, base or "")
        checkpoint("after-publish")
        self.require_visible(previous)
        # These visible files are for inspection. They are not a multi-file commit.
        for name in FILES:
            target = self.folder / name
            target.parent.mkdir(parents=True, exist_ok=True)
            temporary = target.with_suffix(".json.tmp")
            with temporary.open("xb") as stream:
                stream.write(snapshot[name])
            os.replace(temporary, target)
            checkpoint(f"visible:{name}")
        self.git("read-tree", commit)
        return commit


def capture(order, chapter_five, chapter_six):
    names = {"chapter-five": "Chapter Five", "chapter-six": "Chapter Six"}
    if len(order) != 2 or set(order) != names.keys():
        raise ValueError("The sample outline must contain both chapter IDs once")
    outline = [
        {"id": chapter, "title": names[chapter], "path": f"chapters/{chapter}.json"}
        for chapter in order
    ]
    documents = dict(zip(FILES, (chapter_five, chapter_six, {"chapters": outline})))
    return {
        name: (json.dumps(contents, ensure_ascii=False, indent=2) + "\n").encode(
            "utf-8"
        )
        for name, contents in documents.items()
    }
