#!/usr/bin/env python3
"""Create two disposable repositories for the Git inspection trial."""

import argparse
import subprocess
import sys
from pathlib import Path

from git_snapshot import GitTrial, capture
from verify import SAVED_OUTLINE, expected_chapter_five, expected_chapter_six

SAMPLES_FOLDER = "WIDE Git Samples"
CLEAN_SAMPLE = "Clean Sample"
DIFFERENT_SAMPLE = "Different Visible File"
MARKER = ".wide-git-sample"
CHAPTER_FIVE = "chapters/chapter-five.json"


def create_sample(folder, saved, visible_five=None):
    folder.mkdir()
    trial = GitTrial(folder)
    trial.initialize()
    trial.save(saved, None)
    with (trial.git_dir / "writer.lock").open("xb"):
        pass
    # Save seeds the ordinary index from the commit. Change only the working tree.
    if visible_five is not None:
        (folder / CHAPTER_FIVE).write_bytes(visible_five)

    # The marker identifies the sample to the reader but is not authored content.
    info = trial.git_dir / "info"
    info.mkdir(exist_ok=True)
    with (info / "exclude").open("x", encoding="ascii", newline="\n") as stream:
        stream.write(f"/{MARKER}\n")
    with (folder / MARKER).open("xb") as stream:
        stream.write(b"wide-git-inspect-sample-v1\n")


def make_samples(parent):
    root = parent.resolve(strict=True) / SAMPLES_FOLDER
    root.mkdir(mode=0o700)

    five = expected_chapter_five(2)
    six = expected_chapter_six()
    saved = capture(SAVED_OUTLINE, five, six)
    five["content"][0]["content"][0]["text"] = "Unsaved visible heading"
    changed = capture(SAVED_OUTLINE, five, six)

    clean = root / CLEAN_SAMPLE
    different = root / DIFFERENT_SAMPLE
    create_sample(clean, saved)
    create_sample(different, saved, visible_five=changed[CHAPTER_FIVE])
    return clean, different


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--parent", required=True, type=Path, help="existing local directory"
    )
    args = parser.parse_args()
    try:
        samples = make_samples(args.parent)
    except subprocess.CalledProcessError as error:
        detail = error.stderr.decode(errors="replace").strip()
        parser.exit(1, f"Could not create Git samples: {detail or error}\n")
    except (OSError, subprocess.TimeoutExpired, ValueError) as error:
        parser.exit(1, f"Could not create Git samples: {error}\n")

    for sample in samples:
        print(sample)
    return 0


if __name__ == "__main__":
    sys.exit(main())
