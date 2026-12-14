#!/usr/bin/env bash
set -eu

reports=$1
executable=$2
ready='popup-denial-click: ready for X11 click'
title='^Document Navigation Trusted Popup Probe$'

# This driver is only for the fresh Xvfb created by the workflow. Do not
# inherit a host desktop or allow xdotool to target a caller-supplied window.
if [[ ${NAVIGATION_PROBE_OWNED_XVFB:-} != 1 || ! ${DISPLAY:-} =~ ^:[0-9]+$ || ! -s ${XAUTHORITY:-} ]]; then
  echo 'Expected an owned local Xvfb display and its authority file' >&2
  exit 4
fi

: > "$reports/click-native.stdout.log"
GDK_SCALE=1 GDK_DPI_SCALE=1 "$executable" --case=popup-denial-click > "$reports/click-native.stdout.log" &
probe_pid=$!
cleanup() {
  if [[ -n $probe_pid ]]; then
    kill "$probe_pid" 2>/dev/null || true
    wait "$probe_pid" 2>/dev/null || true
  fi
  cat "$reports/click-native.stdout.log"
}
trap cleanup EXIT
trap 'exit 4' HUP INT TERM

find_probe_window() {
  timeout --kill-after=1s 1s xdotool search --onlyvisible --all --pid "$probe_pid" --name "$title"
}

# Wait for the native acknowledgement and then for an exact mapped window.
# Native retains its own ten-second watchdog; the supervisor is bounded too.
deadline=$((SECONDS + 7))
while (( SECONDS < deadline )); do
  if ! kill -0 "$probe_pid" 2>/dev/null; then
    status=0
    wait "$probe_pid" || status=$?
    probe_pid=
    echo 'Probe exited before the click was delivered' >&2
    if (( status == 0 )); then
      exit 4
    fi
    exit "$status"
  fi
  if grep -Fxq "$ready" "$reports/click-native.stdout.log"; then
    if window=$(find_probe_window 2>> "$reports/click-xdotool.stderr.log"); then
      if [[ ! $window =~ ^[1-9][0-9]*$ ]]; then
        echo 'Expected exactly one visible probe window' >&2
        exit 4
      fi
      printf 'Clicking probe PID %s, X11 window %s\n' "$probe_pid" "$window" > "$reports/click-target.log"
      # Move relative to the undecorated client area, inside the first button.
      pointer_log="$reports/click-pointer.log"
      if ! timeout --kill-after=1s 1s xdotool mousemove --window "$window" 24 18 getmouselocation --shell \
        > "$pointer_log" 2>> "$reports/click-xdotool.stderr.log" || ! grep -Fxq "WINDOW=$window" "$pointer_log"; then
        echo 'Pointer did not reach the exact probe window' >&2
        exit 4
      fi
      # Do not pass --window to click: that would use XSendEvent, not XTEST.
      if ! timeout --kill-after=1s 1s xdotool click 1 \
        > "$reports/click-xdotool.stdout.log" 2>> "$reports/click-xdotool.stderr.log"; then
        echo 'X11 click command failed' >&2
        exit 4
      fi
      status=0
      wait "$probe_pid" || status=$?
      probe_pid=
      exit "$status"
    fi
  fi
  sleep 0.05
done

echo 'Timed out waiting for acknowledged click readiness and the exact visible probe window' >&2
exit 4
