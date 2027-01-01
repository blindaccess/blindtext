"""Test the choice of Daniela's device with a synthetic benchmark."""

import os
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

from lib.script_tests import with_deadline
from openvino_devices import openvino_devices
from piper_profile_metadata import measurement_turn

SCRIPTS = Path(__file__).resolve().parent
VOICE = "es_AR-daniela-high"
# Time to the first audio of each device, in nanoseconds; a missing one fails.
BENCHMARK = """\
import json, os, sys
options = sys.argv[1:]
device = options[options.index("--openvino") + 1] if "--openvino" in options else "native"
times = json.loads(os.environ["TIMES"])
with open(os.environ["RUNS"], "a") as runs:
    print(device, file=runs)
if device not in times:
    sys.exit(9)
idle = "--rest-seconds" in options
columns = "perfil,repeticion,fonemas,frecuencia_hz,muestras,primer_pcm_ns,hueco_ns,total_ns"
print(columns + (",reposo_ns" if idle else ""))
for repetition in range(1, int(options[4]) + 1):
    for profile in ("corto", "medio", "largo"):
        first = times[device] * (int(os.environ["LONG"]) if profile == "largo" else 1)
        row = f"{profile},{repetition},5,1000,1000,{first},0,{os.environ['TOTAL']}"
        print(row + (",10000000000" if idle else ""))
"""


class DeviceChoiceTests(unittest.TestCase):
    # Install fake files of the voice, the runtime and the plugin.
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.home = Path(temporary.name)
        library = self.home / ".local/lib/blindtext"
        voice = self.home / ".local/share/blindtext/voces" / VOICE
        self.plugin = library / "openvino/libonnxruntime_providers_openvino_plugin.so"
        self.model = voice / f"transmision/{VOICE}.decoder.onnx"
        for path in (
            library / "libonnxruntime.so",
            self.plugin,
            voice / f"{VOICE}.onnx.json",
            voice / f"transmision/{VOICE}.encoder.onnx",
            self.model,
        ):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(path.name)
        self.tools = self.home / "tools"
        self.tools.mkdir()
        for name in (
            "choose-daniela-device.py",
            "measure-piper-profile.py",
            "summarize-piper-benchmark.py",
            "hardware_profile.py",
            "piper_profile_metadata.py",
            "sample_statistics.py",
        ):
            shutil.copy(SCRIPTS / name, self.tools)
        # The devices are those of this folder, and not those of the machine that runs the tests.
        devices = (SCRIPTS / "openvino_devices.py").read_text()
        for real, fake in (("/sys", "sys"), ("/usr/lib/x86_64-linux-gnu", "drivers")):
            self.assertIn(f'"{real}', devices)
            devices = devices.replace(f'"{real}', f'"{self.home / fake}')
        (self.tools / "openvino_devices.py").write_text(devices)
        self.benchmark = self.executable("benchmark", f"#!{sys.executable}\n{BENCHMARK}")
        self.reader = self.executable(
            "blindtext", '#!/bin/sh\necho "$*" >> "$HOME/calls"\n[ ! -e "$HOME/broken" ]\n'
        )

    def executable(self, name: str, text: str) -> Path:
        path = self.home / name
        path.write_text(text)
        path.chmod(0o700)
        return path

    # Run the real command with the given times and return its new preferences.
    def choose(
        self,
        times: str,
        *options: str,
        status: int = 0,
        total: str = "333333333",
        long: str = "1",
        output: str = "printed",
    ) -> list[str] | list[Any]:
        for name in ("calls", "runs"):
            (self.home / name).unlink(missing_ok=True)
        environment = {
            key: value for key, value in os.environ.items() if not key.startswith("XDG_")
        }
        environment |= {
            "HOME": str(self.home),
            "TIMES": times,
            "TOTAL": total,
            "LONG": long,
            "RUNS": str(self.home / "runs"),
        }
        # a file, so that a test may look at it while the command goes on
        with (self.home / output).open("w") as printed:
            result = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    str(self.tools / "choose-daniela-device.py"),
                    "--benchmark",
                    str(self.benchmark),
                    "--blindtext",
                    str(self.reader),
                    *options,
                ],
                env=environment,
                stdout=printed,
                stderr=subprocess.PIPE,
                text=True,
                check=False,
            )
        self.assertEqual(result.returncode, status, result.stderr)
        self.printed = (self.home / output).read_text()
        calls = self.home / "calls"
        return calls.read_text().splitlines() if calls.exists() else []

    def ran(self) -> list[str] | list[Any]:
        runs = self.home / "runs"
        return runs.read_text().split() if runs.exists() else []

    # The lowest time wins, whichever device it is.
    def test_the_fastest_device_is_saved(self) -> None:
        self.assertEqual(
            self.choose('{"native": 9000000, "cpu": 5000000}'),
            ["config set daniela-device openvino-cpu"],
        )
        self.assertEqual(
            self.choose('{"native": 4000000, "cpu": 5000000}'), ["config set daniela-device cpu"]
        )

    # A device that fails does not prevent the choice.
    def test_a_failing_device_is_left_out(self) -> None:
        self.assertEqual(self.choose('{"native": 9000000}'), ["config set daniela-device cpu"])
        profile = self.home / ".local/state/blindtext/voices" / VOICE / "hardware_profile.toml"
        self.assertEqual(
            [row["id"] for row in tomllib.loads(profile.read_text())["candidates"]], ["cpu"]
        )
        self.choose('{"native": 9000000}', "--if-changed")
        self.assertEqual(self.ran(), [])

    # Only a change of the voice, the plugin or the runtime starts a new measurement.
    def test_it_measures_again_only_after_a_change(self) -> None:
        times = '{"native": 9000000, "cpu": 5000000}'
        self.choose(times, "--if-changed")
        self.assertEqual(self.ran(), ["native", "native", "cpu", "cpu"])
        self.assertEqual(self.choose(times, "--if-changed"), [])
        self.assertEqual(self.ran(), [])
        for changed in (self.model, self.plugin):
            changed.write_text("another version")
            self.assertEqual(len(self.choose(times, "--if-changed")), 1)
            self.assertEqual(len(self.ran()), 4)

    # A link with the name of a temporary file does not lead the profile to another file.
    def test_the_files_of_others_stay(self) -> None:
        state = self.home / ".local/state/blindtext/voices" / VOICE
        state.mkdir(parents=True)
        document = self.home / "document"
        document.write_text("mine")
        document.chmod(0o644)
        for name in ("measured.new", "hardware_profile.new"):
            (state / name).symlink_to(document)
        self.choose('{"native": 9000000}')
        self.assertEqual((document.read_text(), document.stat().st_mode & 0o777), ("mine", 0o644))
        self.assertEqual((state / "measured.toml").stat().st_mode & 0o777, 0o600)
        kinds = ("measured", "hardware_profile")
        names = {f"{kind}.{end}" for kind in kinds for end in ("new", "toml")}
        names.add("measurement.lock")
        self.assertEqual({path.name for path in state.iterdir()}, names)

    # A pipe in the place of the model ends the check instead of holding it.
    @with_deadline(30)
    def test_a_pipe_is_not_a_model(self) -> None:
        self.model.unlink()
        os.mkfifo(self.model)
        self.choose('{"native": 9000000}', status=2)

    # Two measurements at once: the mark always describes the profile that is beside it.
    @with_deadline(60)
    def test_two_measurements_do_not_mix(self) -> None:
        state = self.home / ".local/state/blindtext/voices" / VOICE
        waiting, go_on = self.home / "waiting", self.home / "go-on"
        self.executable(
            "blindtext",
            f'#!/bin/sh\n[ ! -e "{go_on}" ] || exit 0\n: >"{waiting}"\n'
            f'while [ ! -e "{go_on}" ]; do sleep 0.05; done\n',
        )
        old = self.model.read_text()
        times = '{"native": 9000000}', '{"cpu": 1000000, "native": 9000000}'
        with ThreadPoolExecutor() as pool:
            first = pool.submit(self.choose, times[0])
            while not waiting.exists():
                time.sleep(0.02)
            self.model.write_text("another version")
            second = pool.submit(self.choose, times[1], output="printed-second")
            try:
                # it says that somebody else is measuring, and then waits
                told, limit = self.home / "printed-second", time.monotonic() + 20
                while not (told.exists() and "Hay otra medición" in told.read_text()):
                    self.assertLess(time.monotonic(), limit, "the second one never waited")
                    self.assertFalse(second.done())
                    time.sleep(0.02)
                self.assertFalse(second.done())
            finally:
                go_on.touch()
            first.result()
            second.result()
        profile = tomllib.loads((state / "hardware_profile.toml").read_text())
        self.assertEqual(profile["winner"], "openvino-cpu")
        # the new version is measured, and the old one has to be measured again
        self.choose(times[1], "--if-changed")
        self.assertEqual(self.ran(), [])
        self.model.write_text(old)
        self.choose(times[0], "--if-changed")
        self.assertNotEqual(self.ran(), [])

    # The plugin that arrives while this process waits for its turn is measured too.
    @with_deadline(60)
    def test_the_installation_is_looked_at_in_its_turn(self) -> None:
        state = self.home / ".local/state/blindtext/voices" / VOICE
        plugin = self.plugin.read_text()
        self.plugin.unlink()
        times = '{"native": 9000000, "cpu": 1000000}'
        environment = {
            **os.environ,
            "HOME": str(self.home),
            "TIMES": times,
            "TOTAL": "333333333",
            "LONG": "1",
            "RUNS": str(self.home / "runs"),
        }
        for name in ("XDG_STATE_HOME", "XDG_DATA_HOME"):
            environment.pop(name, None)
        command = [
            sys.executable,
            "-B",
            str(self.tools / "choose-daniela-device.py"),
            "--benchmark",
            str(self.benchmark),
            "--blindtext",
            str(self.reader),
        ]
        with measurement_turn(state):
            chooser = subprocess.Popen(command, env=environment, stdout=subprocess.PIPE, text=True)
            self.addCleanup(chooser.wait)
            self.addCleanup(chooser.kill)
            # only a process that waits says it, and by now it may have looked at the installation
            self.assertIn("Espero a que termine", chooser.stdout.readline())
            self.plugin.write_text(plugin)
        chooser.communicate(timeout=30)
        saved = (self.home / "calls").read_text()
        self.assertEqual(saved, "config set daniela-device openvino-cpu\n")

    # Without a device that is fast enough the preferences stay as they were.
    def test_no_device_is_fast_enough(self) -> None:
        self.assertEqual(
            self.choose('{"native": 9000000, "cpu": 5000000}', status=1, total="900000000"), []
        )
        self.choose("{}", "--if-changed")
        self.assertEqual(self.ran(), [])

    # Add an Intel device to the fake system.
    def add_device(self, node: str, address: str | None, vendor: str = "0x8086") -> None:
        device = self.home / "sys/devices" / address
        device.mkdir(parents=True)
        (device / "vendor").write_text(vendor + "\n")
        (self.home / "sys/class" / node).mkdir(parents=True)
        (self.home / "sys/class" / node / "device").symlink_to(device)

    # Each device of the machine is measured once, also when it does not work.
    def test_every_device_of_the_machine_is_tried_once(self) -> None:
        times = '{"native": 9000000, "cpu": 5000000}'
        expected = ["native", "native", "cpu", "cpu"]
        for node, address, name in (
            (None, None, None),
            ("drm/renderD128", "0000:00:02.0", "gpu"),
            ("accel/accel0", "0000:00:0b.0", "npu"),
        ):
            if node:
                self.add_device(node, address)
                expected.append(name)
            self.assertEqual(
                self.choose(times, "--if-changed"), ["config set daniela-device openvino-cpu"]
            )
            self.assertEqual(self.ran(), expected)
            self.choose(times, "--if-changed")
            self.assertEqual(self.ran(), [])

    # A preference that could not be saved is tried again the next time.
    def test_a_failed_preference_is_tried_again(self) -> None:
        times = '{"native": 9000000, "cpu": 5000000}'
        (self.home / "broken").touch()
        self.choose(times, "--if-changed", status=2)
        (self.home / "broken").unlink()
        self.assertEqual(
            self.choose(times, "--if-changed"), ["config set daniela-device openvino-cpu"]
        )
        self.assertEqual(self.choose(times, "--if-changed"), [])

    # The mark of one voice never stands for the profile of another one that was measured later.
    def test_going_back_to_an_older_voice_measures_it_again(self) -> None:
        first, second = '{"native": 9000000, "cpu": 5000000}', '{"native": 5000000, "cpu": 9000000}'
        model = self.model.read_text()
        self.assertEqual(len(self.choose(first, "--if-changed")), 1)
        self.model.write_text("another version")
        (self.home / "broken").touch()
        self.choose(second, "--if-changed", status=2)
        (self.home / "broken").unlink()
        self.model.write_text(model)
        self.assertEqual(
            self.choose(first, "--if-changed"), ["config set daniela-device openvino-cpu"]
        )

    # When the last measurement had no winner, the one before it is not used either.
    def test_an_old_winner_is_not_used_again(self) -> None:
        both = ("--if-changed", "--choose-voice")
        slow = {"status": 1, "total": "900000000"}
        times = '{"native": 9000000, "cpu": 5000000}'
        self.assertEqual(self.choose(times, *both, **slow), [])
        self.assertEqual(self.choose(times, *both, status=1), [])
        self.model.write_text("another version")
        self.assertEqual(len(self.choose(times, *both)), 2)
        self.model.write_text("a slower version")
        self.assertEqual(self.choose(times, *both, **slow), [])
        for _ in range(2):
            self.assertEqual(self.choose(times, *both, status=1), [])
            self.assertEqual(self.ran(), [])

    # What is said agrees with the policy: 60.999 ms is more than 60.
    def test_the_time_is_rounded_up(self) -> None:
        calls = self.choose('{"native": 60999000}', "--choose-voice")
        self.assertIn("config set voz mixta", calls)
        self.assertIn("61 ms o menos", self.printed)

    # eSpeak navigates where the first audio of Daniela misses the target.
    def test_a_slow_first_audio_keeps_espeak_for_navigation(self) -> None:
        calls = self.choose('{"native": 90000000, "cpu": 95000000}', "--choose-voice")
        self.assertEqual(calls, ["config set daniela-device cpu", "config set voz mixta"])
        # With a faster device she navigates again.
        self.assertEqual(
            self.choose('{"native": 50000000, "cpu": 95000000}', "--choose-voice"),
            ["config set daniela-device cpu", "config set voz daniela"],
        )
        # A phrase of three sentences is read, so it does not decide who navigates.
        self.assertEqual(
            self.choose('{"native": 30000000}', "--choose-voice", long="3"),
            ["config set daniela-device cpu", "config set voz daniela"],
        )

    # Only Intel devices count, and the processor's own graphics are told apart.
    def test_devices_come_from_the_kernel(self) -> None:
        system = self.home / "sys"
        self.add_device("drm/renderD128", "0000:00:02.0")
        self.add_device("drm/renderD129", "0000:01:00.0", "0x10de")
        self.add_device("accel/accel0", "0000:00:0b.0")
        driver = self.home / "libze_intel_gpu.so.1.6"
        driver.touch()
        self.assertEqual(
            openvino_devices(system, (driver,)),
            [
                ("openvino-cpu", "cpu", "openvino-cpu-libze_intel_gpu.so.1.6"),
                ("openvino-gpu", "integrated-gpu", "openvino-gpu-libze_intel_gpu.so.1.6"),
                ("openvino-npu", "npu", "openvino-npu-libze_intel_gpu.so.1.6"),
            ],
        )
        self.assertEqual(
            openvino_devices(self.home / "none", ()), [("openvino-cpu", "cpu", "openvino-cpu")]
        )


if __name__ == "__main__":
    unittest.main()
