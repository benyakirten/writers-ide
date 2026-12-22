#!/bin/sh
# Verify the macOS app bundle as two clean launches, without a toolchain on PATH.
set -eu

if [ "$#" -ne 1 ]; then
    printf 'Usage: sh verify_package.sh "/path/to/WIDE Git2 Packaging Trial.app"\n' >&2
    exit 2
fi

bundle=$(cd "$1" && pwd -P)
binary="$bundle/Contents/MacOS/writers-ide"
if [ ! -x "$binary" ]; then
    printf 'Missing bundle executable: %s\n' "$binary" >&2
    exit 2
fi

work=$(mktemp -d "${TMPDIR:-/tmp}/wide-git2-package.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir "$work/no-tools" "$work/home"

run_phase() {
    phase=$1
    if ! output=$(/usr/bin/env -i PATH="$work/no-tools" HOME="$work/home" \
        WIDE_GIT2_PACKAGE_TRIAL_PHASE="$phase" WIDE_GIT2_PACKAGE_TRIAL_DIR="$work/sample" \
        "$binary" 2>&1); then
        printf '%s\n' "$output" >&2
        return 1
    fi
    printf '%s\n' "$output"
    case "$output" in
        *"Embedded Git packaging trial: $phase passed."*) ;;
        *) printf 'Missing success receipt for %s.\n' "$phase" >&2; return 1 ;;
    esac
}

run_phase save
run_phase reopen
