#!/usr/bin/env python3
"""Restarts only the pipewire of the private launcher and tests how the same owner recovers."""

import importlib.util
import json
import os
import re
import signal
import struct
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

from pcm_tracking import VALUES_PHASE, ErrorCapture, analyze_pcm

# second pass of the same capture protocol, deadlines and child cleanup.
file_path = Path(__file__).with_name("pipewire-tracking-tests.py")
specification = importlib.util.spec_from_file_location("seguimiento", file_path)
tracking = importlib.util.module_from_spec(specification)
sys.modules[specification.name] = tracking
specification.loader.exec_module(tracking)
require = tracking.require


class TrialRecovery(tracking.Trial):
    def __init__(self, binary: Path, destination: Path) -> None:
        super().__init__(binary, destination)
        self.upper_bound = time.monotonic() + 65
        self.server = None
        self.administrator = None
        self.servers = []
        self.exhaust = os.environ.get("BLINDTEXT_RECUPERACION_MAX_INTENTOS") == "2"

    def server_initial(self) -> int:
        pid = int(os.environ["BLINDTEXT_PIPEWIRE_PID"])
        current_status = Path(f"/proc/{pid}/status").read_text()
        require(
            re.search(rf"^PPid:\s*{os.getpid()}\s*$", current_status, re.MULTILINE),
            "the first server is not a child of this driver",
        )
        require(
            Path(f"/proc/{pid}/exe").readlink().name == "pipewire", "the pid is not of pipewire"
        )
        self.servers.append(pid)
        return pid

    def stop_server_initial(self, pid: int) -> None:
        os.kill(pid, signal.SIGTERM)
        upper_bound = time.monotonic() + self.remaining(3)
        while time.monotonic() < upper_bound:
            collected, _ = os.waitpid(pid, os.WNOHANG)
            if collected == pid:
                return
            time.sleep(0.02)
        os.kill(pid, signal.SIGKILL)
        os.waitpid(pid, 0)
        raise RuntimeError("the first server needed a kill")

    def start_server(self, phase: int) -> int:
        self.server = self.fire(["pipewire"], f"pipewire-{phase}.log")
        self.servers.append(self.server.pid)

        def ready_state() -> bool | None:
            try:
                self.reader_command(["pw-cli", "info", "0"])
                return True
            except RuntimeError:
                return False

        self.wait_until_ready(ready_state)
        object_name = f"blindtext.reinicio.{phase}"
        self.reader_command(
            [
                "pw-cli",
                "create-node",
                "adapter",
                (
                    "{ factory.name=support.null-audio-sink "
                    f"node.name={object_name} media.class=Audio/Sink object.linger=true "
                    "audio.position=[ FL FR ] }"
                ),
            ]
        )
        self.administrator = self.fire(
            ["/usr/bin/wireplumber", "-p", "policy"], f"wireplumber-{phase}.log"
        )
        node = self.wait_until_ready(lambda: self.node(object_name))
        self.wait_until_ready(lambda: self.configured_default(object_name))
        self.reader_command(["wpctl", "set-volume", str(node["id"]), "1.0"])
        self.serial = None  # new transport, same process, and the producer is checked by rust.
        return node

    def poll(self) -> dict[str, Any]:
        text_line = self.order("sondear")
        m = re.fullmatch(
            r"sondeo estado (Esperando|Conectando|Disponible|Terminal) error (.+) resets "
            r"(\d+) callbacks (\d+)",
            text_line,
        )
        require(m is not None, "invalid answer to the poll")
        return {"estado": m[1], "error": m[2], "resets": int(m[3]), "callbacks": int(m[4])}

    def wait_available(self, resets: int) -> dict[str, Any] | bool:
        def search_query() -> dict[str, Any] | bool:
            polling = self.poll()
            require(polling["estado"] != "Terminal", f"unexpected terminal failure: {polling}")
            require(polling["resets"] == resets, "dsp restarted more than once for a loss")
            if polling["estado"] == "Disponible":
                return polling
            time.sleep(self.remaining(0.26))
            return False

        return self.wait_until_ready(search_query, seconds=12)

    def pcm_new(self, capture: Path, phase: int, final: bool = False) -> int:
        data = self.read_pcm(capture, final)
        if not data and not final:
            return 0
        # after rebuilding, not even one frame of an old phrase may appear.
        anticipated = VALUES_PHASE[phase - 1]
        whole = data[: len(data) // 8 * 8]
        require(
            all(couple in ((0.0, 0.0), anticipated) for couple in struct.iter_unpack("<ff", whole)),
            "old pcm was played after the reconnection",
        )
        try:
            return analyze_pcm(data, phase, final=True)
        except ErrorCapture as error:
            if not final and "fewer than 512" in str(error):
                return 0
            raise

    # Starts the reader without an audio server. It waits, with few attempts. Gives its answer.
    def start_without_server(self) -> dict[str, Any]:
        self.stop_server_initial(self.server_initial())
        log = (self.destination / "rust.stderr").open("xb")
        self.files.append(log)
        self.child = subprocess.Popen(
            [self.binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log
        )
        self.processes.append(self.child)
        os.set_blocking(self.child.stdout.fileno(), False)
        self.selector.register(self.child.stdout, tracking.selectors.EVENT_READ)
        require(self.get_line() == f"preparada pid {self.child.pid}", "invalid first protocol")
        answered = time.monotonic()
        first_entry = self.poll()
        require(
            first_entry["estado"] == "Esperando"
            and first_entry["error"] != "ninguno"
            and first_entry["resets"] == 0,
            "without a server the processor was not kept to try again",
        )
        # do not consume additional attempts within the spacing.
        immediate = self.poll()
        # a computer that was busy meanwhile may have reached the time of the next attempt
        is_late = time.monotonic() - answered >= 0.25
        require(
            immediate["estado"] == "Esperando" and (is_late or immediate["error"] == "ninguno"),
            "the new attempt is busy",
        )
        return immediate

    # It gives up waiting, says so once and closes well.
    def give_up(self, immediate: dict[str, Any]) -> None:
        time.sleep(self.remaining(0.26))
        if immediate["error"] == "ninguno":
            require(self.poll()["estado"] == "Esperando", "invalid second attempt")
        terminal = self.poll()
        require(
            terminal["estado"] == "Terminal"
            and "intentos_recuperacion_agotados" in terminal["error"],
            "the attempts did not run out",
        )
        for _ in range(3):
            current_item = self.poll()
            require(
                current_item["estado"] == "Terminal" and current_item["error"] == "ninguno",
                "it tried again after running out",
            )
        close_out = self.order("cerrar")
        require(
            "destrucciones 1" in close_out and "resets 0 callbacks 0" in close_out,
            "the exhausted session closed wrongly",
        )
        self.child.wait(timeout=self.remaining())
        require(self.child.returncode == 0, "the owner failed when the exhausted one was cancelled")
        self.processes.remove(self.child)
        self.destination.joinpath("resultado.json").write_text(
            json.dumps({"agotada": True, "protocolo": self.records})
        )

    # A new server gets the voice of its phase, and nothing of the previous one.
    def run_phase(self, phase: int) -> tuple[dict[str, Any], int]:
        node = self.start_server(phase)
        self.wait_available(phase - 1)
        object_name = self.props(node)["node.name"]
        stage = self.wait_until_ready(lambda: self.graph_destination(object_name, f"fase{phase}"))
        stage["pid_servidor"] = self.server.pid
        capture = self.capture_record(node, f"fase{phase}")

        def capture_list() -> bool:
            data = self.read_pcm(capture)
            require(
                all(input_value == 0 for input_value in data),
                "signal before the phase was enabled",
            )
            return len(data) >= 512 * 8

        self.wait_until_ready(capture_list)
        text_line = self.order(f"fase{phase}")
        require(
            text_line
            == f"fase {phase} muestras 16384 obsoletas {int(phase > 1)} resets {phase - 1}",
            "the producer or the generation was replaced",
        )
        self.wait_until_ready(lambda: self.pcm_new(capture, phase) >= 512)
        self.halt(capture["proceso"])
        # what was recorded has ended, so half a frame or a short phrase is a failure
        return stage, self.pcm_new(capture, phase, final=True)

    # The server goes away. The reader waits for another, without repeating the cut.
    def lose_server(self, phase: int) -> None:
        self.halt(self.administrator)
        self.halt(self.server)
        # observing loss must recover P, invalidate both queues and not build yet.
        loss = self.wait_until_ready(lambda: d if (d := self.poll())["resets"] == phase else False)
        require(loss["estado"] == "Esperando", "the loss did not park the processor")
        time.sleep(self.remaining(0.26))
        absent = self.poll()
        require(
            absent["estado"] == "Esperando"
            and absent["error"] != "ninguno"
            and absent["resets"] == phase,
            "the failure without a server lost the processor or repeated the cut",
        )

    def execute(self) -> None:
        immediate = self.start_without_server()
        if self.exhaust:
            self.give_up(immediate)
            return
        stages, pictures = [], []
        for phase in (1, 2, 3):
            stage, heard = self.run_phase(phase)
            stages.append(stage)
            pictures.append(heard)
            if phase < 3:
                self.lose_server(phase)
        close_out = self.order("cerrar")
        m = re.fullmatch(
            r"cerrada resets 2 callbacks (\d+) voz (\d+) sonidos (\d+) silencios (\d+) "
            r"descartadas (\d+) error_dsp 0 destrucciones 1",
            close_out,
        )
        require(
            m is not None and all(int(m[i]) > 0 for i in (1, 2, 3, 5)),
            "close without signal, discard or identity",
        )
        self.child.wait(timeout=self.remaining())
        require(self.child.returncode == 0, "rust did not close well")
        self.processes.remove(self.child)
        require(len(set(self.servers)) == 4, "there were not three different new servers")
        self.destination.joinpath("resultado.json").write_text(
            json.dumps(
                {
                    "etapas": stages,
                    "cuadros": pictures,
                    "servidores": self.servers,
                    "protocolo": self.records,
                }
            )
        )
        print(
            "recovery checked: no server at first and two restarts, same producers, no old pcm",
            flush=True,
        )


if __name__ == "__main__":
    # reuses the isolation validation, exclusive destination, signals and the launcher's cleanup.
    tracking.Trial = TrialRecovery
    tracking.main()
