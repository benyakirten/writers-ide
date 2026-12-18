import unittest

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
