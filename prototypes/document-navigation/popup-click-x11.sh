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

query_pointer_target() {
  timeout --kill-after=1s 1s python3 -I - "$1" <<'PY'
from ctypes import CDLL, POINTER, byref, c_char_p, c_int, c_uint, c_ulong, c_void_p
from sys import argv

x11 = CDLL('libX11.so.6')
x11.XOpenDisplay.argtypes = [c_char_p]
x11.XOpenDisplay.restype = c_void_p
x11.XDefaultRootWindow.argtypes = [c_void_p]
x11.XDefaultRootWindow.restype = c_ulong
x11.XQueryPointer.argtypes = [c_void_p, c_ulong, POINTER(c_ulong), POINTER(c_ulong),
                             *([POINTER(c_int)] * 4), POINTER(c_uint)]
x11.XTranslateCoordinates.argtypes = [c_void_p, c_ulong, c_ulong, c_int, c_int,
                                     POINTER(c_int), POINTER(c_int), POINTER(c_ulong)]
x11.XCloseDisplay.argtypes = [c_void_p]

display = x11.XOpenDisplay(None)
if not display:
    raise SystemExit('Cannot open the owned X11 display')
try:
    root = x11.XDefaultRootWindow(display)
    pointer_root, child = c_ulong(), c_ulong()
    root_x, root_y, local_x, local_y = c_int(), c_int(), c_int(), c_int()
    mask = c_uint()
    same_screen = x11.XQueryPointer(display, root, byref(pointer_root), byref(child),
                                   byref(root_x), byref(root_y), byref(local_x), byref(local_y),
                                   byref(mask))
    if not same_screen or pointer_root.value != root:
        raise SystemExit('Pointer is not on the expected X11 screen')
    # Use the raw root child. Unlike xdotool's client lookup, this does not
    # depend on WM_STATE and does not mistake an obscured window for the target.
    unused_child = c_ulong()
    translated = x11.XTranslateCoordinates(display, root, int(argv[1]), root_x.value,
                                            root_y.value, byref(local_x), byref(local_y),
                                            byref(unused_child))
    if not translated:
        raise SystemExit('Cannot translate pointer coordinates to the probe window')
    print(f'ROOT_CHILD={child.value} CLIENT_X={local_x.value} CLIENT_Y={local_y.value}')
finally:
    x11.XCloseDisplay(display)
PY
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
      printf 'Selected probe PID %s, X11 window %s\n' "$probe_pid" "$window" > "$reports/click-target.log"
      # Move relative to the undecorated client area, inside the first button.
      x=24
      y=18
      if ! timeout --kill-after=1s 1s xdotool mousemove --window "$window" "$x" "$y" \
        > /dev/null 2>> "$reports/click-xdotool.stderr.log"; then
        echo 'X11 pointer move failed' >&2
        exit 4
      fi
      pointer_log="$reports/click-pointer.log"
      if ! query_pointer_target "$window" > "$pointer_log" 2>> "$reports/click-pointer.stderr.log" ||
        [[ $(cat "$pointer_log") != "ROOT_CHILD=$window CLIENT_X=$x CLIENT_Y=$y" ]]; then
        echo 'Pointer did not reach the exact probe window and button coordinates' >&2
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
