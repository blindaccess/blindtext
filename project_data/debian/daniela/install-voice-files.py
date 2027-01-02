"""Install a qualified Daniela voice and save its preference."""

import argparse
import fcntl
import os
import shutil
import signal
import stat
import subprocess
import sys
import tomllib
from collections.abc import Iterator
from contextlib import ExitStack
from pathlib import Path
from tempfile import mkdtemp, mkstemp
from types import FrameType
from typing import Any, NamedTuple

from piper_profile_metadata import (
    CPU_THREADS,
    VOICE_NAME,
    file_digest,
    file_identity,
    machine_identity,
    measurement_turn,
    read_record,
    record_files,
)

VOICE_CHECK = "blindtext-voice-check.service"
# The sums of what was installed, which the uninstaller reads. The package of the reader reads it
# too, because it shares a library.
RECORD = Path(".config/blindtext/daniela-files")
# What the package of the reader installed.
READER_RECORD = Path(".config/blindtext/voice-files")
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
# only remembered. A replacement that is still in its stage never took the place of anything.
def restore_file(staged: StagedFile, kept: set[Path]) -> None:
    if staged.replacement.exists():
        return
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
            sys.stderr.write(
                f"No pude devolver {staged.destination}: {error}\n"
                f"El archivo de antes quedó en {staged.backup}\n"
            )


# Use only the installed paths expected by the reader. The ones that are measured go first.
def installation_files(args: argparse.Namespace) -> Iterator[Any]:
    yield (
        args.package / "onnxruntime/libonnxruntime.so.1.31.1",
        args.library / "libonnxruntime.so",
        0o644,
    )
    for name in (
        "es_AR-daniela-high.onnx.json",
        "transmision/es_AR-daniela-high.encoder.onnx",
        "transmision/es_AR-daniela-high.decoder.onnx",
    ):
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
def verify_qualified_files(staged_files: list[StagedFile]) -> None:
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
    if measurement.get("model") != file_identity(
        file.replacement for file in models
    ) or cpu_result.get("runtime") != file_identity((runtime.replacement,)):
        raise ValueError("La voz o ONNX Runtime cambiaron después de medir.")


# Tell which files of before were not left by an installation, before the new ones are noted. The
# installations of Daniela from before left no record, and then only what some version published is
# theirs. These go to the record too, for the uninstaller to know them if they come back.
def foreign_files(
    package: Path, staged_files: list[StagedFile]
) -> tuple[list[StagedFile], list[StagedFile]]:
    noted: set[str] = set()
    older: set[str] = set()
    if not (Path.home() / RECORD).exists():
        older.update((package / "older-files").read_text(encoding="utf-8").splitlines())
    for record in (Path.home() / RECORD, Path.home() / READER_RECORD):
        noted.update(read_record(record))
    foreign, adopted = [], []
    for staged in staged_files:
        if staged.backup is None or staged.destination.name in MEASURED:
            continue
        digest = file_digest(staged.backup)
        if f"{digest}  {staged.destination}" in noted:
            continue
        is_older = f"{digest}  {staged.destination.name}" in older
        (adopted if is_older else foreign).append(staged)
    return foreign, adopted


# Leave the file of the user beside the one that took its place.
def keep_aside(rollback: ExitStack, staged: StagedFile) -> Path:
    folder, prefix = staged.destination.parent, f"{staged.destination.name}.propio."
    descriptor, name = mkstemp(prefix=prefix, dir=folder)
    os.close(descriptor)
    aside = Path(name)
    rollback.callback(aside.unlink, missing_ok=True)
    shutil.copy2(staged.backup, aside)
    return aside


# End as with any failure when somebody closes the installer, so that the files go back.
def end_on_signal(number: int, _frame: FrameType | None) -> None:
    raise SystemExit(128 + number)


# Let nobody cut the way back, or the last step.
def ignore_signals() -> None:
    for number in (signal.SIGHUP, signal.SIGINT, signal.SIGTERM):
        signal.signal(number, signal.SIG_IGN)


# Put the files in their places. What undoes each step is there before the step.
def publish_files(
    args: argparse.Namespace,
    rollback: ExitStack,
    kept: set[Path],
    staged_files: list[StagedFile],
    foreign: list[StagedFile],
) -> list[Path]:
    try:
        asides = [keep_aside(rollback, staged) for staged in foreign]
        for staged in staged_files:
            rollback.callback(restore_file, staged, kept)
            staged.replacement.replace(staged.destination)
        # nothing can fail after the preference, which nobody would put back
        ignore_signals()
        subprocess.run(
            [args.blindtext, "config", "set", "voice", "daniela"],
            stdout=subprocess.DEVNULL,
            check=True,
        )
    except BaseException:
        ignore_signals()
        raise
    rollback.pop_all()
    return asides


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
            foreign, adopted = foreign_files(args.package, staged_files)
            if adopted:
                record_files(
                    Path.home() / RECORD, {staged.destination: staged.backup for staged in adopted}
                )
            record_files(
                Path.home() / RECORD,
                {
                    staged.destination: staged.replacement
                    for staged in staged_files
                    if staged.destination.name not in MEASURED
                },
            )
            asides = publish_files(args, rollback, kept, staged_files, foreign)
    for aside in asides:
        print(f"En ese lugar había un archivo que no dejó este instalador. Lo guardé en {aside}")


# Resolve the package and user paths passed by the non-root installer.
def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    for name in (
        "package",
        "library",
        "voices",
        "state_directory",
        "profile",
        "units",
        "blindtext",
    ):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    for number in (signal.SIGHUP, signal.SIGTERM):
        signal.signal(number, end_on_signal)
    try:
        args.library.mkdir(parents=True, exist_ok=True)
        activate_voice(args)
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
