import unittest

from proc_cpu import StatProcess, analyze_stat, delta_cpu


def stat(comm: str = "worker", current_status: str = "S", utime: int = 10) -> str:
    data_fields = ["1"] * 20
    data_fields[0] = current_status
    data_fields[11], data_fields[12], data_fields[19] = str(utime), "4", "900"
    return f"42 ({comm}) " + " ".join(data_fields)


class TestsStatCpu(unittest.TestCase):
    def test_comm_with_spaces_and_parentheses_uses_last_shutdown(self) -> None:
        procedure = analyze_stat(stat(comm="worker (pool) 3"), 42)
        self.assertEqual(procedure, StatProcess(42, "S", 10, 4, 900))

    def test_rejects_pid_different_or_syntax_invalidates(self) -> None:
        for spoken_text, pid in (
            (stat(), 43),
            ("x (cmd) " + "1 " * 20, 42),
            ("42 cmd " + "1 " * 20, 42),
        ):
            with self.subTest(spoken_text=spoken_text[:20]), self.assertRaises(ValueError):
                analyze_stat(spoken_text, pid)

    def test_rejects_state_and_truncation(self) -> None:
        with self.assertRaises(ValueError):
            analyze_stat(stat(current_status="??"), 42)
        with self.assertRaises(ValueError):
            analyze_stat("42 (x) S 1 2", 42)

    def test_rejects_counters_negative_or_no_numeric(self) -> None:
        with self.assertRaises(ValueError):
            analyze_stat(stat(utime=-1), 42)
        spoken_text = stat().replace(" 10 4 ", " nope 4 ")
        with self.assertRaises(ValueError):
            analyze_stat(spoken_text, 42)

    def test_rejects_input_greater_to_64_kib(self) -> None:
        with self.assertRaises(ValueError):
            analyze_stat(stat() + " " * (64 * 1024), 42)

    def test_cpu_delta_times_percentage_and_quantization(self) -> None:
        a, b = StatProcess(42, "R", 100, 50, 9), StatProcess(42, "S", 125, 60, 9)
        outcome = delta_cpu(a, b, 2_000_000_000, 100)
        self.assertEqual(outcome["user_seconds"], 0.25)
        self.assertEqual(outcome["system_seconds"], 0.1)
        self.assertAlmostEqual(outcome["cpu_percent"], 17.5)
        self.assertEqual(outcome["resolution_seconds"], 0.01)
        self.assertEqual(outcome["quantization_error_seconds"], 0.02)
        self.assertAlmostEqual(outcome["quantization_error_percent"], 1.0)

    def test_rejects_pid_recycled(self) -> None:
        with self.assertRaises(ValueError):
            delta_cpu(StatProcess(42, "S", 1, 2, 7), StatProcess(42, "S", 2, 3, 8), 1, 100)

    def test_rejects_regression_of_counters_and_clock_invalid(self) -> None:
        a = StatProcess(42, "S", 10, 10, 7)
        with self.assertRaises(ValueError):
            delta_cpu(a, StatProcess(42, "S", 9, 11, 7), 1, 100)
        for elapsed, hz in ((0, 100), (1, 0), (-1, 100)):
            with self.subTest(elapsed=elapsed, hz=hz), self.assertRaises(ValueError):
                delta_cpu(a, a, elapsed, hz)


if __name__ == "__main__":
    unittest.main()
