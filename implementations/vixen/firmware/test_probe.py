"""Exercise the emulator timeout policy without a board or SDK."""
import unittest
from unittest.mock import Mock

import probe


class Recovery(unittest.TestCase):
    def test_retry_retains_timeout_and_uses_new_boot(self):
        case = {"id": "sample"}
        before, after, log = Mock(), Mock(), {}
        before.send.side_effect = TimeoutError("UART stalled")
        after.send.return_value = (0, "42", {})
        console, answer = probe.exchange(before, case, lambda: after, log)
        self.assertIs(console, after)
        self.assertEqual(answer, (0, "42", {}))
        self.assertEqual(log, {"sample": "UART stalled"})
        after.send.assert_called_once_with(case)

    def test_no_retry_for_answers_framing_errors_or_repeated_failure(self):
        boot = Mock()
        console = Mock()
        for error in (ValueError("bad frame"), EOFError("closed")):
            console.send.side_effect = error
            with self.assertRaises(type(error)):
                probe.exchange(console, {}, boot, {})
        console.send.side_effect = None
        console.send.return_value = (2, "error", {})
        probe.exchange(console, {}, boot, {})
        boot.assert_not_called()
        console.send.side_effect = TimeoutError("stalled")
        boot.return_value = console
        with self.assertRaises(TimeoutError):
            probe.exchange(console, {"id": "sample"}, boot, {})
        boot.assert_called_once()
