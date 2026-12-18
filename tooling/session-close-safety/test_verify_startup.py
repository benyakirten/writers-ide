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
