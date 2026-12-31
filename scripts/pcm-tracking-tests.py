"""pruebas unitarias del parser de pcm de seguimiento."""

import struct
import unittest

from pcm_tracking import MAX_BYTES, ErrorCapture, analyze_pcm

PHASES = ((0.0625, 0.125), (0.25, 0.375), (0.5, 0.625))


def pictures(couple: tuple[float, float], quantity: int) -> bytes:
    return struct.pack("<ff", *couple) * quantity


class TestsPcmTracking(unittest.TestCase):
    def test_phase_goal_with_prefix_and_phases_previous(self) -> None:
        data = pictures((0.0, 0.0), 7) + pictures(PHASES[0], 9) + pictures(PHASES[1], 512)
        self.assertEqual(analyze_pcm(data, 2), 512)

    def test_phase_goal_accepts_silence_of_off_to_the_final(self) -> None:
        data = pictures(PHASES[1], 512) + pictures((0.0, 0.0), 12)
        self.assertEqual(analyze_pcm(data, 2, final=True), 512)

    def test_polling_incremental_returns_segment_even_incomplete(self) -> None:
        self.assertEqual(analyze_pcm(pictures(PHASES[1], 300), 2, final=False), 300)

    def test_polling_incremental_no_accepts_suffix_of_silence(self) -> None:
        data = pictures(PHASES[1], 512) + pictures((0.0, 0.0), 1)
        with self.assertRaisesRegex(ErrorCapture, "silencio inesperado"):
            analyze_pcm(data, 2, final=False)

    def test_sink_b_no_accepts_only_pcm_of_to(self) -> None:
        with self.assertRaisesRegex(ErrorCapture, "menos de 512"):
            analyze_pcm(pictures(PHASES[0], 600), 2)

    def test_rejects_values_mixed_nan_and_phase_unknown(self) -> None:
        cases = (
            pictures((0.0625, 0.375), 512),
            struct.pack("<ff", float("nan"), 0.125) * 512,
            pictures((0.75, 0.625), 512),
        )
        for data in cases:
            with self.subTest(data=data[:8]), self.assertRaises(ErrorCapture):
                analyze_pcm(data, 1)

    def test_rejects_phase_subsequent_to_the_goal(self) -> None:
        data = pictures(PHASES[0], 512) + pictures(PHASES[1], 1)
        with self.assertRaisesRegex(ErrorCapture, "fase posterior al objetivo"):
            analyze_pcm(data, 1)

    def test_rejects_phase_previous_after_goal(self) -> None:
        data = pictures(PHASES[1], 512) + pictures(PHASES[0], 1)
        with self.assertRaisesRegex(ErrorCapture, "vuelta a fase anterior"):
            analyze_pcm(data, 2)

    def test_rejects_truncated_and_excess_of_size(self) -> None:
        with self.assertRaisesRegex(ErrorCapture, "desalineada"):
            analyze_pcm(pictures(PHASES[0], 512) + b"x", 1)
        with self.assertRaisesRegex(ErrorCapture, "menos de 512"):
            analyze_pcm(pictures(PHASES[0], 300), 1, final=True)
        with self.assertRaisesRegex(ErrorCapture, "excede 4 mib"):
            analyze_pcm(b"\0" * (MAX_BYTES + 8), 1)

    def test_rejects_segment_goal_interrupted_before_of_512(self) -> None:
        data = pictures(PHASES[1], 300) + pictures(PHASES[2], 1) + pictures(PHASES[1], 300)
        with self.assertRaises(ErrorCapture):
            analyze_pcm(data, 2)


if __name__ == "__main__":
    unittest.main()
