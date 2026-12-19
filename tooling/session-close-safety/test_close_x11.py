import sys
import unittest
from types import SimpleNamespace
from unittest.mock import Mock, patch

import close_x11


class CloseEvidenceTest(unittest.TestCase):
    def test_complete_trace_keeps_both_gap_reads(self):
        records = (
            b"retained",
            b"read-1-ms:42",
            b"read-2-ms:143",
            b"reused",
            b"resume-ready",
            b"same-editor-after-cancel",
        )
        log = b"".join(close_x11.PREFIX + record + b"\n" for record in records)
        self.assertEqual(
            close_x11.evidence(log, final=True), (close_x11.EXPECTED, [42, 143])
        )

    def test_discard_requires_its_own_terminal_marker(self):
        prefix = b"".join(
            close_x11.PREFIX + record + b"\n"
            for record in (b"retained", b"read-1-ms:42", b"read-2-ms:143", b"reused")
        )
        expected = close_x11.DISCARD_EXPECTED
        discard = close_x11.PREFIX + b"fenced-awaiting-same-editor\n"
        cancel = close_x11.PREFIX + b"resume-ready\n"
        self.assertEqual(
            close_x11.evidence(prefix, expected=expected)[0], expected[:-1]
        )
        self.assertEqual(
            close_x11.evidence(prefix + discard, final=True, expected=expected),
            (expected, [42, 143]),
        )
        with self.assertRaises(ValueError):
            close_x11.evidence(prefix + discard, final=True)
        with self.assertRaises(ValueError):
            close_x11.evidence(prefix + cancel, final=True, expected=expected)

    def test_refuses_duplicate_reordered_and_partial_final_records(self):
        for records in (
            (b"retained\n", b"retained\n"),
            (b"retained\n", b"read-1-ms:40\n", b"read-2-ms:39\n"),
            (b"retained",),
        ):
            with self.subTest(records=records), self.assertRaises(ValueError):
                close_x11.evidence(
                    b"".join(close_x11.PREFIX + record for record in records),
                    final=True,
                )

    def test_close_diagnostics_neither_supply_nor_invalidate_pass_evidence(self):
        expected = close_x11.ACCEPTED_EXPECTED
        prefix = (b"retained", b"read-1-ms:37", b"read-2-ms:293", b"reused")
        raw = b"".join(close_x11.PREFIX + record + b"\n" for record in prefix)
        raw += (
            b"session-close-diagnostic:v1:frontend-snapshot:capture-completed\n"
            b"session-close-diagnostic:v1:native:HideConfirmed\n"
        )
        self.assertEqual(
            close_x11.evidence(raw, final=True, expected=expected)[0], expected[:4]
        )
        raw += b"".join(close_x11.PREFIX + record + b"\n" for record in expected[4:])
        self.assertEqual(
            close_x11.evidence(raw, final=True, expected=expected)[0], expected
        )

    def test_accepted_close_checks_hiding_and_pending_drain_in_order(self):
        def trace(records):
            return b"".join(close_x11.PREFIX + record + b"\n" for record in records)

        expected = close_x11.ACCEPTED_EXPECTED
        prefix = (b"retained", b"read-1-ms:42", b"read-2-ms:143", b"reused")
        self.assertEqual(
            close_x11.evidence(
                trace(prefix + expected[4:]), final=True, expected=expected
            )[0],
            expected,
        )
        for tail in (
            expected[4:][::-1],
            (b"host-cleanup-failed",),
            expected[4:] + (b"drain-complete",),
        ):
            with self.subTest(tail=tail), self.assertRaises(ValueError):
                close_x11.evidence(trace(prefix + tail), final=True, expected=expected)

    def test_native_exit_requires_destroyed_before_the_one_shot_permit(self):
        expected = close_x11.NATIVE_EXIT_EXPECTED
        prefix = (b"retained", b"read-1-ms:42", b"read-2-ms:143", b"reused")
        stages = prefix + expected[4:]

        def parse(records):
            log = b"".join(close_x11.PREFIX + record + b"\n" for record in records)
            return close_x11.evidence(log, final=True, expected=expected)[0]

        self.assertEqual(parse(stages), expected)
        self.assertNotEqual(parse(stages[:-1]), expected)
        without_destroyed = tuple(
            record for record in stages if record != b"workspace-destroyed"
        )
        for invalid in (without_destroyed, stages + (b"exit-permit-consumed",)):
            with self.assertRaises(ValueError):
                parse(invalid)

    def test_slow_status_requires_threshold_close_and_both_destructions(self):
        expected = close_x11.SLOW_STATUS_EXPECTED
        values = {
            b"read-1-ms": b":42",
            b"read-2-ms": b":143",
            b"status-requested-ms": b":5000",
        }

        def parse(stages):
            log = b"".join(
                close_x11.PREFIX + stage + values.get(stage, b"") + b"\n"
                for stage in stages
            )
            return close_x11.evidence(log, final=True, expected=expected)[0]

        self.assertEqual(parse(expected), expected)
        for omitted in (
            b"status-presented",
            b"status-native-close-hidden",
            b"workspace-destroyed",
            b"status-destroyed",
        ):
            with self.subTest(omitted=omitted), self.assertRaises(ValueError):
                parse(tuple(stage for stage in expected if stage != omitted))
        values[b"status-requested-ms"] = b":4999"
        with self.assertRaisesRegex(ValueError, "five-second"):
            parse(expected)

    def test_failed_status_requires_injected_failure_and_forbids_cleanup_progress(self):
        expected = close_x11.FAILED_STATUS_EXPECTED
        prefix = (b"retained", b"read-1-ms:42", b"read-2-ms:143", b"reused")
        stages = prefix + expected[4:]

        def parse(trace):
            raw = b"".join(close_x11.PREFIX + stage + b"\n" for stage in trace)
            return close_x11.evidence(raw, final=True, expected=expected)[0]

        self.assertEqual(parse(stages), expected)
        self.assertNotEqual(parse(stages[:-1]), expected)
        for invalid in (
            stages[:5] + (b"status-requested-ms:5000",) + stages[6:],
            stages[:5] + (b"host-cleanup-failed",) + stages[6:],
            stages[:6] + stages[7:],
            stages + (stages[-1],),
            *(
                stages + (stage,)
                for stage in (
                    b"host-release-authorized",
                    b"host-complete-drain-pending",
                    b"native-drain-dispatched",
                    b"workspace-destroyed",
                    b"status-destroyed",
                    b"exit-permit-consumed",
                    b"native-event-loop-exit",
                )
            ),
        ):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                parse(invalid)

    def test_show_failure_requires_banner_and_rejects_cleanup_or_late_failure(self):
        expected = close_x11.STATUS_SHOW_FAILURE_EXPECTED
        stages = (
            b"retained",
            b"read-1-ms:42",
            b"read-2-ms:143",
            b"reused",
            b"accepted-hidden",
            b"status-requested-ms:5000",
        ) + expected[6:]

        def parse(trace):
            raw = b"".join(close_x11.PREFIX + stage + b"\n" for stage in trace)
            return close_x11.evidence(raw, final=True, expected=expected)[0]

        self.assertEqual(parse(stages), expected)
        self.assertNotEqual(parse(stages[:-1]), expected)
        for stage in (
            b"status-presented",
            b"host-release-authorized",
            b"workspace-destroyed",
            b"status-destroyed",
            b"exit-permit-consumed",
            b"status-show-fallback-verification-failed",
        ):
            with self.subTest(stage=stage), self.assertRaises(ValueError):
                parse(stages + (stage,))

    def test_creation_failure_requires_positive_pre_registration_evidence(self):
        expected = close_x11.STATUS_CREATION_FAILURE_EXPECTED
        stages = (
            b"retained",
            b"read-1-ms:42",
            b"read-2-ms:143",
            b"reused",
            b"accepted-hidden",
            b"status-requested-ms:5000",
        ) + expected[6:]

        def parse(trace):
            raw = b"".join(close_x11.PREFIX + stage + b"\n" for stage in trace)
            return close_x11.evidence(raw, final=True, expected=expected)[0]

        self.assertEqual(parse(stages), expected)
        self.assertNotEqual(parse(stages[:-1]), expected)
        for invalid in (
            stages[:6] + stages[7:],
            stages[:6] + close_x11.STATUS_SHOW_FAILURE_EXPECTED[6:],
            stages + (b"status-destroyed",),
            stages + (b"host-release-authorized",),
            stages + (b"exit-permit-consumed",),
            stages + (b"status-creation-fallback-verification-failed",),
        ):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                parse(invalid)

    def test_uncertain_creation_requires_its_own_pre_connect_marker(self):
        expected = close_x11.STATUS_UNCERTAIN_CREATION_EXPECTED
        bounds = {
            b"read-1-ms": b":42",
            b"read-2-ms": b":143",
            b"status-requested-ms": b":5000",
        }

        def parse(stages):
            raw = b"".join(
                close_x11.PREFIX + stage + bounds.get(stage, b"") + b"\n"
                for stage in stages
            )
            return close_x11.evidence(raw, final=True, expected=expected)[0]

        self.assertEqual(parse(expected), expected)
        for other in (
            close_x11.STATUS_CREATION_FAILURE_EXPECTED,
            close_x11.STATUS_SHOW_FAILURE_EXPECTED,
        ):
            with self.subTest(other=other), self.assertRaises(ValueError):
                parse(other)
        self.assertNotEqual(parse(expected[:-1]), expected)

    def test_uncertain_retirement_requires_status_destruction_before_exit_permit(self):
        expected = close_x11.STATUS_UNCERTAIN_RETIREMENT_EXPECTED
        bounds = {
            b"read-1-ms": b":42",
            b"read-2-ms": b":143",
            b"status-requested-ms": b":5000",
        }

        def parse(stages):
            raw = b"".join(
                close_x11.PREFIX + stage + bounds.get(stage, b"") + b"\n"
                for stage in stages
            )
            return close_x11.evidence(raw, final=True, expected=expected)[0]

        self.assertEqual(parse(expected), expected)
        destroyed = expected.index(b"status-destroyed")
        with self.assertRaises(ValueError):
            parse(expected[:destroyed] + expected[destroyed + 1 :])
        with self.assertRaises(ValueError):
            parse(
                expected[:destroyed]
                + expected[destroyed : destroyed + 2][::-1]
                + expected[destroyed + 2 :]
            )


class FallbackInventoryTest(unittest.TestCase):
    def test_known_non_creation_requires_only_the_original_viewable_app_window(self):
        class XError(Exception):
            pass

        def window(window_id, pid, map_state, leader_id=None):
            def get_property(_atom, property_type):
                value = pid if property_type == 1 else leader_id
                return None if value is None else SimpleNamespace(value=[value])

            return SimpleNamespace(
                id=window_id,
                get_full_property=get_property,
                get_attributes=lambda: SimpleNamespace(map_state=map_state),
            )

        connection = Mock()
        root = connection.screen.return_value.root
        xlib = SimpleNamespace(
            X=SimpleNamespace(IsViewable=2, IsUnmapped=0),
            Xatom=SimpleNamespace(CARDINAL=1, WINDOW=2),
            display=SimpleNamespace(Display=lambda: connection),
            error=SimpleNamespace(XError=XError, BadWindow=XError),
        )
        original = window(123, 42, 2, leader_id=345)
        leader = window(345, 42, 0, leader_id=345)
        foreign = window(456, 33, 0)
        with patch.dict(sys.modules, Xlib=xlib):
            root.query_tree.return_value.children = [original, leader, foreign]
            self.assertIsNone(
                close_x11.require_status_show_fallback(
                    42, 123, None, status_not_created=True
                )
            )
            for extra in (window(789, 42, 0), window(789, 42, 2)):
                root.query_tree.return_value.children = [original, leader, extra]
                with self.assertRaisesRegex(ValueError, "unexpected second X11 window"):
                    close_x11.require_status_show_fallback(
                        42, 123, None, status_not_created=True
                    )
            for wrong_leader in (window(345, 42, 2, leader_id=345), window(345, 42, 0)):
                root.query_tree.return_value.children = [original, wrong_leader]
                with self.assertRaisesRegex(ValueError, "unexpected second X11 window"):
                    close_x11.require_status_show_fallback(
                        42, 123, None, status_not_created=True
                    )
            for wrong in (window(789, 42, 2), window(123, 42, 0)):
                root.query_tree.return_value.children = [wrong]
                with self.assertRaisesRegex(
                    ValueError, "original X11 workspace missing or not viewable"
                ):
                    close_x11.require_status_show_fallback(
                        42, 123, None, status_not_created=True
                    )
