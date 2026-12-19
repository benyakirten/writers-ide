#!/usr/bin/env python3
"""Build a working-tree snapshot and run selected close-safety cases over SSH."""

import argparse
import json
import os
import re
import shlex
import subprocess
import sys
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CASES = ("status-creation-failure", "status-show-failure", "status-uncertain-creation", "status-uncertain-retirement", "status-constructor-error")
REMOTE_RUN = r"""
set -euo pipefail
umask 077
cd "$1"
shift

echo 'Checking guest toolchain'
source "$HOME/.nvm/nvm.sh"
nvm use 26
source "$HOME/.cargo/env"
node --version
pnpm --version
cargo --version
uname -m
/usr/bin/python3 -B -c 'import Xlib'
command -v xvfb-run xauth dbus-run-session

# Share downloaded dependencies, but keep build output in the snapshot.
echo 'Installing locked dependencies and building the opt-in executable'
pnpm install --frozen-lockfile
cargo fetch --locked --manifest-path src-tauri/Cargo.toml
CARGO_BUILD_JOBS=2 pnpm tauri build --config src-tauri/tauri.close-safety.conf.json --no-bundle --ci -- --locked
exe=src-tauri/target/release/writers-ide
test -s build-close-safety/index.html
cmp tooling/session-close-safety/startup-bootstrap.html build-close-safety/startup-bootstrap.html
readelf -h "$exe"
/usr/bin/python3 -B -m unittest discover -s tooling/session-close-safety -v
node --test tooling/session-close-safety/*.test.mjs

batch_status=0
for case_name in "$@"; do
    echo "Running $case_name"
    artifacts="$PWD/evidence/$case_name"
    mkdir "$artifacts"
    sha256sum "$exe" > "$artifacts/executable.sha256"
    scratch=$(mktemp -d "$PWD/session-startup.XXXXXXXX")
    mkdir "$scratch"/{home,config,data,cache,state,runtime,tmp}
    status=0
    env -i PATH="$PATH" HOME="$scratch/home" XDG_CONFIG_HOME="$scratch/config" \
        XDG_DATA_HOME="$scratch/data" XDG_CACHE_HOME="$scratch/cache" \
        XDG_STATE_HOME="$scratch/state" XDG_RUNTIME_DIR="$scratch/runtime" \
        TMPDIR="$scratch/tmp" GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1 \
        timeout --kill-after=5s 45s xvfb-run -a -e "$artifacts/xvfb.log" dbus-run-session -- \
        /usr/bin/python3 -B tooling/session-close-safety/verify_startup.py \
        "$exe" "$scratch" "$artifacts" "--$case_name" > "$artifacts/session.log" 2>&1 || status=$?
    if [[ ! -s "$artifacts/outcome.json" ]]; then
        printf '{"passed":false,"sessionExitCode":%d,"error":"No verifier outcome"}\n' \
            "$status" > "$artifacts/outcome.json"
        if [[ "$status" == 0 ]]; then status=1; fi
    fi
    printf '%d\n' "$status" > "$artifacts/session-exit-code.txt"
    cat "$artifacts/outcome.json"
    if [[ "$status" != 0 ]]; then batch_status=1; fi
done
exit "$batch_status"
"""


def snapshot_paths():
    listed = subprocess.check_output(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        cwd=ROOT,
    )
    paths = sorted(set(listed.split(b"\0")) - {b""})
    present = [path for path in paths if os.path.lexists(ROOT / os.fsdecode(path))]
    return b"\0".join(present) + b"\0"


def stream_run(ssh, host, remote_dir, cases, log_path):
    command = shlex.join(
        ["timeout", "--kill-after=15s", "35m", "bash", "-s", "--", remote_dir, *cases]
    )
    with (
        log_path.open("wb") as log,
        subprocess.Popen(
            [*ssh, host, command],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        ) as process,
    ):
        process.stdin.write(REMOTE_RUN.encode())
        process.stdin.close()
        for line in process.stdout:
            log.write(line)
            log.flush()
            sys.stdout.buffer.write(line)
            sys.stdout.buffer.flush()
        return process.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", required=True, help="SSH host alias or user@host")
    parser.add_argument(
        "--identity", required=True, type=Path, help="path to the existing SSH identity"
    )
    parser.add_argument(
        "--case", required=True, action="append", choices=CASES, dest="cases"
    )
    args = parser.parse_args()
    if not re.fullmatch(
        r"(?:[A-Za-z0-9_][A-Za-z0-9_.-]*@)?[A-Za-z0-9][A-Za-z0-9_.-]*", args.host
    ):
        parser.error("--host must be an SSH alias, hostname, or user@hostname")
    identity = args.identity.expanduser().resolve()
    if not identity.is_file():
        parser.error("--identity must point to an existing file")
    if len(set(args.cases)) != len(args.cases):
        parser.error("select each case only once")

    run_id = uuid.uuid4().hex
    remote_dir = f"writers-ide-vm-{run_id}"
    local_dir = ROOT / "test-results" / remote_dir
    local_dir.mkdir(mode=0o700, parents=True)
    print(f"Guest snapshot: ~/{remote_dir}\nLocal evidence: {local_dir}", flush=True)
    ssh = [
        "ssh",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "IdentitiesOnly=yes",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "ServerAliveCountMax=3",
        "-i",
        str(identity),
    ]
    rsync = ["rsync", "--archive", "--timeout=60", "-e", shlex.join(ssh)]
    remote = f"{args.host}:{remote_dir}"
    prepare = f"umask 077; mkdir -- {remote_dir} && mkdir -- {remote_dir}/evidence"
    status = 1
    collected = False
    prepared = False
    try:
        subprocess.run([*ssh, args.host, prepare], check=True, timeout=30)
        prepared = True
        print("Copying tracked and non-ignored untracked files", flush=True)
        subprocess.run(
            [*rsync, "--from0", "--files-from=-", "./", f"{remote}/"],
            input=snapshot_paths(),
            check=True,
            cwd=ROOT,
            timeout=300,
        )
        status = stream_run(
            ssh, args.host, remote_dir, args.cases, local_dir / "run.log"
        )
    except (OSError, subprocess.SubprocessError) as exc:
        print(f"VM run failed: {exc}", file=sys.stderr)
    finally:
        if prepared:
            try:
                subprocess.run(
                    [*rsync, f"{remote}/evidence/", str(local_dir)],
                    check=True,
                    timeout=120,
                )
                collected = True
            except (OSError, subprocess.SubprocessError) as exc:
                print(
                    f"Evidence transfer failed; evidence remains on the guest: {exc}",
                    file=sys.stderr,
                )
        summary = {
            "cases": args.cases,
            "remoteDirectory": remote_dir,
            "remoteExitCode": status,
            "evidenceCollected": collected,
        }
        (local_dir / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
        print(f"Local evidence: {local_dir}", flush=True)
    return 0 if status == 0 and collected else 1


if __name__ == "__main__":
    sys.exit(main())
