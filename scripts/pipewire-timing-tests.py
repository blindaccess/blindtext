import re
import unittest

from pipewire_time import analyze_times


def text_line(cycle: int, item_index: int, **changes: int) -> str:
    values = {
        "now": 1_000_000 + item_index * 1_000_000,
        "num": 1,
        "denom": 48000,
        "ticks": 100 + item_index,
        "delay": -7,
    } | changes
    return (
        f"tiempo nativo ciclo {cycle} indice {item_index} now {values['now']} num {values['num']} "
        f"denom {values['denom']} ticks {values['ticks']} delay {values['delay']} queued 2 "
        "buffered 3 queued_buffers 4 avail_buffers 5 size 6"
    )


def log_valid() -> str:
    return "\n".join(text_line(c, i) for c in (1, 2) for i in range(1, 6))


class TestsTimePipewire(unittest.TestCase):
    def test_ten_samples_sorted_and_delay_negative(self) -> None:
        samples = analyze_times("ruido\n" + log_valid())
        self.assertEqual(len(samples), 10)
        self.assertEqual(samples[0]["delay"], -7)
        self.assertEqual((samples[-1]["ciclo"], samples[-1]["indice"]), (2, 5))

    def test_rejects_missing_duplicate_out_of_order_and_prefix_malformed(self) -> None:
        rows = log_valid().splitlines()
        cases = (
            rows[:-1],
            rows + [rows[-1]],
            [rows[1], rows[0], *rows[2:]],
            [*rows, "tiempo nativo ciclo 1 roto"],
        )
        for rows_bad in cases:
            with self.subTest(quantity=len(rows_bad)), self.assertRaises(ValueError):
                analyze_times("\n".join(rows_bad))

    def test_rejects_clock_or_denominator_zero(self) -> None:
        rows = log_valid().splitlines()
        cases = (("now", "0"), ("denom", "0"), ("num", "0"))
        for data_field, input_value in cases:
            rows_bad = rows.copy()
            rows_bad[0] = re.sub(rf"{data_field} \d+", f"{data_field} {input_value}", rows_bad[0])
            with self.subTest(data_field=data_field), self.assertRaises(ValueError):
                analyze_times("\n".join(rows_bad))

    def test_rejects_backspace_and_ticks_without_progress(self) -> None:
        base = log_valid().splitlines()
        for data_field, input_value in (("now", "1"), ("ticks", "1")):
            rows = base.copy()
            goal = 1
            rows[goal] = re.sub(rf"{data_field} \d+", f"{data_field} {input_value}", rows[goal])
            with (
                self.subTest(data_field=data_field, input_value=input_value),
                self.assertRaises(ValueError),
            ):
                analyze_times("\n".join(rows))
        stationary = [re.sub(r"ticks \d+", "ticks 1", row_entry) for row_entry in base]
        with self.assertRaises(ValueError):
            analyze_times("\n".join(stationary))
        repeated_items = base.copy()
        repeated_items[1] = re.sub(r"ticks \d+", "ticks 101", repeated_items[1])
        self.assertEqual(len(analyze_times("\n".join(repeated_items))), 10)

    def test_rejects_fields_outside_of_the_abi_and_input_excessive(self) -> None:
        base = log_valid()
        for data_field, input_value in [
            ("num", 1 << 32),
            ("ticks", 1 << 64),
            ("now", 1 << 63),
            ("delay", 1 << 63),
        ]:
            broken_item = re.sub(
                rf"{data_field} -?\d+", f"{data_field} {input_value}", base, count=1
            )
            with self.assertRaises(ValueError):
                analyze_times(broken_item)
        with self.assertRaises(ValueError):
            analyze_times("x" * 65537)


if __name__ == "__main__":
    unittest.main()
