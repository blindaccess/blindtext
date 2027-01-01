import csv
import importlib
import io
import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import patch

import first_pcm as p


def valid_state() -> list[Any]:
    rows = []
    for i in range(1, 26):
        phase = "inicial" if i == 1 else "calentamiento" if i <= 5 else "medicion"
        rows.append([i, phase, i * 100, i * 100 + i, i, 22050, 100, 100, 100])
    return rows


def spoken_text(rows: list[Any], header_state: tuple[Any, ...] = p.HEADER) -> str:
    output_result = io.StringIO()
    output_writer = csv.writer(output_result)
    output_writer.writerow(header_state)
    output_writer.writerows(rows)
    return output_result.getvalue()


class Tests(unittest.TestCase):
    def test_analyzes_a_record_of_preparation(self) -> None:
        self.assertEqual(p.analyze_preparation("BT_PREPARACION_NS=123\n"), 123)

    def test_rejects_record_of_preparation_absent_or_duplicate(self) -> None:
        for stderr in (
            "without a marker\n",
            "BT_PREPARACION_NS=1\nBT_PREPARACION_NS=2\n",
        ):
            with self.subTest(stderr=stderr), self.assertRaises(ValueError):
                p.analyze_preparation(stderr)

    def test_rejects_record_of_preparation_invalid(self) -> None:
        for stderr in (
            "BT_PREPARACION_NS=\n",
            "BT_PREPARACION_NS=abc\n",
            "BT_PREPARACION_NS=-1\n",
            "prefix BT_PREPARACION_NS=1\n",
            "BT_PREPARACION_NS=1 extra\n",
            f"BT_PREPARACION_NS={2**64}\n",
        ):
            with self.subTest(stderr=stderr), self.assertRaises(ValueError):
                p.analyze_preparation(stderr)

    def test_count_and_percentiles_without_interpolate(self) -> None:
        r = p.summarize(p.analyze(spoken_text(valid_state())))
        self.assertEqual(
            (
                r.measurements,
                r.initial_ns,
                r.minimum_ns,
                r.p50_ns,
                r.p95_ns,
                r.p99_ns,
                r.maximum_ns,
            ),
            (20, 1, 6, 15, 24, 25, 25),
        )

    def test_partial_no_accepts_as_series(self) -> None:
        with self.assertRaises(ValueError):
            p.analyze(spoken_text(valid_state()[:-1]))

    def test_no_mix_ranges_of_clock(self) -> None:
        for table_column, input_value in [(2, 999999), (3, 0), (4, 999)]:
            rows = valid_state()
            rows[8][table_column] = input_value
            with self.subTest(table_column=table_column), self.assertRaises(ValueError):
                p.analyze(spoken_text(rows))

    def test_no_accepts_audio_lost_or_without_signal(self) -> None:
        for table_column, input_value in [(6, 0), (7, 99), (8, 101)]:
            rows = valid_state()
            rows[12][table_column] = input_value
            with self.subTest(table_column=table_column), self.assertRaises(ValueError):
                p.analyze(spoken_text(rows))

    def test_rejects_duplicate_and_phase_incorrect(self) -> None:
        for table_column, input_value in [(0, 1), (1, "medicion")]:
            rows = valid_state()
            rows[1][table_column] = input_value
            with self.subTest(table_column=table_column), self.assertRaises(ValueError):
                p.analyze(spoken_text(rows))

    def test_header_extra_no_ignores(self) -> None:
        with self.assertRaises(ValueError):
            p.analyze(spoken_text(valid_state(), p.HEADER + ("extra",)))

    # A request starts after the one before gave its first sound, whatever it took itself.
    def test_two_requests_never_overlap(self) -> None:
        for later, is_right in ((-1, False), (0, False), (1, True)):
            rows = valid_state()
            took = rows[8][4]
            start = rows[7][3] + later
            rows[8][2:4] = [start, start + took]
            with self.subTest(later=later):
                if is_right:
                    p.analyze(spoken_text(rows))
                else:
                    with self.assertRaisesRegex(ValueError, "overlap"):
                        p.analyze(spoken_text(rows))

    def test_numbers_no_finite_negative_and_overflowed(self) -> None:
        for input_value in ("NaN", "-1", "1e4", "inf", str(2**64)):
            rows = valid_state()
            rows[9][4] = input_value
            with self.subTest(input_value=input_value), self.assertRaises(ValueError):
                p.analyze(spoken_text(rows))

    def test_frequency_no_can_change_between_requests(self) -> None:
        rows = valid_state()
        rows[16][5] = 48000
        with self.assertRaises(ValueError):
            p.analyze(spoken_text(rows))


class TestsLink(unittest.TestCase):
    # Two ports of the same side are not a stereo output.
    def test_each_side_has_its_port(self) -> None:
        meter = importlib.import_module("link-null-stream").load_meter()

        def port(number: int, node: int, direction: str, channel: str) -> dict[str, Any]:
            properties = {"node.id": node, "audio.channel": channel}
            info = {"direction": direction, "props": properties}
            return {"id": number, "type": "PipeWire:Interface:Port", "info": info}

        def node(number: int, **properties: object) -> dict[str, Any]:
            return {"id": number, "type": "PipeWire:Interface:Node", "info": {"props": properties}}

        client = {
            "id": 9,
            "type": "PipeWire:Interface:Client",
            "info": {"props": {"pipewire.sec.pid": 7}},
        }
        sink = {"node.name": "blindtext.audio.nulo", "media.class": "Audio/Sink"}
        for second, is_right in (("FR", True), ("FL", False)):
            listing = [
                client,
                node(1, **{"client.id": 9}),
                node(2, **sink),
                port(3, 1, "output", "MONO"),
                port(4, 2, "input", "FL"),
                port(5, 2, "input", second),
            ]
            graph = json.dumps(listing)
            with (
                self.subTest(second=second),
                patch.object(meter, "reader_command", return_value=graph),
            ):
                if is_right:
                    self.assertEqual(meter.select_item(7).entries, (4, 5))
                else:
                    with self.assertRaisesRegex(RuntimeError, "ambiguous"):
                        meter.select_item(7)

    # A series takes all the time that it needs, and a probe that stops is not waited for.
    def test_the_series_lasts_while_it_advances(self) -> None:
        meter = importlib.import_module("link-null-stream").load_meter()
        with tempfile.TemporaryDirectory() as folder:
            csv_path = Path(folder) / "series.csv"
            for script, is_right in (
                ("for i in 1 2 3 4 5 6 7 8; do echo $i; sleep 0.2; done; exit 7", True),
                ("echo 1; exec sleep 20", False),
            ):
                with (
                    self.subTest(script=script),
                    csv_path.open("wb") as output,
                    subprocess.Popen(["sh", "-c", script], stdout=output) as child,
                ):
                    try:
                        if is_right:
                            self.assertEqual(meter.wait_for_series(child, csv_path, 1), 7)
                        else:
                            with self.assertRaisesRegex(RuntimeError, "did not move on"):
                                meter.wait_for_series(child, csv_path, 1)
                    finally:
                        child.kill()

    def test_configures_only_nodes_with_ports_missing(self) -> None:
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
                self.assertEqual(
                    [call.args[0][2] for call in reader_command.call_args_list], expected_values
                )


if __name__ == "__main__":
    unittest.main()
