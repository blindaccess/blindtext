"""Test the profile acquisition command with a synthetic executable."""

import hashlib
import itertools
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import tomllib
import unittest
from dataclasses import dataclass
from pathlib import Path
from typing import Any
from unittest.mock import patch

from hardware_profile import load_hardware_metadata
from lib.script_tests import with_deadline
from piper_profile_metadata import measurement_turn

SCRIPT = Path(__file__).with_name("measure-piper-profile.py")
METADATA = """\
voice = "es_AR-daniela-high"
model = "test-model"
machine = "test-machine"
benchmark = "test-benchmark"
[[candidates]]
id = "cpu-one"
device = "cpu"
driver = "native"
runtime = "test-runtime"
threads = 1
[[candidates]]
id = "cpu-two"
device = "cpu"
driver = "native"
runtime = "test-runtime"
threads = 2
"""
# The preferences that a fast processor leaves after an installation.
INSTALLED = "config set voice daniela\nconfig set daniela-device cpu\nconfig set voz daniela\n"
BENCHMARK = """\
import os
import sys

assert os.environ["ORT_DISABLE_TELEMETRY"] == "1"
runtime, config, encoder, decoder, repetitions, option, profile, *options = sys.argv[1:]
assert config.endswith("es_AR-daniela-high.onnx.json")
assert encoder.endswith("es_AR-daniela-high.encoder.onnx")
assert decoder.endswith("es_AR-daniela-high.decoder.onnx")
assert option == "--profile"
threads, ceiling, margin, duration = map(int, profile.split(","))
assert (ceiling, margin, duration) == (128, 13, 100)
assert options in ([], ["--rest-seconds", "10"])
idle = bool(options)
if MODE == "fail" and idle and threads == 2:
    sys.exit(33)
if MODE == "changed" and idle:
    with open(runtime, "a") as stream:
        stream.write("changed")
print("perfil,repeticion,fonemas,frecuencia_hz,muestras,primer_pcm_ns,hueco_ns,total_ns" +
      (",reposo_ns" if idle else ""))
for repetition in range(1, int(repetitions) + (MODE != "short")):
    for profile in ("corto", "medio", "largo"):
        pcm = 100000 // threads
        print(f"{profile},{repetition},5,1000,1000,{pcm},0,333333333" +
              (",10000000000" if idle else ""))
"""


@dataclass(frozen=True)
class Installation:
    """A voice that is installed, with the files that it left and the commands that change them."""

    package: Path
    environment: dict[str, str]
    account: Path
    binary: Path
    configuration: Path
    voice: Path
    runtime: Path
    profile: Path
    files: list[Path]
    original: dict[Path, bytes]
    install: list[str]
    activation: list[str]


# Exercise the real collector and summarizer through their CLI entry points.
class ProfileMeasurementTests(unittest.TestCase):
    # Keep every simulated run in a disposable directory.
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.metadata = self.directory / "metadata.toml"
        self.metadata.write_text(METADATA, encoding="utf-8")
        self.executable = self.directory / "benchmark"
        self.output = self.directory / "run"
        self.runtime = self.directory / "runtime"
        self.runtime.write_bytes(b"runtime")
        self.voice = self.directory / "voice"
        (self.voice / "transmision").mkdir(parents=True)
        for name in (
            "es_AR-daniela-high.onnx.json",
            "transmision/es_AR-daniela-high.encoder.onnx",
            "transmision/es_AR-daniela-high.decoder.onnx",
        ):
            (self.voice / name).write_bytes(name.encode())

    # Supply a controllable stand-in for the native model executable.
    def measure(
        self, mode: str = "good", threshold: int = 800_000, automatic: bool = False
    ) -> subprocess.CompletedProcess[str]:
        self.write_benchmark(mode)
        arguments = [
            sys.executable,
            "-B",
            str(SCRIPT),
            "--benchmark-executable",
            str(self.executable),
            "--runtime",
            str(self.runtime),
            "--voice-directory",
            str(self.voice),
            "--output",
            str(self.output),
            "--repetitions",
            "2",
            "--max-rtf-ppm",
            str(threshold),
        ]
        if not automatic:
            arguments.extend(["--profile-metadata", str(self.metadata)])
        return subprocess.run(arguments, capture_output=True, text=True, check=False)

    # Make the stand-in executable usable by both the collector and the package.
    def write_benchmark(self, mode: str) -> None:
        self.executable.write_text(
            f"#!{sys.executable}\nMODE = {mode!r}\n{BENCHMARK}", encoding="utf-8"
        )
        self.executable.chmod(0o700)

    # A complete comparison retains the four recordings and the winning profile.
    def test_collects_two_cpu_candidates(self) -> None:
        result = self.measure()
        self.assertEqual(result.returncode, 0, result.stderr)
        profile_path = self.output / "hardware_profile.toml"
        profile = tomllib.loads(profile_path.read_text(encoding="utf-8"))
        self.assertEqual(profile["winner"], "cpu-two")
        self.assertEqual(profile["candidates"][1]["samples_per_state"], 6)
        comparison = json.loads((self.output / "comparison.json").read_text())
        self.assertEqual(comparison["winner"], profile["winner"])
        self.assertEqual(
            comparison["candidates"][1]["idle_p99_us"], profile["candidates"][1]["idle_p99_us"]
        )
        self.assertEqual(len(list(self.output.glob("*.csv"))), 4)
        self.assertEqual(len(list(self.output.glob("*.log"))), 4)
        self.assertEqual((self.output / "metadata.toml").read_text(), METADATA)
        self.assertEqual(self.measure().returncode, 2)
        self.assertEqual(tomllib.loads(profile_path.read_text()), profile)

    # Do not publish a profile when the final candidate fails to finish.
    def test_failed_candidate_keeps_recordings(self) -> None:
        result = self.measure(mode="fail")
        self.assertEqual(result.returncode, 2)
        self.assertFalse((self.output / "hardware_profile.toml").exists())
        self.assertFalse((self.output / "comparison.json").exists())
        self.assertTrue((self.output / "0-idle.csv").is_file())

    # Reject even a complete prefix if a requested repetition is missing.
    def test_short_series_is_rejected(self) -> None:
        result = self.measure(mode="short")
        self.assertEqual(result.returncode, 2)
        self.assertIn("unexpected number of repetitions", result.stderr)
        self.assertFalse((self.output / "hardware_profile.toml").exists())

    # Ineligible CPUs preserve the measurements without a selectable profile.
    def test_no_cpu_meets_threshold(self) -> None:
        self.assertEqual(self.measure(threshold=300_000).returncode, 1)
        self.assertFalse((self.output / "hardware_profile.toml").exists())
        comparison = json.loads((self.output / "comparison.json").read_text())
        self.assertIsNone(comparison["winner"])
        self.assertEqual(comparison["max_rtf_ppm"], 300_000)
        self.assertTrue(all(row["rtf_ppm"] > 300_000 for row in comparison["candidates"]))
        self.assertEqual(len(list(self.output.glob("*.csv"))), 4)

    # Prevent falsely identifying CPU measurements as an accelerator run.
    def test_rejects_unsupported_device(self) -> None:
        self.metadata.write_text(
            METADATA.replace('device = "cpu"', 'device = "npu"'), encoding="utf-8"
        )
        result = self.measure()
        self.assertEqual(result.returncode, 2)
        self.assertFalse(list(self.output.glob("*.csv")))

    # The name says what is run, so a profile cannot give its figures to another device.
    def test_a_reserved_name_has_its_own_device(self) -> None:
        for name, device, is_right in (
            ("openvino-cpu", "cpu", True),
            ("openvino-cpu", "integrated-gpu", False),
            ("openvino-gpu", "integrated-gpu", True),
            ("openvino-gpu", "discrete-gpu", True),
            ("openvino-gpu", "cpu", False),
            ("openvino-npu", "npu", True),
            ("openvino-npu", "cpu", False),
        ):
            row = tomllib.loads(METADATA)["candidates"][0]
            text = METADATA.replace(f'id = "{row["id"]}"', f'id = "{name}"')
            text = text.replace(f'device = "{row["device"]}"', f'device = "{device}"')
            self.metadata.write_text(text, encoding="utf-8")
            with self.subTest(name=name, device=device):
                if is_right:
                    self.assertIn(name, load_hardware_metadata(self.metadata)[1])
                else:
                    with self.assertRaises(ValueError):
                        load_hardware_metadata(self.metadata)

    # The installer measures only the default production thread count.
    def test_automatic_metadata_identifies_files(self) -> None:
        result = self.measure(automatic=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        profile = tomllib.loads((self.output / "hardware_profile.toml").read_text())
        self.assertEqual(profile["voice"], "es_AR-daniela-high")
        self.assertEqual(profile["winner"], "cpu")
        self.assertEqual(profile["candidates"][0]["threads"], 2)
        self.assertEqual(len(profile["model"]), 64)
        self.assertEqual(len(profile["candidates"][0]["runtime"]), 64)
        self.assertNotIn(str(self.directory), str(profile))

    # If a model or runtime changes during measurement the profile is invalid.
    def test_automatic_metadata_rejects_changed_runtime(self) -> None:
        result = self.measure(mode="changed", automatic=True)
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("cambiaron durante la medición", result.stderr)
        self.assertFalse((self.output / "hardware_profile.toml").exists())

    # Explicit labels still require the executable, runtime and models to stay stable.
    def test_explicit_metadata_rejects_changed_runtime(self) -> None:
        result = self.measure(mode="changed")
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("cambiaron durante la medición", result.stderr)
        self.assertFalse((self.output / "hardware_profile.toml").exists())
        self.assertEqual((self.output / "metadata.toml").read_text(), METADATA)

    # Stage the portable archive using an already built fixture executable.
    # What packaging needs, except the voice and the benchmark.
    def prepare_packaging(self) -> None:
        if sys.platform != "linux":
            self.skipTest("a package is published with the lock and the renames of Linux")
        self.write_benchmark("good")
        runtime_directory = self.directory / "ort"
        runtime_directory.mkdir()
        for name in ("libonnxruntime.so.1.31.1", "LICENSE", "ThirdPartyNotices.txt"):
            (runtime_directory / name).write_bytes(name.encode())
        uname = self.directory / "tools/uname"
        uname.parent.mkdir()
        uname.write_text(
            "#!/bin/sh\ncase $1 in -s) echo Linux ;; -m) echo x86_64 ;; *) exit 1 ;; esac\n",
            encoding="utf-8",
        )
        uname.chmod(0o700)

    def package(self, benchmark: Path, decoder: Path) -> subprocess.CompletedProcess[str]:
        tools = self.directory / "tools"
        options = {
            "--ort": self.directory / "ort",
            "--voz": self.voice,
            "--salida": self.output,
            "--benchmark-binary": benchmark,
            "--flat-decoder": decoder,
        }
        arguments = [str(part) for pair in options.items() for part in pair]
        return subprocess.run(
            ["sh", str(SCRIPT.with_name("package-daniela.sh")), *arguments],
            env={
                **os.environ,
                "PATH": f"{tools}:{os.environ['PATH']}",
                "benchmark_scratch": str(tools),
            },
            capture_output=True,
            text=True,
            check=False,
            timeout=30,
        )

    def stage_package(self) -> Path:
        self.prepare_packaging()
        decoder = self.voice / "transmision/es_AR-daniela-high.decoder.onnx"
        result = self.package(self.executable, decoder)
        self.assertEqual(result.returncode, 0, result.stderr)
        # A folder of the environment is never taken for the one of the script.
        self.assertTrue((self.directory / "tools/uname").exists())
        return self.output / "blindtext-daniela-es_AR-high-debian13-x86_64"

    # A pipe that nobody writes to would leave the packaging waiting, with half a package.
    def test_only_files_are_packaged(self) -> None:
        package = self.stage_package()
        before = {path: path.stat().st_mtime_ns for path in package.rglob("*")}
        pipe = self.directory / "pipe"
        os.mkfifo(pipe, 0o700)
        decoder = self.voice / "transmision/es_AR-daniela-high.decoder.onnx"
        for sources in ((pipe, decoder), (self.executable, pipe)):
            with self.subTest(sources=sources):
                self.assertEqual(self.package(*sources).returncode, 1)
                after = {path: path.stat().st_mtime_ns for path in package.rglob("*")}
                self.assertEqual(after, before)

    # Exercise the archived scripts rather than importing the repository copies.
    def test_package_contains_the_measurement_workflow(self) -> None:
        package = self.stage_package()
        result = subprocess.run(
            [
                sys.executable,
                "-E",
                "-B",
                str(package / "benchmark/measure-piper-profile.py"),
                "--benchmark-executable",
                str(package / "benchmark/piper_benchmark"),
                "--runtime",
                str(package / "onnxruntime/libonnxruntime.so.1.31.1"),
                "--voice-directory",
                str(package / "voz"),
                "--output",
                str(self.directory / "packaged-run"),
                "--repetitions",
                "4",
                "--max-rtf-ppm",
                "800000",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        profile = tomllib.loads((self.directory / "packaged-run/hardware_profile.toml").read_text())
        self.assertEqual(profile["candidates"][0]["samples_per_state"], 12)
        self.assertTrue((package / "LICENCIA-DANIELA.txt").is_file())
        self.assertTrue((package / "onnxruntime/LICENSE").is_file())

    # Provide a disposable account and a mock service manager.
    def installer_environment(self) -> dict[str, Any]:
        account = self.directory / "account"
        binary = account / ".local/bin/blindtext"
        binary.parent.mkdir(parents=True)
        binary.write_text(
            '#!/bin/sh\nprintf "%s\\n" "$*" >> "$HOME/config-calls"\n', encoding="utf-8"
        )
        binary.chmod(0o700)
        tools = self.directory / "tools"
        systemctl = tools / "systemctl"
        systemctl.write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
        systemctl.chmod(0o700)
        return {
            **os.environ,
            "HOME": str(account),
            "XDG_CONFIG_HOME": str(account / ".config"),
            "XDG_DATA_HOME": str(account / "data"),
            "XDG_STATE_HOME": str(account / "state"),
            "PATH": f"{tools}:{os.environ['PATH']}",
        }

    # Verify the installed files across activation and measurement failures.
    # Install once in an account of its own, and note everything that it left.
    def install_first(self) -> Installation:
        package = self.stage_package()
        environment = self.installer_environment()
        account = Path(environment["HOME"])
        binary = account / ".local/bin/blindtext"
        install_command = ["sh", str(package / "instalar.sh")]
        result = subprocess.run(
            install_command, env=environment, capture_output=True, text=True, check=False
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        configuration = account / "config-calls"
        self.assertEqual(configuration.read_text(), INSTALLED)
        installed_voice = account / "data/blindtext/voces/es_AR-daniela-high"
        installed_runtime = account / ".local/lib/blindtext/libonnxruntime.so"
        installed_profile = (
            account / "state/blindtext/voices/es_AR-daniela-high/hardware_profile.toml"
        )
        measured = installed_profile.with_name("measured.toml")
        unit = account / ".config/systemd/user/blindtext-voice-check.service"
        installed_files = [
            installed_runtime,
            installed_profile,
            measured,
            unit,
            *(
                path
                for folder in (installed_voice, installed_runtime.with_name("daniela"))
                for path in folder.rglob("*")
                if path.is_file()
            ),
        ]
        self.assertIn("piper_benchmark", {path.name for path in installed_files})
        original_files = {path: path.read_bytes() for path in installed_files}
        # each file is noted with its sum, except the profile, which changes with each measurement
        record = (account / ".config/blindtext/daniela-files").read_text().splitlines()
        noted = {Path(line[66:]): line[:64] for line in record}
        self.assertEqual(set(noted), set(installed_files) - {installed_profile, measured})
        for path, digest in noted.items():
            self.assertEqual(hashlib.sha256(original_files[path]).hexdigest(), digest)

        activation_command = [
            sys.executable,
            "-Es",
            "-B",
            str(package / "benchmark/install-voice-files.py"),
            str(package),
            str(installed_runtime.parent),
            str(installed_voice),
            str(installed_profile.parent),
            str(installed_profile),
            str(account / ".config/systemd/user"),
            str(binary),
        ]
        return Installation(
            package=package,
            environment=environment,
            account=account,
            binary=binary,
            configuration=configuration,
            voice=installed_voice,
            runtime=installed_runtime,
            profile=installed_profile,
            files=installed_files,
            original=original_files,
            install=install_command,
            activation=activation_command,
        )

    # The installer waits while the check of the session measures.
    def check_waiting(self, home: Installation) -> None:
        with measurement_turn(home.profile.parent):
            waiting = subprocess.Popen(
                home.activation, env=home.environment, stdout=subprocess.PIPE, text=True
            )
            self.addCleanup(waiting.wait)
            self.addCleanup(waiting.kill)
            self.assertIn("Espero a que termine", waiting.stdout.readline())
            self.assertIsNone(waiting.poll())
        waiting.communicate(timeout=30)
        self.assertEqual(waiting.returncode, 0)
        home.configuration.write_text(INSTALLED)

    # What the user changed is kept beside the new one, also what was there before Daniela.
    def check_own_files(self, home: Installation) -> None:
        card = home.voice / "es_AR-daniela-high.onnx.json"
        for own in (card, home.runtime):
            own.write_bytes(b"mine")
        result = subprocess.run(
            home.activation, env=home.environment, capture_output=True, text=True, check=False
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual({path: path.read_bytes() for path in home.files}, home.original)
        copies = [*home.account.rglob("*.propio.*")]
        self.assertEqual([path.read_bytes() for path in copies], [b"mine"] * 2)
        for path in copies:
            self.assertIn(str(path), result.stdout)
            path.unlink()
        home.configuration.write_text(INSTALLED)
        self.check_unrecorded_files(home.package, home.activation, home.environment, home.original)
        self.check_older_files(home)
        home.configuration.write_text(INSTALLED)

        self.check_record_pipes(home.account, home.activation, home.environment, home.original)
        home.configuration.write_text(INSTALLED)

    # An input that changed after measurement must never reach the installed paths.
    def check_changed_inputs(self, home: Installation) -> None:
        home.binary.write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
        package_runtime = home.package / "onnxruntime/libonnxruntime.so.1.31.1"
        for path in (home.package / "voz/es_AR-daniela-high.onnx.json", package_runtime):
            previous_bytes = path.read_bytes()
            path.write_bytes(b"replacement")
            result = subprocess.run(
                home.activation, env=home.environment, capture_output=True, text=True, check=False
            )
            self.assertEqual(result.returncode, 1, result.stderr)
            self.assertIn("cambiaron después de medir", result.stderr)
            self.assertEqual({path: path.read_bytes() for path in home.files}, home.original)
            self.assertFalse(list(home.account.rglob(".daniela-stage-*")))
            path.write_bytes(previous_bytes)

    # A failed preference write must restore all files, including the runtime.
    def check_failed_preference(self, home: Installation) -> Path:
        self.write_benchmark("retry")
        (home.package / "benchmark/piper_benchmark").write_bytes(self.executable.read_bytes())
        package_runtime = home.package / "onnxruntime/libonnxruntime.so.1.31.1"
        for path in [*list((home.package / "voz").rglob("*.onnx*")), package_runtime]:
            path.write_bytes(b"replacement")
        results = "state/**/measurement.*/results/hardware_profile.toml"
        measured_before = set(home.account.glob(results))
        result = subprocess.run(
            home.install, env=home.environment, capture_output=True, text=True, check=False
        )
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("returned non-zero exit status", result.stderr)
        # the one of this run: dates may tie
        [profile] = set(home.account.glob(results)) - measured_before
        self.assertEqual({path: path.read_bytes() for path in home.files}, home.original)
        self.assertFalse(list(home.account.rglob(".daniela-stage-*")))
        return profile

    # One file that cannot go back does not stop the others, and its only copy stays.
    def check_stuck_file(self, home: Installation, profile: Path) -> None:
        stuck = home.voice / "es_AR-daniela-high.onnx.json"
        failing = home.package / "benchmark/failing.py"
        failing.write_text(
            f"""import pathlib, runpy, sys
replace = pathlib.Path.replace
def refuse(self, target):
    if self.name == "old" and str(target) == {str(stuck)!r}:
        raise OSError("stuck")
    return replace(self, target)
pathlib.Path.replace = refuse
sys.argv = sys.argv[1:]
sys.path.insert(0, str(pathlib.Path(sys.argv[0]).parent))
runpy.run_path(sys.argv[0], run_name="__main__")
""",
            encoding="utf-8",
        )
        # the last measurement is the one of these files; its preference cannot be written
        command = [*home.activation[:3], str(failing), *home.activation[3:]]
        command[command.index(str(home.profile))] = str(profile)
        failing_run = subprocess.run(
            command, env=home.environment, capture_output=True, text=True, check=False
        )
        self.assertEqual(failing_run.returncode, 1, failing_run.stderr)
        self.assertIn("quedó en", failing_run.stderr)
        [copy] = home.account.rglob(".daniela-stage-*/old")
        self.assertIn(str(copy), failing_run.stderr)
        self.assertEqual(copy.read_bytes(), home.original[stuck])
        copy.replace(stuck)
        shutil.rmtree(copy.parent)
        failing.unlink()
        self.assertEqual({path: path.read_bytes() for path in home.files}, home.original)

    # A non-file destination must fail before any installed files are replaced.
    def check_folder_in_place(self, home: Installation) -> None:
        home.profile.unlink()
        home.profile.mkdir()
        result = subprocess.run(
            home.install, env=home.environment, capture_output=True, text=True, check=False
        )
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("Se esperaba un archivo común", result.stderr)
        self.assertTrue(home.profile.is_dir())
        home.profile.rmdir()
        home.profile.write_bytes(home.original[home.profile])
        self.assertEqual({path: path.read_bytes() for path in home.files}, home.original)
        self.assertFalse(list(home.account.rglob(".daniela-stage-*")))

    # A failed benchmark must preserve the existing voice and profile.
    def check_failed_benchmark(self, home: Installation) -> None:
        self.write_benchmark("fail")
        (home.package / "benchmark/piper_benchmark").write_bytes(self.executable.read_bytes())
        result = subprocess.run(
            home.install, env=home.environment, capture_output=True, text=True, check=False
        )
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("Tu voz de ahora sigue funcionando", result.stdout)
        self.assertEqual(home.configuration.read_text(), INSTALLED)
        self.assertEqual({path: path.read_bytes() for path in home.files}, home.original)

    # Each failure leaves the voice and its files as they were.
    @with_deadline(120)
    def test_installer_preserves_previous_installation_on_failure(self) -> None:
        home = self.install_first()
        self.check_waiting(home)
        self.check_own_files(home)
        self.check_changed_inputs(home)
        profile = self.check_failed_preference(home)
        self.check_stuck_file(home, profile)
        self.check_folder_in_place(home)
        self.check_failed_benchmark(home)

    # Without a record only what some version published is of the installer, and the voice is chosen
    # when nothing else can fail.
    def check_unrecorded_files(
        self,
        package: Path,
        command: list[str],
        environment: dict[str, str],
        original_files: dict[Path, bytes],
    ) -> None:
        account = Path(environment["HOME"])
        changed = next(path for path in original_files if path.name == "hardware_profile.py")
        older = [
            f"{hashlib.sha256(data).hexdigest()}  {path.name}\n"
            for path, data in original_files.items()
        ]
        (package / "older-files").write_text("".join(older), encoding="utf-8")
        changed.write_bytes(b"mine")
        failing = package / "benchmark/full-disk.py"
        failing.write_text(
            """import pathlib, runpy, shutil, sys
def refuse(*_):
    raise OSError("no room")
shutil.copy2 = refuse
sys.argv = sys.argv[1:]
sys.path.insert(0, str(pathlib.Path(sys.argv[0]).parent))
runpy.run_path(sys.argv[0], run_name="__main__")
""",
            encoding="utf-8",
        )
        configuration = account / "config-calls"
        configuration.write_text("")
        for launcher, status in (([str(failing)], 1), ([], 0)):
            (account / ".config/blindtext/daniela-files").unlink(missing_ok=True)
            result = subprocess.run(
                [*command[:3], *launcher, *command[3:]],
                env=environment,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(result.returncode, status, result.stderr)
            copies = [path.read_bytes() for path in account.rglob("*.propio.*")]
            self.assertEqual(copies, [] if status else [b"mine"])
            self.assertEqual(changed.read_bytes() == b"mine", bool(status))
            chosen = configuration.read_text()
            self.assertEqual(chosen, "" if status else "config set voice daniela\n")
        failing.unlink()
        for path in account.rglob("*.propio.*"):
            path.unlink()
        self.assertEqual({path: path.read_bytes() for path in original_files}, original_files)

    # An update of a version without a record fails, and what comes back is still of the installer.
    def check_older_files(self, home: Installation) -> None:
        older, changed = (
            home.runtime.with_name("daniela") / name
            for name in ("sample_statistics.py", "hardware_profile.py")
        )
        older.write_bytes(b"of an older version")
        changed.write_bytes(b"mine")
        digest = hashlib.sha256(older.read_bytes()).hexdigest()
        (home.package / "older-files").write_text(f"{digest}  {older.name}\n", encoding="utf-8")
        record = home.account / ".config/blindtext/daniela-files"
        record.unlink()
        reader = home.binary.read_bytes()
        home.binary.write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
        result = subprocess.run(
            home.activation, env=home.environment, capture_output=True, text=True, check=False
        )
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(
            (older.read_bytes(), changed.read_bytes()), (b"of an older version", b"mine")
        )
        noted = record.read_text().splitlines()
        self.assertIn(f"{digest}  {older}", noted)
        self.assertNotIn(f"{hashlib.sha256(b'mine').hexdigest()}  {changed}", noted)
        home.binary.write_bytes(reader)
        for path in (older, changed):
            path.write_bytes(home.original[path])

    # A record that is a pipe is refused at once and frees the locks, and a draft of the user stays.
    def check_record_pipes(
        self,
        account: Path,
        command: list[str],
        environment: dict[str, str],
        original_files: dict[Path, bytes],
    ) -> None:
        records = account / ".config/blindtext"
        draft = records / "daniela-files.new"
        draft.write_text("mine")
        for name in ("daniela-files", "voice-files"):
            record = records / name
            kept = record.read_bytes() if record.exists() else None
            record.unlink(missing_ok=True)
            os.mkfifo(record)
            with self.subTest(record=name):
                result = subprocess.run(
                    command,
                    env=environment,
                    capture_output=True,
                    text=True,
                    check=False,
                    timeout=30,
                )
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn("No pude leer el registro", result.stderr)
                self.assertEqual(
                    {path: path.read_bytes() for path in original_files}, original_files
                )
            record.unlink()
            if kept is not None:
                record.write_bytes(kept)
        result = subprocess.run(
            command, env=environment, capture_output=True, text=True, check=False, timeout=30
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(draft.read_text(), "mine")
        draft.unlink()
        (account / "config-calls").write_text(INSTALLED)

    # The account of a test is whole, whatever the session that runs it has of its own.
    def test_the_installer_only_sees_its_account(self) -> None:
        outside = self.directory / "outside"
        unit = outside / "systemd/user/blindtext-voice-check.service"
        unit.parent.mkdir(parents=True)
        unit.write_text("mine")
        with patch.dict(os.environ, XDG_CONFIG_HOME=str(outside)):
            home = self.install_first()
        self.assertEqual(unit.read_text(), "mine")
        self.assertEqual([path for path in outside.rglob("*") if path.is_file()], [unit])
        self.check_interruptions(home)

    # Whoever closes the installer, right after any file took its place, leaves the files of before.
    def check_interruptions(self, home: Installation) -> None:
        home.runtime.write_bytes(b"mine")
        before = {path: path.read_bytes() for path in home.files}
        script = self.directory / "interrupted.py"
        script.write_text(
            """import os, pathlib, runpy, signal, sys
step, number = int(sys.argv.pop(1)), int(sys.argv.pop(1))
# a task in the background ignores this signal, and the programs that it starts do too
signal.signal(signal.SIGINT, signal.default_int_handler)
sys.argv.pop(0)
real, done = pathlib.Path.replace, []
def replace(self, target):
    result = real(self, target)
    if self.name == "new":
        done.append(target)
        if len(done) == step:
            os.kill(os.getpid(), number)
    return result
pathlib.Path.replace = replace
sys.path.insert(0, os.path.dirname(sys.argv[0]))
runpy.run_path(sys.argv[0], run_name="__main__")
""",
            encoding="utf-8",
        )
        activation = home.activation[home.activation.index("-B") + 1 :]
        for step, number in itertools.product((1, 2, 5), (signal.SIGINT, signal.SIGTERM)):
            with self.subTest(step=step, number=number):
                command = [sys.executable, "-B", str(script), str(step), str(int(number))]
                result = subprocess.run(
                    [*command, *activation], env=home.environment, capture_output=True, check=False
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual({path: path.read_bytes() for path in home.files}, before)
                self.assertEqual(home.configuration.read_text(), INSTALLED)
                self.assertEqual([*home.account.rglob("*.propio.*")], [])

    # An old active service cannot turn a failed restart into a success.
    def test_installer_reports_failed_restart(self) -> None:
        package = self.stage_package()
        environment = self.installer_environment()
        systemctl = self.directory / "tools/systemctl"
        systemctl.write_text(
            '#!/bin/sh\ncase "$*" in\n'
            '  "--user is-active --quiet blindtext") exit 0 ;;\n'
            '  "--user restart blindtext") exit 4 ;;\n'
            "  *) exit 2 ;;\nesac\n",
            encoding="utf-8",
        )
        result = subprocess.run(
            ["sh", str(package / "instalar.sh")],
            env=environment,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertNotIn("Listo.", result.stdout)
        # Without any voice the user is told how to get Orca back.
        for told in ("Vuelvo a eSpeak", "El lector no arrancó", "orca --replace"):
            self.assertIn(told, result.stdout)


if __name__ == "__main__":
    unittest.main()
