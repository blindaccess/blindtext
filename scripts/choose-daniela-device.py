"""Measure Daniela on each device of this machine and keep the fastest one.

With --if-changed it only measures when the voice, the machine, a driver or the
runtime changed since the last time.
"""

import argparse
import contextlib
import fcntl
import math
import os
import subprocess
import sys
import tempfile
import tomllib
from collections.abc import Iterator
from pathlib import Path

from openvino_devices import PREFERENCES
from piper_profile_metadata import VOICE_NAME, production_metadata

TOOLS = Path(__file__).resolve().parent
PLUGIN = "openvino/libonnxruntime_providers_openvino_plugin.so"
REPETITIONS = 4
MAX_RTF_PPM = 800_000
# The target for the first audio while navigating, from docs/arquitectura.md.
NAVIGATION_LIMIT_US = 60_000


# Accept an XDG folder only if it is absolute, as the reader does.
def user_folder(variable, default):
    folder = Path(os.environ.get(variable, ""))
    return folder if folder.is_absolute() else Path.home() / default


# Locate the installed voice, runtime and optional plugin.
def installation(benchmark):
    library = Path.home() / ".local/lib/blindtext"
    plugin = library / PLUGIN
    return argparse.Namespace(
        benchmark_executable=benchmark,
        runtime=library / "libonnxruntime.so",
        voice_directory=user_folder("XDG_DATA_HOME", ".local/share") / "blindtext/voces" / VOICE_NAME,
        openvino=plugin if plugin.is_file() else None,
        repetitions=REPETITIONS,
    )


# Measure every device; the exit status says whether one of them is fast enough.
def measure(args, output):
    command = [
        sys.executable, "-E", "-B", str(TOOLS / "measure-piper-profile.py"),
        "--benchmark-executable", str(args.benchmark_executable), "--runtime", str(args.runtime),
        "--voice-directory", str(args.voice_directory), "--output", str(output),
        "--repetitions", str(REPETITIONS), "--max-rtf-ppm", str(MAX_RTF_PPM),
    ]
    if args.openvino is not None:
        command += ["--openvino", str(args.openvino)]
    return subprocess.run(command, check=False).returncode


# Replace a file completely or not at all.
def publish(source, destination):
    # a name of its own, which nobody else has nor can link to another file
    with tempfile.NamedTemporaryFile(
        dir=destination.parent, prefix=f"{destination.name}.", delete=False
    ) as copy:
        temporary = Path(copy.name)
        try:
            copy.write(source.read_bytes())
            copy.close()
            temporary.replace(destination)
        except BaseException:
            temporary.unlink(missing_ok=True)
            raise


def read_profile(path):
    return tomllib.loads(path.read_text(encoding="utf-8"))


# Save the winner's device and, if asked, who speaks while navigating.
def save_preferences(profile, blindtext, choose_voice):
    winner = next(row for row in profile["candidates"] if row["id"] == profile["winner"])
    device = winner["id"] if winner["id"] in PREFERENCES else "cpu"
    slow = winner["navigation_p99_us"] > NAVIGATION_LIMIT_US
    changes = [("daniela-device", device)]
    if choose_voice:
        changes.append(("voz", "mixta" if slow else "daniela"))
    for name, value in changes:
        subprocess.run([str(blindtext), "config", "set", name, value], stdout=subprocess.DEVNULL, check=True)
    print(f"Daniela va a usar {device} desde el próximo arranque del lector. En 99 de cada 100 "
          f"frases empieza a hablar en {math.ceil(winner['navigation_p99_us'] / 1000)} ms o menos.")
    if choose_voice and slow:
        print("Acá Daniela es más lenta: eSpeak habla mientras navegás y Daniela lee.")
        print("Para escucharla en todo: blindtext config poner voz daniela")


# Tell that Daniela stays as she was.
def without_winner():
    print("Ningún dispositivo llega a la velocidad que Daniela necesita.")
    return 1


# Only one process at a time checks, measures and publishes: the installer and the start of a
# session may come together, and each one would leave its mark beside the profile of the other.
@contextlib.contextmanager
def alone(state: Path) -> Iterator[None]:
    state.mkdir(parents=True, exist_ok=True)
    flags = os.O_RDWR | os.O_CREAT | os.O_CLOEXEC | os.O_NOFOLLOW
    with os.fdopen(os.open(state / "measurement.lock", flags, 0o600), "wb") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print("Hay otra medición de Daniela en marcha. Espero a que termine.", flush=True)
            fcntl.flock(lock, fcntl.LOCK_EX)
        yield


# Measure again only if it is needed, and keep the previous profile after a failure. The mark of
# what was measured goes last, so that anything that fails before is tried again next time.
def choose(options):
    args = installation(options.benchmark)
    state = user_folder("XDG_STATE_HOME", ".local/state") / "blindtext/voices" / VOICE_NAME
    with alone(state):
        return choose_alone(options, args, state)


def choose_alone(options: argparse.Namespace, args: argparse.Namespace, state: Path) -> int:
    profile, measured = state / "hardware_profile.toml", state / "measured.toml"
    unchanged = measured.is_file() and measured.read_text(encoding="utf-8") == production_metadata(args)
    if options.if_changed and unchanged:
        if not options.choose_voice:
            print("No cambió nada desde la última medición.")
            return 0
        if not profile.is_file():
            return without_winner()
        save_preferences(read_profile(profile), options.blindtext, True)
        return 0
    with tempfile.TemporaryDirectory(prefix="measurement.", dir=state) as run:
        results = Path(run) / "results"
        print("Mido a Daniela. Tarda unos dos minutos por dispositivo.", flush=True)
        status = measure(args, results)
        if status not in (0, 1):
            raise ValueError("La medición no pudo terminar.")
        if (results / "measured.toml").read_text(encoding="utf-8") != production_metadata(args):
            raise ValueError("La voz, sus bibliotecas o el equipo cambiaron durante la medición.")
        # the mark of the last measurement never describes the profile of another one
        measured.unlink(missing_ok=True)
        if status == 0:
            publish(results / "hardware_profile.toml", profile)
            save_preferences(read_profile(profile), options.blindtext, options.choose_voice)
        else:
            # a profile without a mark, or a mark without a profile, never gives an old winner
            profile.unlink(missing_ok=True)
        publish(results / "measured.toml", measured)
    return without_winner() if status == 1 else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--if-changed", action="store_true", help="measure only after a change")
    parser.add_argument("--choose-voice", action="store_true",
                        help="also choose whether Daniela speaks while navigating")
    parser.add_argument("--benchmark", type=Path, default=TOOLS / "piper_benchmark")
    parser.add_argument("--blindtext", type=Path, default=Path.home() / ".local/bin/blindtext")
    try:
        return choose(parser.parse_args())
    except (OSError, ValueError, KeyError, StopIteration, subprocess.SubprocessError) as error:
        parser.exit(2, f"{error}\n")


if __name__ == "__main__":
    raise SystemExit(main())
