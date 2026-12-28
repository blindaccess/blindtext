"""Install a qualified Daniela voice and save its preference."""

import argparse
import fcntl
import hashlib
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

from piper_profile_metadata import (
    CPU_THREADS,
    VOICE_NAME,
    file_identity,
    machine_identity,
    measurement_turn,
)

VOICE_CHECK = "blindtext-voice-check.service"
# The sums of what was installed, which the uninstaller reads. The package of the reader reads it
# too, because it shares a library.
RECORD = Path(".config/blindtext/daniela-files")
# The profile changes with each measurement, so it has no sum.
MEASURED = ("hardware_profile.toml", "measured.toml")


# Keep a local copy of the old directory entry until activation succeeds.
class StagedFile(NamedTuple):
    destination: Path
    replacement: Path
    backup: Path | None


# Prepare each replacement next to its destination for an atomic rename.
def stage_file(
    cleanup: ExitStack, kept: set[Path], source: Path, destination: Path, file_mode: int
) -> StagedFile:
    destination.parent.mkdir(parents=True, exist_ok=True)
    directory = Path(mkdtemp(prefix=".daniela-stage-", dir=destination.parent))
    cleanup.callback(discard_stage, directory, kept)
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
def discard_stage(directory: Path, kept: set[Path]) -> None:
    if directory not in kept:
        shutil.rmtree(directory, ignore_errors=True)


# Restore the original directory entry or remove a newly installed file. One that cannot go back
# does not stop the others, and its copy stays. A full disk could not write a mark of that, so it is
# only remembered.
def restore_file(staged: StagedFile, kept: set[Path]) -> None:
    try:
        if staged.backup is None:
            staged.destination.unlink()
        else:
            staged.backup.replace(staged.destination)
    except OSError as error:
        if staged.backup is None:
            sys.stderr.write(f"No pude quitar {staged.destination}: {error}\n")
        else:
            kept.add(staged.backup.parent)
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


# Note the files before they have their place, so that an installation that is cut is known. What
# was noted before stays, because a file that this version no longer has may still be there.
def note_files(staged_files: list[StagedFile]) -> None:
    record = Path.home() / RECORD
    record.parent.mkdir(parents=True, exist_ok=True)
    lines = record.read_text(encoding="utf-8").splitlines() if record.exists() else []
    for staged in staged_files:
        if staged.destination.name not in MEASURED:
            with staged.replacement.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            lines.append(f"{digest}  {staged.destination}")
    copy = record.with_name(f"{record.name}.new")
    copy.write_text("".join(f"{line}\n" for line in dict.fromkeys(lines)), encoding="utf-8")
    copy.replace(record)


# Serialize installers and roll back published files if activation fails. The check of the session
# does not measure meanwhile, because it would leave its mark beside this profile.
def activate_voice(args: argparse.Namespace) -> None:
    kept: set[Path] = set()
    with (args.library / ".daniela-install.lock").open("a") as installation_lock:
        fcntl.flock(installation_lock, fcntl.LOCK_EX)
        turn = measurement_turn(args.state_directory)
        with turn, ExitStack() as cleanup, ExitStack() as rollback:
            staged_files = [stage_file(cleanup, kept, *files) for files in installation_files(args)]
            verify_qualified_files(staged_files)
            note_files(staged_files)
            for staged in staged_files:
                staged.replacement.replace(staged.destination)
                rollback.callback(restore_file, staged, kept)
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
