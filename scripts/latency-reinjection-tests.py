import csv
import io
import unittest
from dataclasses import replace
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).parent))
import reinjection_latency as l


def csv_valid():
    output_result = io.StringIO(newline="")
    writer = csv.writer(output_result)
    writer.writerow(l.HEADER)
    startup_state = 1_000
    sequence_chain = 0
    for couple in range(1, 521):
        source_code = l.CODES[(couple - 1) % 3]
        order = ("directo", "reinyectado") if couple % 2 else ("reinyectado", "directo")
        phase = "calentamiento" if couple <= 20 else "medicion"
        for input_value in (1, 0):
            for traversal in order:
                delta = 100 + (traversal == "reinyectado") * 10 + input_value
                sequence_chain += 1
                writer.writerow(
                    (
                        sequence_chain,
                        couple,
                        phase,
                        traversal,
                        source_code,
                        input_value,
                        startup_state,
                        startup_state + delta,
                        delta,
                    )
                )
                startup_state += delta + 1
    return output_result.getvalue()


class Tests(unittest.TestCase):
    def test_series_complete_and_difference_negative(self):
        records = l.analyze(csv_valid())
        outcome = l.analyze_series([records, records])
        sequence_set = outcome["series"][0]
        self.assertEqual(sequence_set["rutas"]["directo"]["muestras"], 1000)
        self.assertEqual(
            sequence_set["diferencia_pareada_reinyectado_menos_directo_ns"]["muestras"], 1000
        )
        self.assertEqual(
            sequence_set["diferencia_pareada_reinyectado_menos_directo_ns"]["min_ns"], 10
        )

    def test_rejects_partial_and_row_additional(self):
        spoken_text = csv_valid()
        with self.assertRaises(ValueError):
            l.analyze("\n".join(spoken_text.splitlines()[:-1]))
        with self.assertRaises(ValueError):
            l.analyze(spoken_text + spoken_text.splitlines()[-1] + "\n")

    def test_rejects_header_extra_and_missing(self):
        spoken_text = csv_valid()
        line_count = spoken_text.splitlines()
        with self.assertRaises(ValueError):
            l.analyze(line_count[0] + ",extra\n" + "\n".join(line_count[1:]))
        with self.assertRaises(ValueError):
            l.analyze(
                ",".join(l.HEADER[:-1])
                + "\n"
                + "\n".join(",".join(x.split(",")[:-1]) for x in line_count[1:])
            )

    def test_rejects_numbers_no_integers_or_outside_of_range(self):
        for input_value in ("NaN", "-1", "+2", "1.2", "1e3", str(2**64)):
            spoken_text = csv_valid().splitlines()
            data_fields = spoken_text[1].split(",")
            data_fields[6] = input_value
            spoken_text[1] = ",".join(data_fields)
            with self.subTest(input_value=input_value), self.assertRaises(ValueError):
                l.analyze("\n".join(spoken_text))

    def test_rejects_sequence_phase_code_value_and_order(self):
        for table_column, input_value in (
            (0, "2"),
            (1, "2"),
            (2, "medicion"),
            (4, "31"),
            (5, "0"),
            (3, "reinyectado"),
        ):
            rows = csv_valid().splitlines()
            data_fields = rows[1].split(",")
            data_fields[table_column] = input_value
            rows[1] = ",".join(data_fields)
            with self.subTest(table_column=table_column), self.assertRaises(ValueError):
                l.analyze("\n".join(rows))

    def test_rejects_time_incoherent_limit_and_overlap(self):
        for mutation in (
            lambda x: x.__setitem__(8, "0"),
            lambda x: x.__setitem__(7, str(int(x[6]) + 2_000_000_001)),
            lambda x: x.__setitem__(6, "0"),
        ):
            rows = csv_valid().splitlines()
            data_fields = rows[1].split(",")
            mutation(data_fields)
            rows[1] = ",".join(data_fields)
            with self.assertRaises(ValueError):
                l.analyze("\n".join(rows))

    def test_rejects_file_greater_to_a_mib(self):
        with self.assertRaises(ValueError):
            l.analyze("x" * (l.LIMIT_FILE + 1))

    def test_requires_two_series(self):
        records = l.analyze(csv_valid())
        for series in ([], [records], [records, records, records]):
            with self.assertRaises(ValueError):
                l.analyze_series(series)

    def test_difference_paired_can_be_negative(self):
        base = list(l.analyze(csv_valid()))
        for i, r in enumerate(base):
            if r.phase == "medicion" and r.traversal == "reinyectado":
                base[i] = replace(
                    r, delta_ns=r.delta_ns - 20, end_ns=r.start_ns + r.delta_ns - 20
                )
        outcome = l.analyze_series([tuple(base), tuple(base)])
        self.assertLess(
            outcome["series"][0]["diferencia_pareada_reinyectado_menos_directo_ns"][
                "mean_ns"
            ],
            0,
        )


if __name__ == "__main__":
    unittest.main()
