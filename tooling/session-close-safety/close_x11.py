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
ACCEPTED_EXPECTED = EXPECTED[:4] + (b"accepted-hidden", b"host-complete-drain-pending")
NATIVE_EXIT_EXPECTED = ACCEPTED_EXPECTED + (
    b"native-drain-dispatched",
    b"native-obligations-settled",
    b"workspace-destroy-requested",
    b"workspace-destroyed",
    b"exit-permit-dispatched",
    b"exit-permit-consumed",
    b"native-event-loop-exit",
)
SLOW_STATUS_EXPECTED = (
    NATIVE_EXIT_EXPECTED[:5]
    + (
        b"status-requested-ms",
        b"status-presented",
        b"status-native-close-hidden",
        b"host-release-authorized",
    )
    + NATIVE_EXIT_EXPECTED[5:-3]
    + (
        b"status-destroy-requested",
        b"status-destroyed",
    )
    + NATIVE_EXIT_EXPECTED[-3:]
)
FAILED_STATUS_EXPECTED = ACCEPTED_EXPECTED[:5] + (
    b"injected-host-cleanup-failed-status-requested",
    b"status-presented",
    b"status-native-close-hidden",
    b"injected-host-cleanup-failure-retained",
)
STATUS_SHOW_FAILURE_EXPECTED = ACCEPTED_EXPECTED[:5] + (
    b"status-requested-ms",
    b"injected-status-show-failed-registered-reads-revoked",
    b"same-fenced-workspace-visible-with-failure-banner",
)
STATUS_CREATION_FAILURE_EXPECTED = STATUS_SHOW_FAILURE_EXPECTED[:6] + (
    b"injected-status-creation-failed-before-registration",
    STATUS_SHOW_FAILURE_EXPECTED[-1],
)
STATUS_UNCERTAIN_CREATION_EXPECTED = STATUS_SHOW_FAILURE_EXPECTED[:6] + (
    b"injected-status-creation-uncertain-before-connect",
    STATUS_SHOW_FAILURE_EXPECTED[-1],
)
STATUS_CONSTRUCTOR_ERROR_EXPECTED = STATUS_SHOW_FAILURE_EXPECTED[:6] + (
    b"injected-status-constructor-error-retirement-unresolved",
    STATUS_SHOW_FAILURE_EXPECTED[-1],
)
STATUS_UNCERTAIN_RETIREMENT_EXPECTED = STATUS_UNCERTAIN_CREATION_EXPECTED + (
    b"fallback-workspace-rehide-requested",
    b"fallback-workspace-rehidden",
    b"host-release-authorized",
) + NATIVE_EXIT_EXPECTED[5:-3] + (
    b"status-destroy-requested",
    b"status-destroyed",
) + NATIVE_EXIT_EXPECTED[-3:]
STATUS_UNCERTAIN_CREATION_TITLE = "Verification: injected uncertain status creation"
STATUS_SHOW_FAILURE_TITLE = "Verification: injected status show failure"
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
        elif stage == b"status-requested-ms":
            if not re.fullmatch(rb"[0-9]{1,5}", value) or int(value) < 5000:
                raise ValueError(
                    "status requested before the five-second acceptance threshold"
                )
        elif separator:
            raise ValueError("unexpected close evidence value")
    if tuple(stages) != expected[: len(stages)] or bounds != sorted(bounds):
        raise ValueError("invalid close evidence order")
    return tuple(stages), bounds


def request_close(pid, *, expected_window=None, excluded_window=None):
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
        if expected_window is not None and window.id != expected_window:
            raise ValueError("X11 workspace changed between Close requests")
        if window.id == excluded_window:
            raise ValueError("status Close would target the original workspace")
        message = protocol.event.ClientMessage(
            window=window,
            client_type=protocols,
            data=(32, [delete, X.CurrentTime, 0, 0, 0]),
        )
        window.send_event(message, event_mask=0, propagate=False)
        connection.sync()
        return window.id
    except error.XError as exc:
        raise ValueError("X11 close request failed") from exc
    finally:
        connection.close()


def require_hidden(pid, window_id, *, role="original workspace"):
    from Xlib import X, Xatom, display, error

    connection = display.Display()
    try:
        window = connection.create_resource_object("window", window_id)
        prop = window.get_full_property(
            connection.intern_atom("_NET_WM_PID"), Xatom.CARDINAL
        )
        if (
            prop is None
            or list(prop.value) != [pid]
            or window.get_attributes().map_state != X.IsUnmapped
        ):
            raise ValueError(
                f"expected {role} X11 window to remain present and unmapped"
            )
    except error.XError as exc:
        raise ValueError(f"{role} X11 window no longer observable") from exc
    finally:
        connection.close()


def require_status_show_fallback(
    pid, workspace_id, status_id, *, status_not_created=False, status_unresolved=False,
    status_title=STATUS_SHOW_FAILURE_TITLE
):
    """Check fallback X11 lifetimes without sending a Close."""
    from Xlib import X, Xatom, display, error

    connection = display.Display()
    try:
        pid_atom = connection.intern_atom("_NET_WM_PID")
        owned = {}
        for window in connection.screen().root.query_tree().children:
            try:
                prop = window.get_full_property(pid_atom, Xatom.CARDINAL)
                if prop is not None and list(prop.value) == [pid]:
                    owned[window.id] = window
            except error.BadWindow:
                continue
        workspace = owned.pop(workspace_id, None)
        if workspace is None or workspace.get_attributes().map_state != X.IsViewable:
            raise ValueError(
                "original X11 workspace missing or not viewable in fallback"
            )
        if status_unresolved:
            return None
        if status_not_created:
            # GTK can give its unmapped X11 client leader the same PID as the workspace.
            leader_atom = connection.intern_atom("WM_CLIENT_LEADER")
            reference = workspace.get_full_property(leader_atom, Xatom.WINDOW)
            if reference is not None and len(reference.value) == 1:
                leader_id = reference.value[0]
                leader = owned.get(leader_id)
                if (
                    leader is not None
                    and leader.get_attributes().map_state == X.IsUnmapped
                ):
                    own_reference = leader.get_full_property(leader_atom, Xatom.WINDOW)
                    if own_reference is not None and list(own_reference.value) == [
                        leader_id
                    ]:
                        owned.pop(leader_id)
            if owned or status_id is not None:
                raise ValueError(
                    "unexpected second X11 window after known status non-creation"
                )
            return None
        candidates = [
            window
            for window in owned.values()
            if window.get_wm_name() == status_title
        ]
        if len(candidates) != 1:
            raise ValueError("exact injected X11 status window not observable")
        status = candidates[0]
        if (
            status_id is not None
            and status.id != status_id
            or status.get_attributes().map_state != X.IsUnmapped
        ):
            raise ValueError("injected X11 status window replaced or mapped")
        return status.id
    except error.XError as exc:
        raise ValueError("fallback X11 window no longer observable") from exc
    finally:
        connection.close()


def require_destroyed(window_id):
    """Require the exact previously observed X11 ID to no longer exist."""
    from Xlib import display, error

    connection = display.Display()
    try:
        window = connection.create_resource_object("window", window_id)
        try:
            window.get_attributes()
        except error.BadWindow:
            return
        raise ValueError("retained status X11 window still exists after normal exit")
    finally:
        connection.close()
