"""Native Close evidence and X11 delivery for the isolated desktop verifier."""

import re

PREFIX = b"session-close-verification:v1:"
EXPECTED = (
    b"retained",
    b"read-1-ms",
    b"read-2-ms",
    b"reused",
    b"resume-ready",
    b"same-editor-after-cancel",
)
DISCARD_EXPECTED = EXPECTED[:4] + (b"fenced-awaiting-same-editor",)


def evidence(raw, *, final=False, expected=EXPECTED):
    *lines, tail = raw.split(b"\n")
    if final and tail.startswith(PREFIX):
        raise ValueError("unterminated close evidence")
    stages, bounds = [], []
    for line in lines:
        if not line.startswith(PREFIX):
            continue
        stage, separator, value = line.removeprefix(PREFIX).partition(b":")
        stages.append(stage)
        if stage in (b"read-1-ms", b"read-2-ms"):
            if not re.fullmatch(rb"[0-9]{1,5}", value):
                raise ValueError("invalid close gap observation")
            bounds.append(int(value))
        elif separator:
            raise ValueError("unexpected close evidence value")
    if tuple(stages) != expected[: len(stages)] or bounds != sorted(bounds):
        raise ValueError("invalid close evidence order")
    return tuple(stages), bounds


def request_close(pid):
    # Send the window-manager protocol, not XDestroyWindow or Tauri close().
    from Xlib import X, Xatom, display, error, protocol

    connection = display.Display()
    try:
        pid_atom = connection.intern_atom("_NET_WM_PID")
        protocols = connection.intern_atom("WM_PROTOCOLS")
        delete = connection.intern_atom("WM_DELETE_WINDOW")
        candidates = []
        for window in connection.screen().root.query_tree().children:
            try:
                prop = window.get_full_property(pid_atom, Xatom.CARDINAL)
                if (
                    prop is not None
                    and list(prop.value) == [pid]
                    and window.get_attributes().map_state == X.IsViewable
                    and delete in (window.get_wm_protocols() or [])
                ):
                    candidates.append(window)
            except error.BadWindow:
                continue
        if len(candidates) != 1:
            raise ValueError("expected one mapped app window with WM_DELETE_WINDOW")
        window = candidates[0]
        message = protocol.event.ClientMessage(
            window=window,
            client_type=protocols,
            data=(32, [delete, X.CurrentTime, 0, 0, 0]),
        )
        window.send_event(message, event_mask=0, propagate=False)
        connection.sync()
    except error.XError as exc:
        raise ValueError("X11 close request failed") from exc
    finally:
        connection.close()
