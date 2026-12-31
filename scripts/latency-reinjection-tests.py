import csv
import io
import sys
import unittest
from dataclasses import replace
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import reinjection_latency as l


def csv_valid() -> str:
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
    def test_series_complete_and_difference_negative(self) -> None:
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

    def test_rejects_partial_and_row_additional(self) -> None:
        spoken_text = csv_valid()
        with self.assertRaises(ValueError):
            l.analyze("\n".join(spoken_text.splitlines()[:-1]))
        with self.assertRaises(ValueError):
            l.analyze(spoken_text + spoken_text.splitlines()[-1] + "\n")

    def test_rejects_header_extra_and_missing(self) -> None:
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

    def test_rejects_numbers_no_integers_or_outside_of_range(self) -> None:
        for input_value in ("NaN", "-1", "+2", "1.2", "1e3", str(2**64)):
            spoken_text = csv_valid().splitlines()
            data_fields = spoken_text[1].split(",")
            data_fields[6] = input_value
            spoken_text[1] = ",".join(data_fields)
            with self.subTest(input_value=input_value), self.assertRaises(ValueError):
                l.analyze("\n".join(spoken_text))

    def test_rejects_sequence_phase_code_value_and_order(self) -> None:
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

    # Each condition fails alone: the other figures of the row agree.
    def test_rejects_time_incoherent_limit_and_overlap(self) -> None:
        rows = [row.split(",") for row in csv_valid().splitlines()]
        last, middle = len(rows) - 1, 100
        end_before = int(rows[middle - 1][7])

        def refuse(row: int, start: int, end: int, delta: int, reason: str | None) -> None:
            changed = [list(fields) for fields in rows]
            changed[row][6:9] = [str(start), str(end), str(delta)]
            text = "\n".join(",".join(fields) for fields in changed)
            with self.subTest(row=row, start=start, delta=delta):
                if reason is None:
                    l.analyze(text)
                else:
                    with self.assertRaisesRegex(ValueError, reason):
                        l.analyze(text)

        start = int(rows[last][6])
        greatest = l.MAX_DELTA_NS
        refuse(last, start, start + greatest, greatest, None)
        refuse(last, start, start + greatest + 1, greatest + 1, "intervalo permitido")
        refuse(last, start, start + 100, 0, "intervalo permitido")
        refuse(last, start, start + 100, 99, "incoherente")
        end = int(rows[middle][7])
        refuse(middle, end_before + 1, end, end - end_before - 1, None)
        refuse(middle, end_before, end, end - end_before, "superpuestos")

    def test_rejects_file_greater_to_a_mib(self) -> None:
        with self.assertRaises(ValueError):
            l.analyze("x" * (l.LIMIT_FILE + 1))

    def test_requires_two_series(self) -> None:
        records = l.analyze(csv_valid())
        for series in ([], [records], [records, records, records]):
            with self.assertRaises(ValueError):
                l.analyze_series(series)

    def test_difference_paired_can_be_negative(self) -> None:
        base = list(l.analyze(csv_valid()))
        for i, r in enumerate(base):
            if r.phase == "medicion" and r.traversal == "reinyectado":
                base[i] = replace(r, delta_ns=r.delta_ns - 20, end_ns=r.start_ns + r.delta_ns - 20)
        outcome = l.analyze_series([tuple(base), tuple(base)])
        self.assertLess(
            outcome["series"][0]["diferencia_pareada_reinyectado_menos_directo_ns"]["mean_ns"],
            0,
        )


if __name__ == "__main__":
    unittest.main()
