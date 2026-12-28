"""Install a qualified Daniela voice and save its preference."""

import argparse
import fcntl
import os
import shutil
import stat
import subprocess
import sys
import tomllib
from contextlib import ExitStack
from pathlib import Path
from tempfile import mkdtemp
from typing import NamedTuple

from piper_profile_metadata import CPU_THREADS, VOICE_NAME, file_identity, machine_identity

VOICE_CHECK = "blindtext-voice-check.service"
# The mark of a folder whose copy could not go back.
KEPT = "kept"


# Keep a local copy of the old directory entry until activation succeeds.
class StagedFile(NamedTuple):
    destination: Path
    replacement: Path
    backup: Path | None


# Prepare each replacement next to its destination for an atomic rename.
def stage_file(cleanup, source, destination, file_mode):
    destination.parent.mkdir(parents=True, exist_ok=True)
    directory = Path(mkdtemp(prefix=".daniela-stage-", dir=destination.parent))
    cleanup.callback(discard_stage, directory)
    replacement = directory / "new"
    shutil.copyfile(source, replacement)
    replacement.chmod(file_mode)
    try:
        destination_mode = destination.lstat().st_mode
    except FileNotFoundError:
        return StagedFile(destination, replacement, None)
    if not stat.S_ISREG(destination_mode):
        raise ValueError(f"Se esperaba un archivo común en {destination}")
    backup = directory / "old"
    os.link(destination, backup)
    return StagedFile(destination, replacement, backup)


# Remove the copies of a file, unless one of them is the only one that is left of it.
def discard_stage(directory: Path) -> None:
    if not (directory / KEPT).exists():
        shutil.rmtree(directory, ignore_errors=True)


# Restore the original directory entry or remove a newly installed file. One that cannot go back
# does not stop the others, and its copy stays.
def restore_file(staged):
    try:
        if staged.backup is None:
            staged.destination.unlink()
        else:
            staged.backup.replace(staged.destination)
    except OSError as error:
        if staged.backup is None:
            sys.stderr.write(f"No pude quitar {staged.destination}: {error}\n")
        else:
            (staged.backup.parent / KEPT).touch()
            sys.stderr.write(f"No pude devolver {staged.destination}: {error}\n"
                             f"El archivo de antes quedó en {staged.backup}\n")


# Use only the installed paths expected by the reader. The ones that are measured go first.
def installation_files(args):
    yield (args.package / "onnxruntime/libonnxruntime.so.1.31.1",
           args.library / "libonnxruntime.so", 0o644)
    for name in ("es_AR-daniela-high.onnx.json",
                 "transmision/es_AR-daniela-high.encoder.onnx",
                 "transmision/es_AR-daniela-high.decoder.onnx"):
        yield args.package / "voz" / name, args.voices / name, 0o644
    yield args.profile, args.state_directory / "hardware_profile.toml", 0o600
    yield args.profile.with_name("measured.toml"), args.state_directory / "measured.toml", 0o600
    # the measuring tools stay, so that a change of machine, driver or voice is measured again
    benchmark = args.package / "benchmark"
    for tool in sorted(benchmark.glob("*.py")):
        yield tool, args.library / "daniela" / tool.name, 0o644
    yield benchmark / "piper_benchmark", args.library / "daniela/piper_benchmark", 0o755
    yield benchmark / VOICE_CHECK, args.units / VOICE_CHECK, 0o644


# Verify that the bytes about to be activated are the ones measured.
def verify_qualified_files(staged_files):
    runtime, *models, profile = staged_files[:5]
    with profile.replacement.open("rb") as stream:
        measurement = tomllib.load(stream)
    if (measurement.get("version"), measurement.get("voice")) != (1, VOICE_NAME):
        raise ValueError("La medición no es de esta voz.")
    if measurement.get("machine") != machine_identity():
        raise ValueError("El equipo cambió después de medir la voz.")
    cpu_result = next(
        (row for row in measurement["candidates"] if row["id"] == measurement.get("winner")),
        {},
    )
    if (cpu_result.get("device"), cpu_result.get("threads")) != ("cpu", CPU_THREADS):
        raise ValueError("La medición no corresponde a los hilos que usa el lector.")
    if (measurement.get("model") != file_identity(file.replacement for file in models)
            or cpu_result.get("runtime") != file_identity((runtime.replacement,))):
        raise ValueError("La voz o ONNX Runtime cambiaron después de medir.")


# Serialize installers and roll back published files if activation fails.
def activate_voice(args):
    with (args.library / ".daniela-install.lock").open("a") as installation_lock:
        fcntl.flock(installation_lock, fcntl.LOCK_EX)
        with ExitStack() as cleanup, ExitStack() as rollback:
            staged_files = [stage_file(cleanup, *files) for files in installation_files(args)]
            verify_qualified_files(staged_files)
            for staged in staged_files:
                staged.replacement.replace(staged.destination)
                rollback.callback(restore_file, staged)
            subprocess.run([args.blindtext, "config", "poner", "voz", "daniela"],
                           stdout=subprocess.DEVNULL, check=True)
            rollback.pop_all()


# Resolve the package and user paths passed by the non-root installer.
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("package", "library", "voices", "state_directory", "profile", "units", "blindtext"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    try:
        args.library.mkdir(parents=True, exist_ok=True)
        activate_voice(args)
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
