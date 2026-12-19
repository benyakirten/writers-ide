import json
import signal
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

import verify_startup as runner


def records(*stages):
    return b"".join(runner.PREFIX + stage + b"\n" for stage in stages)


class EvidenceTests(unittest.TestCase):
    def test_exact_records_ignore_unrelated_logs(self):
        raw = b"webkit diagnostic\n" + records(*runner.EXPECTED)
        self.assertEqual(runner.evidence(raw, final=True), runner.EXPECTED)

    def test_startup_diagnostics_cannot_supply_or_mask_evidence(self):
        diagnostics = (
            b"session-startup-diagnostic:v1:native:EnrollmentAccepted\n"
            b"session-startup-diagnostic:v1:frontend:enroll:returned\n"
            b"session-startup-diagnostic:v1:frontend-snapshot:captured\n"
            b"session-startup-diagnostic:v1:frontend-snapshot:route-mounted\n"
            b"session-startup-diagnostic:v1:frontend-snapshot:workspace-shell-present\n"
        )
        load = records(b"native-load-ready")
        self.assertEqual(
            runner.evidence(load + diagnostics, final=True), runner.EXPECTED[:1]
        )
        self.assertEqual(
            runner.evidence(diagnostics + records(*runner.EXPECTED), final=True),
            runner.EXPECTED,
        )
        with self.assertRaises(ValueError):
            runner.evidence(load + diagnostics + records(b"failed"), final=True)

    def test_missing_stage_is_not_complete(self):
        self.assertNotEqual(
            runner.evidence(records(*runner.EXPECTED[:-1])), runner.EXPECTED
        )

    def test_rejects_bad_records_even_after_success(self):
        for stages in (
            (b"matching-ack",),
            (b"native-load-ready", b"attached"),
            (*runner.EXPECTED, b"editor-mounted"),
            (*runner.EXPECTED, b"failed"),
            (*runner.EXPECTED, b"unknown"),
        ):
            with self.subTest(stages=stages), self.assertRaises(ValueError):
                runner.evidence(records(*stages), final=True)

    def test_rejects_unknown_version_and_incomplete_final_line(self):
        valid = records(*runner.EXPECTED)
        with self.assertRaises(ValueError):
            runner.evidence(valid + runner.NAMESPACE + b"v2:other\n", final=True)
        with self.assertRaises(ValueError):
            runner.evidence(valid + runner.PREFIX + b"failed", final=True)
        self.assertEqual(runner.evidence(valid[:-1]), runner.EXPECTED[:-1])

    def test_reload_refusal_requires_exact_order_and_positive_survival(self):
        expected = runner.RELOAD_EXPECTED
        self.assertEqual(
            runner.evidence(records(*expected), expected=expected), expected
        )
        for count in range(len(runner.EXPECTED), len(expected)):
            self.assertNotEqual(
                runner.evidence(records(*expected[:count]), expected=expected), expected
            )
        for stages in (
            (*runner.EXPECTED, expected[-1]),
            (*expected[:-2], expected[-1], expected[-2]),
            (*expected, b"native-load-ready"),
            (*expected, b"failed"),
            (*expected, expected[-2]),
        ):
            with self.subTest(stages=stages), self.assertRaises(ValueError):
                runner.evidence(records(*stages), expected=expected, final=True)
        with self.assertRaises(ValueError):
            runner.evidence(records(*expected), final=True)

    def test_revoked_binding_requires_both_refusals_and_final_identity(self):
        expected = runner.REVOKED_BINDING_EXPECTED
        self.assertEqual(
            runner.evidence(records(*expected), expected=expected), expected
        )
        for count in range(len(runner.RELOAD_EXPECTED), len(expected)):
            with self.subTest(count=count):
                self.assertEqual(
                    runner.evidence(records(*expected[:count]), expected=expected),
                    expected[:count],
                )
        for stages in (
            (*expected[:-3], expected[-2], expected[-3], expected[-1]),
            (*expected[:-2], expected[-1]),
            (*expected, expected[-2]),
            (*expected, b"failed"),
        ):
            with self.subTest(stages=stages), self.assertRaises(ValueError):
                runner.evidence(records(*stages), expected=expected, final=True)
        with self.assertRaises(ValueError):
            runner.evidence(records(*expected), expected=runner.RELOAD_EXPECTED)


class SupervisorTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.logs = (self.root / "stdout", self.root / "stderr")
        for log in self.logs:
            log.touch()
        self.process = Mock(pid=1234)
        linux_wait_flags = patch.multiple(
            runner.os, create=True, P_PID=1, WEXITED=4, WNOHANG=1, WNOWAIT=0x1000000
        )
        self.addCleanup(linux_wait_flags.stop)
        linux_wait_flags.start()
        sigkill = patch.object(
            runner.signal,
            "SIGKILL",
            getattr(signal, "SIGKILL", 9),
            create=True,
        )
        self.addCleanup(sigkill.stop)
        sigkill.start()

    def test_early_exit_rejected_even_with_complete_evidence(self):
        self.logs[1].write_bytes(records(*runner.EXPECTED))
        with (
            patch.object(runner.os, "waitid", return_value=object(), create=True),
            self.assertRaisesRegex(ValueError, "exited before"),
        ):
            runner.observe(self.process, self.logs, {}, runner.time.monotonic() + 1)

    def test_failed_status_observes_exact_hidden_windows_before_termination(self):
        expected = runner.close_x11.FAILED_STATUS_EXPECTED
        close = (b"retained", b"read-1-ms:42", b"read-2-ms:143", b"reused") + expected[
            4:
        ]

        def write_trace(stages):
            raw = b"".join(runner.close_x11.PREFIX + stage + b"\n" for stage in stages)
            self.logs[1].write_bytes(records(*runner.EXPECTED) + raw)

        def deliver(_pid, *, expected_window=None, excluded_window=None):
            if excluded_window is not None:
                self.assertEqual(excluded_window, 10)
                write_trace(close)
                return 20
            if expected_window is not None:
                self.assertEqual(expected_window, 10)
                write_trace(close[:-2])
            return 10

        write_trace(close[:3])
        outcome = {}
        with (
            patch.object(runner.time, "monotonic", side_effect=[0, 0, 0, 0, 0, 1, 1]),
            patch.object(runner.time, "sleep"),
            patch.object(runner.os, "waitid", return_value=None, create=True),
            patch.object(
                runner.close_x11, "request_close", side_effect=deliver
            ) as request,
            patch.object(runner.close_x11, "require_hidden") as hidden,
        ):
            runner.observe(self.process, self.logs, outcome, 2, close_expected=expected)

        self.assertEqual(request.call_count, 3)
        self.assertEqual(hidden.call_count, 5)
        hidden.assert_called_with(self.process.pid, 20, role="status")
        self.assertTrue(outcome["failureObservedWhileAlive"])
        self.assertTrue(outcome["statusX11WindowUnmapped"])

    def test_failed_status_requires_supervisor_signal_and_stopped_group(self):
        valid = dict(
            failureObservedWhileAlive=True,
            statusX11WindowUnmapped=True,
            sentSigkill=True,
            groupStopped=True,
            applicationReturnCode=-signal.SIGKILL,
        )
        runner.require_expected_incomplete(valid)
        for key in valid:
            invalid = {**valid, key: 0}
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "SIGKILL"):
                runner.require_expected_incomplete(invalid)

    def test_reload_waits_after_survival_and_rejects_late_load(self):
        trace = records(*runner.RELOAD_EXPECTED)
        self.logs[1].write_bytes(trace)

        def late_load(_seconds):
            self.logs[1].write_bytes(trace + records(b"native-load-ready"))

        with (
            patch.object(runner.time, "sleep", side_effect=late_load),
            patch.object(runner.os, "waitid", return_value=None, create=True),
            self.assertRaisesRegex(ValueError, "out-of-order"),
        ):
            runner.observe(
                self.process,
                self.logs,
                {},
                runner.time.monotonic() + 2,
                expected=runner.RELOAD_EXPECTED,
            )

    def test_reload_observes_complete_quiet_window(self):
        self.logs[1].write_bytes(records(*runner.RELOAD_EXPECTED))
        with (
            patch.object(runner.time, "monotonic", side_effect=[0, 0, 1, 1]),
            patch.object(runner.time, "sleep") as sleep,
            patch.object(runner.os, "waitid", return_value=None, create=True),
        ):
            runner.observe(
                self.process, self.logs, {}, 2, expected=runner.RELOAD_EXPECTED
            )
        sleep.assert_called_once()

    def test_revoked_binding_missing_refusal_or_final_identity_times_out(self):
        expected = runner.REVOKED_BINDING_EXPECTED
        for count in range(len(runner.RELOAD_EXPECTED), len(expected)):
            self.logs[1].write_bytes(records(*expected[:count]))
            with (
                self.subTest(count=count),
                patch.object(runner.time, "monotonic", side_effect=[0, 2]),
                patch.object(runner.time, "sleep"),
                patch.object(runner.os, "waitid", return_value=None, create=True),
                self.assertRaises(TimeoutError),
            ):
                runner.observe(self.process, self.logs, {}, 1, expected=expected)

    def test_accepted_close_requires_original_unmapped_window_during_quiet_period(self):
        expected = runner.close_x11.ACCEPTED_EXPECTED
        startup = records(*runner.EXPECTED)
        before = (b"retained", b"read-1-ms:40", b"read-2-ms:142")
        pending = before + expected[3:]
        for remaps in (False, True):
            self.logs[1].write_bytes(startup)
            outcome = {}

            def request(pid, *, expected_window):
                self.assertEqual(pid, 1234)
                stage = before if expected_window is None else pending
                self.assertIn(expected_window, (None, 123))
                trace = b"".join(
                    runner.close_x11.PREFIX + item + b"\n" for item in stage
                )
                self.logs[1].write_bytes(startup + trace)
                return 123

            hidden_checks = [None, ValueError("workspace remapped") if remaps else None]
            with (
                self.subTest(remaps=remaps),
                patch.object(runner.close_x11, "request_close", side_effect=request),
                patch.object(
                    runner.close_x11, "require_hidden", side_effect=hidden_checks
                ) as hidden,
                patch.object(runner.time, "monotonic", side_effect=[0, 0, 0, 0, 1, 1]),
                patch.object(runner.time, "sleep"),
                patch.object(runner.os, "waitid", return_value=None, create=True),
            ):
                if remaps:
                    with self.assertRaisesRegex(ValueError, "remapped"):
                        runner.observe(
                            self.process, self.logs, outcome, 2, close_expected=expected
                        )
                else:
                    runner.observe(
                        self.process, self.logs, outcome, 2, close_expected=expected
                    )
                    self.assertTrue(outcome["originalX11WindowUnmapped"])
                self.assertEqual(hidden.call_count, 2)
                hidden.assert_called_with(1234, 123)

    def test_native_exit_waits_for_normal_leader_and_stopped_group_without_signaling(
        self,
    ):
        expected = runner.close_x11.NATIVE_EXIT_EXPECTED
        self.logs[1].write_bytes(records(*runner.EXPECTED))
        outcome = {}

        def request(pid, *, expected_window):
            self.assertEqual(pid, 1234)
            stages = (b"retained", b"read-1-ms:40", b"read-2-ms:142")
            if expected_window is not None:
                self.assertEqual(expected_window, 123)
                stages += expected[3:]
            trace = b"".join(
                runner.close_x11.PREFIX + stage + b"\n" for stage in stages
            )
            self.logs[1].write_bytes(records(*runner.EXPECTED) + trace)
            return 123

        with (
            patch.object(runner.os, "CLD_EXITED", 1, create=True),
            patch.object(
                runner.os,
                "waitid",
                create=True,
                side_effect=[
                    None,
                    None,
                    None,
                    Mock(si_code=1, si_status=0),
                    Mock(si_code=1, si_status=0),
                ],
            ),
            patch.object(runner.os, "killpg", create=True) as kill,
            patch.object(
                runner.close_x11, "request_close", side_effect=request
            ) as close,
            patch.object(runner.close_x11, "require_hidden") as hidden,
            patch.object(runner, "group_has_live_members", side_effect=[True, False]),
            patch.object(runner.time, "sleep"),
        ):
            runner.observe(
                self.process,
                self.logs,
                outcome,
                runner.time.monotonic() + 1,
                close_expected=expected,
            )
        self.assertTrue(outcome["groupStopped"])
        self.assertEqual(close.call_count, 2)
        hidden.assert_not_called()
        kill.assert_not_called()
        self.process.wait.assert_not_called()

    def test_slow_status_checks_workspace_before_sending_close_to_distinct_window(self):
        expected = runner.close_x11.SLOW_STATUS_EXPECTED
        startup = records(*runner.EXPECTED)
        self.logs[1].write_bytes(startup)
        outcome = {}
        requests = []
        values = {
            b"read-1-ms": b":40",
            b"read-2-ms": b":142",
            b"status-requested-ms": b":5000",
        }

        def request(pid, *, expected_window=None, excluded_window=None):
            self.assertEqual(pid, 1234)
            requests.append((expected_window, excluded_window))
            if excluded_window is not None:
                hidden.assert_called_once_with(1234, 123)
            count = (3, expected.index(b"status-presented") + 1, len(expected))[
                len(requests) - 1
            ]
            trace = b"".join(
                runner.close_x11.PREFIX + stage + values.get(stage, b"") + b"\n"
                for stage in expected[:count]
            )
            self.logs[1].write_bytes(startup + trace)
            return 456 if excluded_window is not None else 123

        with (
            patch.object(runner.os, "CLD_EXITED", 1, create=True),
            patch.object(
                runner.os,
                "waitid",
                create=True,
                side_effect=[None, None, None, Mock(si_code=1, si_status=0)],
            ),
            patch.object(runner.os, "killpg", create=True) as kill,
            patch.object(runner.close_x11, "request_close", side_effect=request),
            patch.object(runner.close_x11, "require_hidden") as hidden,
            patch.object(runner, "group_has_live_members", return_value=False),
            patch.object(runner.time, "sleep"),
        ):
            runner.observe(
                self.process,
                self.logs,
                outcome,
                runner.time.monotonic() + 1,
                close_expected=expected,
            )
        self.assertEqual(requests, [(None, None), (123, None), (None, 123)])
        self.assertEqual(outcome["statusX11Window"], 456)
        self.assertTrue(outcome["groupStopped"])
        kill.assert_not_called()

    def test_show_failure_requires_original_visible_and_same_retained_status(self):
        expected = runner.close_x11.STATUS_SHOW_FAILURE_EXPECTED
        startup = records(*runner.EXPECTED)
        values = {
            b"read-1-ms": b":40",
            b"read-2-ms": b":142",
            b"status-requested-ms": b":5000",
        }

        def trace(count):
            return startup + b"".join(
                runner.close_x11.PREFIX + stage + values.get(stage, b"") + b"\n"
                for stage in expected[:count]
            )

        for failure in (None, "workspace hidden", "status replaced"):
            with self.subTest(failure=failure):
                self.logs[1].write_bytes(startup)
                outcome = {}
                requests = []

                def request(pid, *, expected_window=None):
                    self.assertEqual(pid, 1234)
                    requests.append(expected_window)
                    self.logs[1].write_bytes(
                        trace(3 if len(requests) == 1 else len(expected))
                    )
                    return 123

                with (
                    patch.object(runner.os, "waitid", create=True, return_value=None),
                    patch.object(
                        runner.close_x11, "request_close", side_effect=request
                    ),
                    patch.object(
                        runner.close_x11,
                        "require_status_show_fallback",
                        side_effect=[
                            456,
                            456 if failure is None else ValueError(failure),
                        ],
                    ) as check,
                    patch.object(runner.time, "sleep"),
                    patch.object(
                        runner.time, "monotonic", side_effect=[0, 0, 0, 0, 0, 1]
                    ),
                ):
                    if failure is None:
                        runner.observe(
                            self.process, self.logs, outcome, 2, close_expected=expected
                        )
                        self.assertTrue(outcome["originalX11WindowViewable"])
                        self.assertTrue(outcome["statusX11WindowUnmapped"])
                    else:
                        with self.assertRaisesRegex(ValueError, failure):
                            runner.observe(
                                self.process,
                                self.logs,
                                outcome,
                                2,
                                close_expected=expected,
                            )
                        self.assertNotIn("failureObservedWhileAlive", outcome)
                self.assertEqual(requests, [None, 123])
                self.assertEqual(
                    [call.args for call in check.call_args_list],
                    [(1234, 123, None), (1234, 123, 456)],
                )

    def test_creation_failure_observes_no_second_window_and_sends_no_third_close(self):
        expected = runner.close_x11.STATUS_CREATION_FAILURE_EXPECTED
        startup = records(*runner.EXPECTED)
        values = {
            b"read-1-ms": b":40",
            b"read-2-ms": b":142",
            b"status-requested-ms": b":5000",
        }

        for failure in (None, "unexpected second window", "original workspace missing"):
            with self.subTest(failure=failure):
                self.logs[1].write_bytes(startup)
                requests = []
                outcome = {}

                def request(_pid, *, expected_window):
                    requests.append(expected_window)
                    count = 3 if len(requests) == 1 else len(expected)
                    trace = b"".join(
                        runner.close_x11.PREFIX + stage + values.get(stage, b"") + b"\n"
                        for stage in expected[:count]
                    )
                    self.logs[1].write_bytes(startup + trace)
                    return 123

                with (
                    patch.object(runner.os, "waitid", create=True, return_value=None),
                    patch.object(
                        runner.close_x11, "request_close", side_effect=request
                    ),
                    patch.object(
                        runner.close_x11,
                        "require_status_show_fallback",
                        side_effect=[None, ValueError(failure) if failure else None],
                    ) as check,
                    patch.object(runner.time, "sleep"),
                    patch.object(
                        runner.time, "monotonic", side_effect=[0, 0, 0, 0, 0, 1]
                    ),
                ):
                    if failure:
                        with self.assertRaisesRegex(ValueError, failure):
                            runner.observe(
                                self.process,
                                self.logs,
                                outcome,
                                2,
                                close_expected=expected,
                            )
                        self.assertNotIn("failureObservedWhileAlive", outcome)
                    else:
                        runner.observe(
                            self.process, self.logs, outcome, 2, close_expected=expected
                        )
                        self.assertTrue(outcome["originalX11WindowViewable"])
                        self.assertTrue(outcome["statusX11WindowAbsent"])
                        self.assertTrue(outcome["failureObservedWhileAlive"])
                        self.assertNotIn("statusX11Window", outcome)
                self.assertEqual(requests, [None, 123])
                for call in check.call_args_list:
                    self.assertEqual(call.args, (1234, 123, None))
                    self.assertEqual(call.kwargs, {"status_not_created": True})
                self.assertEqual(check.call_count, 2)

    def test_creation_failure_completion_rejects_retained_window_or_graceful_exit(self):
        valid = dict(
            failureObservedWhileAlive=True,
            originalX11WindowViewable=True,
            statusX11WindowAbsent=True,
            sentSigkill=True,
            groupStopped=True,
            applicationReturnCode=-signal.SIGKILL,
        )

        def check(outcome):
            runner.require_expected_incomplete(
                outcome, require_visible_workspace=True, status_not_created=True
            )

        check(valid)
        for change in ({field: 0} for field in valid):
            with self.subTest(change=change), self.assertRaises(ValueError):
                check({**valid, **change})
        for phantom in (dict(statusX11Window=456), dict(statusX11WindowUnmapped=True)):
            with self.subTest(phantom=phantom), self.assertRaises(ValueError):
                check({**valid, **phantom})

    def test_constructor_error_requires_unresolved_retirement_without_window_claims(
        self,
    ):
        valid = dict(
            failureObservedWhileAlive=True,
            originalX11WindowViewable=True,
            statusRetirementUnresolved=True,
            sentSigkill=True,
            groupStopped=True,
            applicationReturnCode=-signal.SIGKILL,
        )

        def check(outcome):
            runner.require_expected_incomplete(
                outcome, require_visible_workspace=True, status_unresolved=True
            )

        check(valid)
        for field, value in (
            ("statusRetirementUnresolved", False),
            ("originalX11WindowViewable", False),
            ("statusX11WindowAbsent", True),
            ("statusX11WindowDestroyed", True),
            ("applicationReturnCode", 0),
        ):
            with self.subTest(field=field), self.assertRaises(ValueError):
                check({**valid, field: value})

    def test_show_failure_completion_requires_visible_workspace_and_verified_sigkill(
        self,
    ):
        valid = dict(
            failureObservedWhileAlive=True,
            originalX11WindowViewable=True,
            statusX11WindowUnmapped=True,
            sentSigkill=True,
            groupStopped=True,
            applicationReturnCode=-signal.SIGKILL,
        )
        runner.require_expected_incomplete(valid, require_visible_workspace=True)
        for field in valid:
            with self.subTest(field=field), self.assertRaises(ValueError):
                runner.require_expected_incomplete(
                    {**valid, field: 0}, require_visible_workspace=True
                )

    def test_native_exit_rejects_incomplete_evidence_wrong_code_and_signal(self):
        with patch.object(runner.os, "CLD_EXITED", 1, create=True):
            for complete, kind, status in ((False, 1, 0), (True, 1, 2), (True, 2, 9)):
                with (
                    self.subTest(complete=complete, kind=kind),
                    self.assertRaises(ValueError),
                ):
                    runner.require_normal_exit(
                        Mock(si_code=kind, si_status=status), complete
                    )

    def test_native_exit_without_group_settlement_times_out(self):
        expected = runner.close_x11.NATIVE_EXIT_EXPECTED
        self.logs[1].write_bytes(records(*runner.EXPECTED))

        def request(_pid, *, expected_window):
            stages = (b"retained", b"read-1-ms:40", b"read-2-ms:142")
            if expected_window is not None:
                stages += expected[3:]
            trace = b"".join(
                runner.close_x11.PREFIX + stage + b"\n" for stage in stages
            )
            self.logs[1].write_bytes(records(*runner.EXPECTED) + trace)
            return 123

        with (
            patch.object(runner.os, "CLD_EXITED", 1, create=True),
            patch.object(
                runner.os,
                "waitid",
                create=True,
                side_effect=[None, None, Mock(si_code=1, si_status=0)],
            ),
            patch.object(runner.close_x11, "request_close", side_effect=request),
            patch.object(runner, "group_has_live_members", return_value=True),
            patch.object(runner.time, "monotonic", side_effect=[0, 0, 0, 2]),
            patch.object(runner.time, "sleep"),
            self.assertRaises(TimeoutError),
        ):
            runner.observe(self.process, self.logs, {}, 1, close_expected=expected)

    def test_deadline_without_completion(self):
        with (
            patch.object(runner.time, "monotonic", side_effect=[0, 2]),
            patch.object(runner.time, "sleep"),
            patch.object(runner.os, "waitid", return_value=None, create=True),
            self.assertRaises(TimeoutError),
        ):
            runner.observe(self.process, self.logs, {}, 1)

    def test_terminates_owned_group_then_reaps_leader(self):
        outcome = {}
        self.process.wait.return_value = -signal.SIGKILL
        with (
            patch.object(runner.os, "killpg", create=True) as kill,
            patch.object(runner, "group_has_live_members", return_value=False) as live,
        ):
            self.assertEqual(runner.terminate(self.process, outcome), -signal.SIGKILL)
        kill.assert_called_once_with(1234, signal.SIGKILL)
        live.assert_called_once_with(1234)
        self.process.wait.assert_called_once_with(timeout=1)
        self.assertEqual(outcome, {"sentSigkill": True, "groupStopped": True})

    def test_live_group_after_deadline_fails_without_reaping(self):
        with (
            patch.object(runner.os, "killpg", create=True),
            patch.object(runner, "group_has_live_members", return_value=True),
            patch.object(runner.time, "monotonic", side_effect=[0, 6]),
            self.assertRaises(TimeoutError),
        ):
            runner.terminate(self.process, {})
        self.process.wait.assert_not_called()

    def test_preflight_failure_retains_nonpassing_outcome(self):
        with patch.object(runner.sys, "platform", "darwin"), patch("builtins.print"):
            self.assertEqual(runner.main(self.root / "unused", self.root, self.root), 1)
        report = json.loads((self.root / "outcome.json").read_text(encoding="utf-8"))
        self.assertFalse(report["passed"])
        self.assertEqual(report["observed"], [])
        self.assertIsNone(report["applicationReturnCode"])
