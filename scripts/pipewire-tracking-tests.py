#!/usr/bin/env python3
"""Following with a real wireplumber. It only changes the private server of the test."""

import json
import os
import re
import selectors
import signal
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path
from types import FrameType
from typing import Any, Never, TypeVar

from pcm_tracking import MAX_BYTES, analyze_pcm

# What a question about the server finds.
Found = TypeVar("Found")


def require(condition: object, correspondence: str) -> None:
    if not condition:
        raise RuntimeError(correspondence)


class Trial:
    def __init__(self, binary: str, destination: Path) -> None:
        self.binary, self.destination = binary, destination
        self.upper_bound = time.monotonic() + 45
        self.processes, self.files, self.grabs = [], [], []
        self.child = None
        self.pending = bytearray()
        self.selector = selectors.DefaultSelector()
        self.serial = None
        self.records = []

    def remaining(self, greatest: float = 3) -> float:
        input_value = min(greatest, self.upper_bound - time.monotonic())
        require(input_value > 0, "the global time limit of the tracking ran out")
        return input_value

    def reader_command(self, call_arguments: list[str]) -> bytes:
        p = subprocess.run(
            call_arguments, capture_output=True, timeout=self.remaining(), check=False
        )
        require(
            p.returncode == 0, f"{call_arguments[0]} failed: {p.stderr.decode(errors='replace')}"
        )
        require(len(p.stdout) <= 4 * 1024 * 1024, "the answer is too large")
        return p.stdout

    def objects(self) -> list[Any]:
        data = json.loads(self.reader_command(["pw-dump"]))
        require(isinstance(data, list), "invalid graph")
        return data

    def wait_until_ready(self, search_query: Callable[[], Found], seconds: int = 6) -> Found:
        upper_bound = time.monotonic() + self.remaining(seconds)
        while time.monotonic() < upper_bound:
            for p in self.processes:
                require(p.poll() is None, f"a process of the test ended: {p.args}")
            outcome = search_query()
            if outcome:
                return outcome
            time.sleep(min(0.05, self.remaining(0.05)))
        raise RuntimeError("no progress within the time limit of the tracking")

    def fire(
        self, call_arguments: list[str], object_name: str, stdin: int | None = None
    ) -> subprocess.Popen[bytes]:
        log = (self.destination / object_name).open("xb")
        self.files.append(log)
        p = subprocess.Popen(
            call_arguments, stdin=stdin or subprocess.DEVNULL, stdout=log, stderr=log
        )
        self.processes.append(p)
        return p

    @staticmethod
    def props(accessible_object: dict[str, Any]) -> dict[str, Any]:
        return accessible_object.get("info", {}).get("props", {})

    def node(self, object_name: str, data: list[Any] | None = None) -> dict[str, Any] | None:
        located_state = [
            o
            for o in (self.objects() if data is None else data)
            if o.get("type") == "PipeWire:Interface:Node"
            and self.props(o).get("node.name") == object_name
        ]
        require(len(located_state) <= 1, "the name of the node is ambiguous")
        return located_state[0] if located_state else None

    def configured_default(self, object_name: str) -> bool:
        for o in self.objects():
            if (
                o.get("type") != "PipeWire:Interface:Metadata"
                or o.get("props", {}).get("metadata.name") != "default"
            ):
                continue
            for registration in o.get("metadata", []):
                if (
                    registration.get("subject") == 0
                    and registration.get("key") == "default.audio.sink"
                ):
                    input_value = registration.get("value")
                    if isinstance(input_value, str):
                        input_value = json.loads(input_value)
                    return isinstance(input_value, dict) and input_value.get("name") == object_name
        return False

    def set_default(self, node: dict[str, Any]) -> None:
        self.reader_command(["wpctl", "set-default", str(node["id"])])
        self.wait_until_ready(lambda: self.configured_default(self.props(node)["node.name"]))

    # Records a sink. If it goes away, the capture stays: another sink would have the same voice.
    def capture_record(self, node: dict[str, Any], object_name: str) -> dict[str, Any]:
        serial = str(self.props(node)["object.serial"])
        file_item = self.destination / (object_name + ".f32")
        log = (self.destination / (object_name + ".log")).open("xb")
        pcm = file_item.open("xb")
        self.files.extend([log, pcm])
        p = subprocess.Popen(
            [
                "pw-cat",
                "--record",
                "--raw",
                "--format",
                "f32",
                "--rate",
                "48000",
                "--channels",
                "2",
                "--channel-map",
                "FL,FR",
                "--latency",
                "128",
                "--target",
                serial,
                "--properties",
                (
                    f"{{ node.name=blindtext.captura.{object_name} stream.capture.sink=true "
                    "node.passive=true node.dont-reconnect=true }"
                ),
                "-",
            ],
            stdin=subprocess.DEVNULL,
            stdout=pcm,
            stderr=log,
        )
        self.processes.append(p)
        capture = {"proceso": p, "archivo": file_item, "nombre": object_name}
        self.grabs.append(capture)
        return capture

    def halt(self, p: subprocess.Popen[bytes]) -> None:
        if p.poll() is None:
            p.terminate()
            try:
                p.wait(timeout=2)
            except subprocess.TimeoutExpired:
                p.kill()
                p.wait(timeout=2)
        if p in self.processes:
            self.processes.remove(p)

    def read_pcm(self, capture: dict[str, Any], final: bool = False) -> bytes:
        extent = capture["archivo"].stat().st_size
        require(extent <= MAX_BYTES, "the pcm capture is too large")
        with capture["archivo"].open("rb") as file_item:
            data = file_item.read(MAX_BYTES + 1)
        require(len(data) <= MAX_BYTES, "the pcm capture is too large")
        if not final:
            data = data[: len(data) // 8 * 8]
        return data

    def pcm_phase(self, capture: dict[str, Any], phase: int, final: bool = False) -> int:
        data = self.read_pcm(capture, final)
        if not data and not final:
            return 0
        return analyze_pcm(data, phase, final=final)

    def get_line(self) -> str:
        while b"\n" not in self.pending:
            require(len(self.pending) <= 4096, "a line of rust is too long")
            require(self.selector.select(self.remaining(12)), "the wait for rust ran out")
            block_segment = os.read(self.child.stdout.fileno(), 4096)
            require(block_segment, "rust ended without completing the protocol")
            self.pending.extend(block_segment)
        text_line, _, remainder = self.pending.partition(b"\n")
        self.pending = bytearray(remainder)
        spoken_text = text_line.decode("ascii")
        self.records.append(spoken_text)
        print(spoken_text, flush=True)
        return spoken_text

    def order(self, spoken_text: str) -> str:
        self.child.stdin.write((spoken_text + "\n").encode("ascii"))
        self.child.stdin.flush()
        return self.get_line()

    def confirm_phase(self, number: int) -> None:
        match_result = re.fullmatch(
            r"fase (\d+) callbacks (\d+) total (\d+)", self.order(f"fase{number}")
        )
        require(
            match_result is not None
            and int(match_result[1]) == number
            and int(match_result[2]) >= 4
            and int(match_result[3]) >= int(match_result[2]),
            "invalid confirmation of the phase",
        )

    def graph_destination(self, object_name: str, stage: str) -> dict[str, Any] | bool:
        data = self.objects()
        source_object = self.node("blindtext", data)
        sink = self.node(object_name, data)
        if not source_object or not sink:
            return False
        props = self.props(source_object)
        clients = {
            o["id"]: self.props(o) for o in data if o.get("type") == "PipeWire:Interface:Client"
        }
        client = clients.get(props.get("client.id"), {})
        require(
            int(client.get("pipewire.sec.pid", -1)) == self.child.pid,
            "the pid of the stream is another",
        )
        require(props.get("node.autoconnect") is True, "autoconnect is missing")
        require(
            not props.get("target.object") and not props.get("node.dont-reconnect"),
            "the stream is pinned to a destination",
        )
        serial = props["object.serial"]
        if self.serial is None:
            self.serial = serial
        require(self.serial == serial, "the stream changed its identity")
        links = [
            o
            for o in data
            if o.get("type") == "PipeWire:Interface:Link"
            and o.get("info", {}).get("output-node-id") == source_object["id"]
        ]
        if len(links) != 2 or any(
            o["info"].get("input-node-id") != sink["id"] or o["info"].get("state") != "active"
            for o in links
        ):
            return False
        self.destination.joinpath(stage + "-grafo.json").write_text(json.dumps(data))
        return {
            "fuente": source_object["id"],
            "serial": serial,
            "sumidero": sink["id"],
            "pid": self.child.pid,
        }

    # Creates a null sink with that name and waits for it to appear.
    def create_sink(self, name: str) -> dict[str, Any]:
        described = (
            f"{{ factory.name=support.null-audio-sink node.name={name} media.class=Audio/Sink "
            "object.linger=true audio.position=[ FL FR ] }"
        )
        self.reader_command(["pw-cli", "create-node", "adapter", described])
        return self.wait_until_ready(lambda: self.node(name))

    # Starts the output of the reader and waits until it is ready.
    def start_output(self) -> None:
        log = (self.destination / "rust.stderr").open("xb")
        self.files.append(log)
        self.child = subprocess.Popen(
            [self.binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log
        )
        self.processes.append(self.child)
        os.set_blocking(self.child.stdout.fileno(), False)
        self.selector.register(self.child.stdout, selectors.EVENT_READ)
        require(
            self.get_line() == f"preparada pid {self.child.pid}",
            "wrong pid or first protocol",
        )

    # The voice of that phase goes to that sink, and is recorded there.
    def follow(self, name: str, phase: int, capture: dict[str, Any]) -> dict[str, Any]:
        stage = self.wait_until_ready(lambda: self.graph_destination(name, f"fase{phase}"))
        self.confirm_phase(phase)
        self.wait_until_ready(lambda: self.pcm_phase(capture, phase) >= 512)
        return stage

    # The sink that was not chosen gets nothing. One without links may give no samples, and then
    # the proof is that the voice is still linked only to the other one.
    def check_silent(self, capture: dict[str, Any], chosen: str) -> str:
        samples = self.read_pcm(capture)
        require(not any(samples), "the sink that was not chosen got signal")
        if len(samples) >= 512 * 8:
            return "recorded zeros"
        require(
            self.graph_destination(chosen, "silencio"), "the voice is not only in the chosen one"
        )
        return "no links, and no samples"

    # Ends a recording and gives what was heard of that phase in it.
    def finish_capture(self, capture: dict[str, Any], phase: int) -> int:
        self.halt(capture["proceso"])
        return self.pcm_phase(capture, phase, final=True)

    # real absence of outputs: the driver does not fabricate links or another stream.
    def check_no_outputs(self) -> None:
        time.sleep(self.remaining(1))
        without_output = self.objects()
        require(
            not any(
                o.get("type") == "PipeWire:Interface:Node"
                and self.props(o).get("media.class") == "Audio/Sink"
                for o in without_output
            ),
            "an output was left in the test of absence",
        )
        self.destination.joinpath("sin-salidas-grafo.json").write_text(json.dumps(without_output))

    # Closes the output and checks what it says when it goes.
    def close_output(self) -> None:
        close_out = self.order("cerrar")
        require(
            re.fullmatch(
                r"cerrada callbacks \d+ rust \d+ positivo [01] callbacks_completos 2", close_out
            ),
            "incomplete close",
        )
        self.child.wait(timeout=self.remaining())
        require(self.child.returncode == 0, "rust did not close well")
        self.processes.remove(self.child)

    def execute(self) -> None:
        first, second, third = (
            "blindtext.audio.nulo",
            "blindtext.cambio.b",
            "blindtext.cambio.c",
        )
        self.fire(["/usr/bin/wireplumber", "-p", "policy"], "wireplumber.log")
        a = self.wait_until_ready(lambda: self.node(first))
        self.wait_until_ready(lambda: self.configured_default(first))
        b = self.create_sink(second)
        self.set_default(a)
        for node in (a, b):
            self.reader_command(["wpctl", "set-volume", str(node["id"]), "1.0"])
        ca, cb = self.capture_record(a, "a-inicial"), self.capture_record(b, "b")
        self.start_output()
        stages = [self.follow(first, 1, ca)]
        silence = self.check_silent(cb, first)
        self.set_default(b)
        stages.append(self.follow(second, 2, cb))
        counts = [self.finish_capture(ca, 1)]
        ca_final = self.capture_record(a, "a-retorno")
        # only the active destination is removed. wireplumber must choose the remaining one.
        self.reader_command(["pw-cli", "destroy", str(b["id"])])
        counts.append(self.finish_capture(cb, 2))
        self.wait_until_ready(lambda: not self.node(second))
        self.wait_until_ready(lambda: self.configured_default(first))
        stages.append(self.follow(first, 3, ca_final))
        counts.append(self.finish_capture(ca_final, 3))
        self.reader_command(["pw-cli", "destroy", str(a["id"])])
        self.wait_until_ready(lambda: not self.node(first))
        self.check_no_outputs()
        c = self.create_sink(third)
        self.reader_command(["wpctl", "set-volume", str(c["id"]), "1.0"])
        cc = self.capture_record(c, "c-nueva")
        self.wait_until_ready(lambda: self.configured_default(third))
        stages.append(self.follow(third, 4, cc))
        self.close_output()
        counts.append(self.finish_capture(cc, 4))
        self.destination.joinpath("resultado.json").write_text(
            json.dumps(
                {
                    "etapas": stages,
                    "pcm": counts,
                    "protocolo": self.records,
                    "silencio_de_b": silence,
                }
            )
        )
        print(
            "tracking checked: default a, default b, b removed and back to a, absence and "
            "new output; same stream",
            flush=True,
        )

    def shut(self) -> None:
        for p in list(reversed(self.processes)):
            self.halt(p)
        self.selector.close()
        for f in self.files:
            f.close()
        if self.child:
            for f in (self.child.stdin, self.child.stdout):
                if f:
                    f.close()


def main() -> None:
    require(len(sys.argv) == 3, "usage: pipewire-tracking-tests.py PROGRAM DESTINATION")
    runtime = Path(os.environ.get("XDG_RUNTIME_DIR", ""))
    require(
        runtime.is_absolute()
        and runtime.name == "runtime"
        and runtime.parent.name.startswith("blindtext-sesion-audio."),
        "the runtime is not private",
    )
    require(bool(os.environ.get("DBUS_SESSION_BUS_ADDRESS")), "the bus is not private")
    destination = Path(sys.argv[2])
    require(
        destination.is_absolute() and not destination.exists(),
        "the destination of the evidence has to be free and absolute",
    )
    destination.mkdir(mode=0o700)
    trial = Trial(sys.argv[1], destination)

    def event_signal(number: int, _frame: FrameType | None) -> Never:
        raise RuntimeError(f"test interrupted by signal {number}")

    for number in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(number, event_signal)
    try:
        trial.execute()
    finally:
        trial.shut()


if __name__ == "__main__":
    main()
