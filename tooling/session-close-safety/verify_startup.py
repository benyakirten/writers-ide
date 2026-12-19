"""Verify one opt-in Linux startup. The caller provides an isolated desktop and scratch root."""

import argparse
import json
import os
import signal
import subprocess
import sys
import time
from pathlib import Path

import close_x11

NAMESPACE = b"session-startup-verification:"
PREFIX = NAMESPACE + b"v1:"
EXPECTED = (b"native-load-ready", b"matching-ack", b"attached", b"editor-mounted")
RELOAD_EXPECTED = EXPECTED + (
    b"reload-requested",
    b"exact-native-reload-denied",
    b"same-document-and-editor",
)
REVOKED_BINDING_EXPECTED = RELOAD_EXPECTED + (
    b"revoked-attach-refused",
    b"revoked-read-refused",
    b"same-document-and-editor-after-refusals",
)
RELOAD_QUIET_SECONDS = 1
FAILED_STATUS_QUIET_SECONDS = 1
LOG_LIMIT = 1024 * 1024
interrupted = False


def request_stop(_signum, _frame):
    global interrupted
    interrupted = True


def evidence(stderr, *, final=False, expected=EXPECTED):
    lines = stderr.split(b"\n")
    tail = lines.pop()
    if final and tail.startswith(NAMESPACE):
        raise ValueError("unterminated startup evidence")
    records = [line for line in lines if line.startswith(NAMESPACE)]
    if any(not line.startswith(PREFIX) for line in records):
        raise ValueError("unknown startup evidence version")
    stages = tuple(line[len(PREFIX) :] for line in records)
    if stages != expected[: len(stages)]:
        raise ValueError("failed, unknown, duplicated or out-of-order startup evidence")
    return stages


def observe(
    process, logs, outcome, deadline, *, expected=EXPECTED, close_expected=None
):
    close_sent = 0
    close_window = None
    accepted = close_expected == close_x11.ACCEPTED_EXPECTED
    failed_status = close_expected == close_x11.FAILED_STATUS_EXPECTED
    show_failure = close_expected == close_x11.STATUS_SHOW_FAILURE_EXPECTED
    creation_failure = close_expected == close_x11.STATUS_CREATION_FAILURE_EXPECTED
    uncertain_creation = close_expected == close_x11.STATUS_UNCERTAIN_CREATION_EXPECTED
    constructor_error = close_expected == close_x11.STATUS_CONSTRUCTOR_ERROR_EXPECTED
    fallback = show_failure or creation_failure or uncertain_creation or constructor_error
    slow_status = close_expected == close_x11.SLOW_STATUS_EXPECTED
    uncertain_retirement = close_expected == close_x11.STATUS_UNCERTAIN_RETIREMENT_EXPECTED
    native_exit = uncertain_retirement or slow_status or close_expected == close_x11.NATIVE_EXIT_EXPECTED
    status_window = None
    complete_at = None
    while time.monotonic() < deadline:
        if interrupted:
            raise InterruptedError("startup verification interrupted")
        # Keep the leader unreaped so the owned group ID cannot be reused.
        exited = os.waitid(os.P_PID, process.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT)
        for log in logs:
            if log.stat().st_size > LOG_LIMIT:
                raise ValueError("startup log limit exceeded")
        with logs[1].open("rb") as stderr:
            raw = stderr.read(LOG_LIMIT + 1)
        if len(raw) > LOG_LIMIT:
            raise ValueError("startup log limit exceeded")
        stages = evidence(raw, final=exited is not None, expected=expected)
        outcome["observed"] = [stage.decode("ascii") for stage in stages]
        if exited is not None and not native_exit:
            raise ValueError("application exited before external termination")
        complete = stages == expected
        if close_expected is not None:
            close, bounds = close_x11.evidence(
                raw, final=exited is not None, expected=close_expected
            )
            outcome["closeObserved"] = [stage.decode("ascii") for stage in close]
            outcome["vetoToReadMs"] = bounds
            send_close = close_sent == 0 or (close_sent == 1 and len(bounds) == 2)
            if exited is None and complete and send_close:
                if accepted or native_exit or failed_status or fallback:
                    close_window = close_x11.request_close(
                        process.pid, expected_window=close_window
                    )
                else:
                    close_x11.request_close(process.pid)
                close_sent += 1
            if (
                failed_status
                and status_window is None
                and b"status-native-close-hidden" in close
            ):
                raise ValueError("status hid before supervisor Close")
            if (
                (slow_status or failed_status)
                and exited is None
                and complete
                and close_sent == 2
                and status_window is None
                and b"status-presented" in close
            ):
                close_x11.require_hidden(process.pid, close_window)
                outcome["originalX11WindowUnmapped"] = True
                status_window = close_x11.request_close(
                    process.pid, excluded_window=close_window
                )
                outcome["statusX11Window"] = status_window
            if (uncertain_retirement and exited is None and complete and close_sent == 2
                    and b"same-fenced-workspace-visible-with-failure-banner" in close
                    and b"fallback-workspace-rehide-requested" not in close):
                status_window = close_x11.require_status_show_fallback(
                    process.pid, close_window, status_window,
                    status_title=close_x11.STATUS_UNCERTAIN_CREATION_TITLE,
                )
                outcome["originalX11WindowViewable"] = True
                outcome["statusX11Window"] = status_window
                outcome["statusX11WindowUnmapped"] = True
            complete = complete and close_sent == 2 and close == close_expected
            if slow_status or failed_status or uncertain_retirement:
                complete = complete and status_window is not None
        if native_exit:
            if exited is not None:
                require_normal_exit(exited, complete)
                if not group_has_live_members(process.pid):
                    if uncertain_retirement:
                        close_x11.require_destroyed(status_window)
                        outcome["statusX11WindowDestroyed"] = True
                    outcome["groupStopped"] = True
                    return
            time.sleep(0.05)
            continue
        if accepted and complete:
            close_x11.require_hidden(process.pid, close_window)
            outcome["originalX11WindowUnmapped"] = True
        if fallback and complete:
            if constructor_error:
                close_x11.require_status_show_fallback(
                    process.pid, close_window, None, status_unresolved=True
                )
            elif creation_failure:
                close_x11.require_status_show_fallback(
                    process.pid, close_window, None, status_not_created=True
                )
            elif uncertain_creation:
                status_window = close_x11.require_status_show_fallback(
                    process.pid, close_window, status_window,
                    status_title=close_x11.STATUS_UNCERTAIN_CREATION_TITLE,
                )
            else:
                status_window = close_x11.require_status_show_fallback(
                    process.pid, close_window, status_window
                )
            now = time.monotonic()
            if complete_at is None:
                complete_at = now
            elif now >= complete_at + FAILED_STATUS_QUIET_SECONDS:
                outcome["originalX11WindowViewable"] = True
                if constructor_error:
                    outcome["statusRetirementUnresolved"] = True
                elif creation_failure:
                    outcome["statusX11WindowAbsent"] = True
                else:
                    outcome["statusX11Window"] = status_window
                    outcome["statusX11WindowUnmapped"] = True
                outcome["failureObservedWhileAlive"] = True
                return
        elif failed_status and complete:
            close_x11.require_hidden(process.pid, close_window)
            close_x11.require_hidden(process.pid, status_window, role="status")
            now = time.monotonic()
            if complete_at is None:
                complete_at = now
            elif now >= complete_at + FAILED_STATUS_QUIET_SECONDS:
                outcome["statusX11WindowUnmapped"] = True
                outcome["failureObservedWhileAlive"] = True
                return
        elif complete:
            if expected == EXPECTED and close_expected is None:
                return
            now = time.monotonic()
            if complete_at is None:
                complete_at = now
            elif now >= complete_at + RELOAD_QUIET_SECONDS:
                return
        time.sleep(0.05)
    raise TimeoutError("startup evidence deadline expired")


def require_normal_exit(exited, complete):
    if not complete or exited.si_code != os.CLD_EXITED or exited.si_status != 0:
        raise ValueError(
            "expected complete native exit evidence and normal application exit 0"
        )


def group_has_live_members(group):
    for stat in Path("/proc").glob("[0-9]*/stat"):
        try:
            raw = stat.read_bytes()
        except (FileNotFoundError, ProcessLookupError):
            continue
        state, _, pgrp, *_ = raw.rsplit(b")", 1)[1].split()
        if int(pgrp) == group and state not in (b"Z", b"X", b"x"):
            return True
    return False


def terminate(process, outcome):
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except ProcessLookupError:
        return process.wait(timeout=1)
    outcome["sentSigkill"] = True
    deadline = time.monotonic() + 5
    while group_has_live_members(process.pid):
        if time.monotonic() >= deadline:
            raise TimeoutError("live process group members after SIGKILL")
        time.sleep(0.05)
    outcome["groupStopped"] = True
    return process.wait(timeout=1)


def verify(
    binary, scratch, artifacts, outcome, *, expected=EXPECTED, close_expected=None
):
    env = {**os.environ, "WRITERS_IDE_VERIFY_STARTUP": "1"}
    env["WRITERS_IDE_VERIFY_RELOAD_REFUSAL"] = (
        "1" if expected == RELOAD_EXPECTED else "0"
    )
    env["WRITERS_IDE_VERIFY_REVOKED_BINDING"] = (
        "1" if expected == REVOKED_BINDING_EXPECTED else "0"
    )
    close_cancel = close_expected == close_x11.EXPECTED
    discard = close_expected == close_x11.DISCARD_EXPECTED
    accepted = close_expected == close_x11.ACCEPTED_EXPECTED
    failed_status = close_expected == close_x11.FAILED_STATUS_EXPECTED
    show_failure = close_expected == close_x11.STATUS_SHOW_FAILURE_EXPECTED
    creation_failure = close_expected == close_x11.STATUS_CREATION_FAILURE_EXPECTED
    uncertain_creation = close_expected == close_x11.STATUS_UNCERTAIN_CREATION_EXPECTED
    constructor_error = close_expected == close_x11.STATUS_CONSTRUCTOR_ERROR_EXPECTED
    fallback = show_failure or creation_failure or uncertain_creation or constructor_error
    slow_status = close_expected == close_x11.SLOW_STATUS_EXPECTED
    uncertain_retirement = close_expected == close_x11.STATUS_UNCERTAIN_RETIREMENT_EXPECTED
    native_exit = uncertain_retirement or slow_status or close_expected == close_x11.NATIVE_EXIT_EXPECTED
    env["WRITERS_IDE_VERIFY_NATIVE_EXIT"] = (
        "1" if native_exit and not slow_status else "0"
    )
    env["WRITERS_IDE_VERIFY_STATUS_CONSTRUCTOR_ERROR"] = "1" if constructor_error else "0"
    env["WRITERS_IDE_VERIFY_STATUS_CREATION_FAILURE"] = "1" if creation_failure else "0"
    env["WRITERS_IDE_VERIFY_STATUS_UNCERTAIN_RETIREMENT"] = "1" if uncertain_retirement else "0"
    env["WRITERS_IDE_VERIFY_STATUS_UNCERTAIN_CREATION"] = "1" if uncertain_creation else "0"
    env["WRITERS_IDE_VERIFY_STATUS_SHOW_FAILURE"] = "1" if show_failure else "0"
    env["WRITERS_IDE_VERIFY_FAILED_STATUS"] = "1" if failed_status else "0"
    env["WRITERS_IDE_VERIFY_SLOW_STATUS"] = "1" if slow_status else "0"
    env["WRITERS_IDE_VERIFY_ACCEPTED_CLOSE"] = "1" if accepted else "0"
    env["WRITERS_IDE_VERIFY_ACCEPTED_CLOSE_AUTOMATE"] = "1" if accepted else "0"
    env["WRITERS_IDE_VERIFY_DISCARD"] = "1" if discard else "0"
    env["WRITERS_IDE_VERIFY_DISCARD_AUTOMATE"] = "1" if discard else "0"
    env["WRITERS_IDE_VERIFY_CLOSE_CANCEL"] = "1" if close_cancel else "0"
    env["WRITERS_IDE_VERIFY_CLOSE_CANCEL_AUTOMATE"] = "1" if close_cancel else "0"
    logs = (artifacts / "stdout.log", artifacts / "stderr.log")
    with logs[0].open("xb") as stdout, logs[1].open("xb") as stderr:
        process = subprocess.Popen(
            [binary],
            cwd=scratch,
            stdin=subprocess.DEVNULL,
            stdout=stdout,
            stderr=stderr,
            start_new_session=True,
            env=env,
        )
        try:
            observe(
                process,
                logs,
                outcome,
                time.monotonic()
                + (30 if slow_status or failed_status or fallback else 25),
                expected=expected,
                close_expected=close_expected,
            )
        except BaseException:
            outcome["applicationReturnCode"] = terminate(process, outcome)
            raise
        else:
            if native_exit:
                outcome["applicationReturnCode"] = process.wait(timeout=1)
                outcome["termination"] = "normal-native-exit"
            else:
                outcome["applicationReturnCode"] = terminate(process, outcome)
    for log in logs:
        if log.stat().st_size > LOG_LIMIT:
            raise ValueError("startup log limit exceeded")
    final_log = logs[1].read_bytes()
    if evidence(final_log, final=True, expected=expected) != expected:
        raise ValueError("incomplete final startup evidence")
    if (
        close_expected is not None
        and close_x11.evidence(final_log, final=True, expected=close_expected)[0]
        != close_expected
    ):
        raise ValueError("incomplete final Close evidence")
    if interrupted:
        raise InterruptedError("startup verification interrupted")
    if native_exit:
        if (
            not outcome["groupStopped"]
            or outcome["sentSigkill"]
            or outcome["applicationReturnCode"] != 0
        ):
            raise ValueError(
                "expected normal exit and a stopped, unsignaled process group"
            )
    elif failed_status or fallback:
        require_expected_incomplete(
            outcome,
            require_visible_workspace=fallback,
            status_not_created=creation_failure,
            status_unresolved=constructor_error,
        )
        outcome["termination"] = "expected-incomplete-supervisor-sigkill-not-graceful"
    elif (
        not outcome["groupStopped"]
        or outcome["applicationReturnCode"] != -signal.SIGKILL
    ):
        raise ValueError(
            "expected externally terminated application and stopped process group"
        )


def require_expected_incomplete(
    outcome, *, require_visible_workspace=False, status_not_created=False, status_unresolved=False
):
    if status_unresolved:
        status_confirmed = (
            outcome.get("statusRetirementUnresolved") is True
            and not any(key.startswith("statusX11Window") for key in outcome)
        )
    elif status_not_created:
        status_confirmed = (
            outcome.get("statusX11WindowAbsent")
            and "statusX11Window" not in outcome
            and "statusX11WindowUnmapped" not in outcome
        )
    else:
        status_confirmed = outcome.get("statusX11WindowUnmapped")
    if (
        not outcome.get("failureObservedWhileAlive")
        or not status_confirmed
        or (require_visible_workspace and not outcome.get("originalX11WindowViewable"))
        or not outcome["sentSigkill"]
        or not outcome["groupStopped"]
        or outcome["applicationReturnCode"] != -signal.SIGKILL
    ):
        raise ValueError("expected retained failure and verified supervisor SIGKILL")


def main(
    binary,
    scratch,
    artifacts,
    *,
    reload_refusal=False,
    revoked_binding_refusal=False,
    close_cancel=False,
    discard=False,
    accepted_close=False,
    native_exit=False,
    slow_status=False,
    failed_status=False,
    status_show_failure=False,
    status_creation_failure=False,
    status_uncertain_creation=False,
    status_uncertain_retirement=False,
    status_constructor_error=False,
):
    outcome = {
        "passed": False,
        "observed": [],
        "sentSigkill": False,
        "groupStopped": False,
        "applicationReturnCode": None,
        "termination": "external-sigkill-not-graceful",
    }
    expected = EXPECTED
    close_expected = None
    if status_constructor_error:
        outcome["case"] = "injected-status-constructor-error"
        outcome["termination"] = "expected-incomplete-unverified"
        close_expected = close_x11.STATUS_CONSTRUCTOR_ERROR_EXPECTED
    elif status_uncertain_retirement:
        outcome["case"] = "injected-status-uncertain-retirement"
        outcome["termination"] = "native-exit-unverified"
        close_expected = close_x11.STATUS_UNCERTAIN_RETIREMENT_EXPECTED
    elif status_uncertain_creation:
        outcome["case"] = "injected-status-uncertain-creation"
        outcome["termination"] = "expected-incomplete-unverified"
        close_expected = close_x11.STATUS_UNCERTAIN_CREATION_EXPECTED
    elif status_creation_failure:
        outcome["case"] = "injected-status-creation-failure"
        outcome["termination"] = "expected-incomplete-unverified"
        close_expected = close_x11.STATUS_CREATION_FAILURE_EXPECTED
    elif status_show_failure:
        outcome["case"] = "injected-status-show-failure"
        outcome["termination"] = "expected-incomplete-unverified"
        close_expected = close_x11.STATUS_SHOW_FAILURE_EXPECTED
    elif failed_status:
        outcome["case"] = "injected-host-cleanup-failure-status"
        outcome["termination"] = "expected-incomplete-unverified"
        close_expected = close_x11.FAILED_STATUS_EXPECTED
    elif slow_status:
        outcome["case"] = "slow-cleanup-status"
        outcome["termination"] = "native-exit-unverified"
        close_expected = close_x11.SLOW_STATUS_EXPECTED
    elif native_exit:
        outcome["case"] = "native-drain-exit"
        outcome["termination"] = "native-exit-unverified"
        close_expected = close_x11.NATIVE_EXIT_EXPECTED
    elif accepted_close:
        outcome["case"] = "native-accepted-close"
        close_expected = close_x11.ACCEPTED_EXPECTED
    elif discard:
        outcome["case"] = "native-pre-acceptance-discard"
        close_expected = close_x11.DISCARD_EXPECTED
    elif close_cancel:
        close_expected = close_x11.EXPECTED
        outcome["case"] = "native-close-cancel"
    elif revoked_binding_refusal:
        outcome["case"] = "revoked-binding-refusal"
        expected = REVOKED_BINDING_EXPECTED
    elif reload_refusal:
        outcome["case"] = "same-url-reload-refusal"
        expected = RELOAD_EXPECTED
    try:
        if (
            sys.platform != "linux"
            or not os.environ.get("DISPLAY")
            or not os.environ.get("DBUS_SESSION_BUS_ADDRESS")
        ):
            raise ValueError("verification requires Linux, X11 and a session bus")
        verify(
            binary.resolve(strict=True),
            scratch,
            artifacts,
            outcome,
            expected=expected,
            close_expected=close_expected,
        )
        outcome["passed"] = True
    except (OSError, ValueError, ImportError, subprocess.SubprocessError) as error:
        outcome["error"] = str(error)
    report = json.dumps(outcome, indent=2) + "\n"
    (artifacts / "outcome.json").write_text(report, encoding="utf-8")
    print(report, end="")
    return 0 if outcome["passed"] else 1


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, request_stop)
    signal.signal(signal.SIGINT, request_stop)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("scratch", type=Path)
    parser.add_argument("artifacts", type=Path)
    cases = parser.add_mutually_exclusive_group()
    cases.add_argument("--reload-refusal", action="store_true")
    cases.add_argument("--revoked-binding-refusal", action="store_true")
    cases.add_argument("--close-cancel", action="store_true")
    cases.add_argument("--discard", action="store_true")
    cases.add_argument("--accepted-close", action="store_true")
    cases.add_argument("--native-exit", action="store_true")
    cases.add_argument("--slow-status", action="store_true")
    cases.add_argument("--failed-status", action="store_true")
    cases.add_argument("--status-show-failure", action="store_true")
    cases.add_argument("--status-creation-failure", action="store_true")
    cases.add_argument("--status-uncertain-creation", action="store_true")
    cases.add_argument("--status-uncertain-retirement", action="store_true")
    cases.add_argument("--status-constructor-error", action="store_true")
    sys.exit(main(**vars(parser.parse_args())))
