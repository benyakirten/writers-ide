"""Disposable Git-backed snapshot comparison. Never open a user's repository."""

import json
import os
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

REF = "refs/heads/main"
FILES = ("chapters/chapter-five.json", "chapters/chapter-six.json", "project.json")


class VisibleFilesDiffer(RuntimeError):
    pass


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
