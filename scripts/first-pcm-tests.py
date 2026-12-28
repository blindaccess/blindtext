import csv
import importlib
import io
import unittest
from unittest.mock import patch

import first_pcm as p


def valid_state():
    rows = []
    for i in range(1, 26):
        phase = "inicial" if i == 1 else "calentamiento" if i <= 5 else "medicion"
        rows.append([i, phase, i * 100, i * 100 + i, i, 22050, 100, 100, 100])
    return rows


def spoken_text(rows, header_state=p.HEADER):
    output_result = io.StringIO()
    output_writer = csv.writer(output_result)
    output_writer.writerow(header_state)
    output_writer.writerows(rows)
    return output_result.getvalue()


class Tests(unittest.TestCase):
    def test_analyzes_a_record_of_preparation(self):
        self.assertEqual(p.analyze_preparation("BT_PREPARACION_NS=123\n"), 123)

    def test_rejects_record_of_preparation_absent_or_duplicate(self):
        for stderr in (
            "sin marcador\n",
            "BT_PREPARACION_NS=1\nBT_PREPARACION_NS=2\n",
        ):
            with self.subTest(stderr=stderr), self.assertRaises(ValueError):
                p.analyze_preparation(stderr)

    def test_rejects_record_of_preparation_invalid(self):
        for stderr in (
            "BT_PREPARACION_NS=\n",
            "BT_PREPARACION_NS=abc\n",
            "BT_PREPARACION_NS=-1\n",
            "prefijo BT_PREPARACION_NS=1\n",
            "BT_PREPARACION_NS=1 extra\n",
            f"BT_PREPARACION_NS={2**64}\n",
        ):
            with self.subTest(stderr=stderr), self.assertRaises(ValueError):
                p.analyze_preparation(stderr)

    def test_count_and_percentiles_without_interpolate(self):
        r = p.summarize(p.analyze(spoken_text(valid_state())))
        self.assertEqual(
            (r.measurements, r.initial_ns, r.minimum_ns, r.p50_ns, r.p95_ns, r.p99_ns, r.maximum_ns),
            (20, 1, 6, 15, 24, 25, 25),
        )

    def test_partial_no_accepts_as_series(self):
        with self.assertRaises(ValueError):
            p.analyze(spoken_text(valid_state()[:-1]))

    def test_no_mix_ranges_of_clock(self):
        for table_column, input_value in [(2, 999999), (3, 0), (4, 999)]:
            rows = valid_state()
            rows[8][table_column] = input_value
            with self.subTest(table_column=table_column), self.assertRaises(ValueError):
                p.analyze(spoken_text(rows))

    def test_no_accepts_audio_lost_or_without_signal(self):
        for table_column, input_value in [(6, 0), (7, 99), (8, 101)]:
            rows = valid_state()
            rows[12][table_column] = input_value
            with self.subTest(table_column=table_column), self.assertRaises(ValueError):
                p.analyze(spoken_text(rows))

    def test_rejects_duplicate_and_phase_incorrect(self):
        for table_column, input_value in [(0, 1), (1, "medicion")]:
            rows = valid_state()
            rows[1][table_column] = input_value
            with self.subTest(table_column=table_column), self.assertRaises(ValueError):
                p.analyze(spoken_text(rows))

    def test_header_extra_no_ignores(self):
        with self.assertRaises(ValueError):
            p.analyze(spoken_text(valid_state(), p.HEADER + ("extra",)))

    def test_numbers_no_finite_negative_and_overflowed(self):
        for input_value in ("NaN", "-1", "1e4", "inf", str(2**64)):
            rows = valid_state()
            rows[9][4] = input_value
            with self.subTest(input_value=input_value), self.assertRaises(ValueError):
                p.analyze(spoken_text(rows))

    def test_frequency_no_can_change_between_requests(self):
        rows = valid_state()
        rows[16][5] = 48000
        with self.assertRaises(ValueError):
            p.analyze(spoken_text(rows))



class TestsLink(unittest.TestCase):
    def test_configures_only_nodes_with_ports_missing(self):
        meter = importlib.import_module("link-null-stream").load_meter()
        for output_result, entries, expected_values in (
            (3, (4, 5), []),
            (None, (4, 5), ["1"]),
            (3, (), ["2"]),
            (None, (4,), ["1", "2"]),
        ):
            with self.subTest(output_result=output_result, entries=entries):
                selection = meter.Disambiguation(1, 2, output_result, entries, ())
                configured_values = set()
                with patch.object(meter, "reader_command") as reader_command:
                    meter.configure(selection, configured_values)
                    meter.configure(selection, configured_values)
                self.assertEqual([call.args[0][2] for call in reader_command.call_args_list], expected_values)


if __name__ == "__main__":
    unittest.main()
