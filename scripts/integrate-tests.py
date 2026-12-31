import os
import shutil
import subprocess
import sys
import tempfile
from collections.abc import Callable
from pathlib import Path
from typing import Any

if not __debug__:
    sys.exit("These checks are assertions: run them without optimization.")

SCRIPT = str(
    Path(sys.argv[1]).resolve()
    if len(sys.argv) > 1
    else Path(__file__).with_name("integrate.sh").resolve()
)
ROOT = Path(tempfile.mkdtemp(prefix="blindtext-integrador-pruebas-", dir=tempfile.gettempdir()))


def prepare(object_name: str) -> tuple[Any, Any, Any, Any, Any]:
    folder = ROOT / object_name
    primary = folder / "main con espacios"
    agent = folder / "codex con espacios"
    primary.mkdir(parents=True)

    def git(file_path: Path, *args: str) -> str:
        return subprocess.run(
            ["git", "-C", str(file_path), *args], check=True, capture_output=True, text=True
        ).stdout.strip()

    git(primary, "init", "-q", "-b", "main")
    git(primary, "config", "core.hooksPath", "/dev/null")
    git(primary, "config", "commit.gpgsign", "false")
    git(primary, "config", "tag.gpgSign", "false")
    git(primary, "config", "user.name", "ensayo")
    git(primary, "config", "user.email", "ensayo@localhost")
    (primary / "CLAUDE.md").write_text("anterior\n")
    (primary / "VERSION").write_text("1.01.34\n")
    (primary / ".gitignore").write_text("nuevo.txt\n")
    git(primary, "add", ".")
    git(primary, "commit", "-qm", "base")
    base = git(primary, "rev-parse", "HEAD")
    git(primary, "worktree", "add", "-qb", "codex", str(agent))
    (agent / "CLAUDE.md").write_text("actualizada\n")
    (agent / "VERSION").write_text("1.01.35\n")
    (agent / "nuevo.txt").write_text("archivo de la versión\n")
    git(agent, "add", "CLAUDE.md", "VERSION")
    git(agent, "add", "-f", "nuevo.txt")
    git(agent, "commit", "-qm", "versión verificada")
    destination = git(agent, "rev-parse", "HEAD")
    git(agent, "tag", "-a", "v1.01.35", "-m", "build 1.01.35")
    (agent / "futuro.txt").write_text("no adelantar main hasta aquí\n")
    git(agent, "add", ".")
    git(agent, "commit", "-qm", "trabajo posterior")
    return primary, agent, base, destination, git


def run_command(agent: Path, version: str = "1.01.35") -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["/bin/bash", SCRIPT, "--reanudar", version],
        cwd=agent,
        text=True,
        capture_output=True,
        timeout=15,
        check=False,
    )


for use_case in [
    "limpio",
    "identico",
    "distinto",
    "indice",
    "modo",
    "ignorado",
    "tag_ligero",
    "version_falsa",
    "version_contenido",
    "main_avanzado",
]:
    main, agent, base, destination, git = prepare(use_case)
    if use_case in ["identico", "modo", "ignorado"]:
        (main / "CLAUDE.md").write_text("actualizada\n")
    if use_case == "main_avanzado":
        (main / "VERSION").write_text("1.01.36\n")
        git(main, "add", "VERSION")
        git(main, "commit", "-qm", "otro agente integró")
        base = git(main, "rev-parse", "HEAD")
    if use_case == "distinto":
        (main / "CLAUDE.md").write_text("edición del usuario\n")
    if use_case == "indice":
        (main / "CLAUDE.md").write_text("índice del usuario\n")
        git(main, "add", "CLAUDE.md")
    if use_case == "modo":
        (main / "CLAUDE.md").chmod(0o755)
    if use_case == "ignorado":
        (main / "nuevo.txt").write_text("archivo ignorado del usuario\n")
    if use_case == "tag_ligero":
        git(agent, "tag", "-d", "v1.01.35")
        git(agent, "tag", "v1.01.35", destination)
    if use_case == "version_contenido":
        git(agent, "tag", "-d", "v1.01.35")
        git(agent, "tag", "-a", "v1.01.35", base, "-m", "build 1.01.35")
    content_before = (main / "CLAUDE.md").read_bytes()
    index_before = git(main, "diff", "--cached", "--binary")
    outcome = run_command(agent, "1.01.99" if use_case == "version_falsa" else "1.01.35")
    if use_case in ["limpio", "identico"]:
        assert outcome.returncode == 0, (use_case, outcome.stdout, outcome.stderr)
        assert git(main, "rev-parse", "HEAD") == destination, use_case
        assert not git(main, "status", "--porcelain"), use_case
        assert not (main / "futuro.txt").exists(), use_case
        assert (main / "CLAUDE.md").read_text() == "actualizada\n"
    else:
        assert outcome.returncode != 0, (use_case, outcome.stdout)
        assert git(main, "rev-parse", "HEAD") == base, use_case
        if use_case == "main_avanzado":
            assert "no se reutiliza la evidencia" in outcome.stdout, outcome.stdout
            assert "retomá con scripts/integrate.sh --reanudar" not in outcome.stdout, (
                outcome.stdout
            )
            assert git(agent, "rev-parse", "refs/tags/v1.01.35^{commit}") == destination
            assert git(agent, "cat-file", "-t", "refs/tags/v1.01.35") == "tag"
        assert (main / "CLAUDE.md").read_bytes() == content_before, use_case
        assert git(main, "diff", "--cached", "--binary") == index_before, use_case
        if use_case == "ignorado":
            assert (main / "nuevo.txt").read_text() == "archivo ignorado del usuario\n"
        if use_case == "modo":
            assert (main / "CLAUDE.md").stat().st_mode & 0o111
    print(use_case, "aprobado")
# The normal path uses test doubles only for the build tools.
main, agent, base, destination, git = prepare("normal")
(agent / "scripts").mkdir()
for object_name, contents_value in [
    ("verify_project.sh", "#!/bin/sh\nexit 0\n"),
    ("version.sh", '#!/bin/sh\nprintf "1.01.36\\n" > VERSION\n'),
]:
    file_item = agent / "scripts" / object_name
    file_item.write_text(contents_value)
    file_item.chmod(0o755)
for object_name in ["Cargo.toml", "Cargo.lock"]:
    (agent / object_name).write_text("fixture\n")
git(agent, "add", ".")
git(agent, "commit", "-qm", "dobles de compilación")
(main / "CLAUDE.md").write_text("actualizada\n")
binaries = ROOT / "binarios"
binaries.mkdir()
cargo = binaries / "cargo"
environment = dict(os.environ, PATH=str(binaries) + os.pathsep + os.environ["PATH"])


# Integrates with packages that state this version.
def integrate_packages(version: str, meanwhile: str = "") -> subprocess.CompletedProcess:
    cargo.write_text("#!/bin/sh\n" + meanwhile)
    with cargo.open("a") as told:
        told.write(f'[ "$1" != metadata ] || echo \'{{"packages":[{{"version":"{version}"}}]}}\'\n')
    cargo.chmod(0o755)
    return subprocess.run(
        ["/bin/bash", SCRIPT, "prueba normal (f09.035)"],
        cwd=agent,
        text=True,
        capture_output=True,
        timeout=15,
        env=environment,
        check=False,
    )


outcome = integrate_packages("1.1.35")
assert outcome.returncode == 1 and "los paquetes dicen 1.1.35" in outcome.stdout, (
    outcome.stdout,
    outcome.stderr,
)
assert git(main, "rev-parse", "HEAD") == base and not git(agent, "tag", "--list", "v1.01.36")
print("versión distinta en los paquetes aprobado")
git(agent, "checkout", "-q", "--", "VERSION")


# Somebody prepares a change at this moment, and it is neither tagged nor lost.
def late_edit(moment: str, order: Callable) -> None:
    before = git(agent, "rev-parse", "HEAD")
    late.write_text(f"llegó durante {moment}\n")
    result = order()
    assert result.returncode == 1, (moment, result.stdout, result.stderr)
    assert git(main, "rev-parse", "HEAD") == base and not git(agent, "tag", "--list", "v1.01.36")
    git(agent, "reset", "-q", "--hard", before)
    print("cambio durante", moment, "aprobado")


late = ROOT / "tarde"
verify = agent / "scripts/verify_project.sh"
verify.write_text(
    f'#!/bin/sh\n[ ! -f "{late}" ] || {{ cp "{late}" código.rs; git add código.rs; }}\n'
)
git(agent, "commit", "-qam", "la verificación deja un cambio")
late_edit("la verificación", lambda: integrate_packages("1.1.36"))
late.unlink()
# The version that is written after the packages were read is not the one of the tag.
start = git(agent, "rev-parse", "HEAD")
outcome = integrate_packages("1.1.36", '[ "$1" != metadata ] || echo 1.01.37 >VERSION\n')
assert outcome.returncode == 1 and "no se etiquetó" in outcome.stdout, outcome
assert git(main, "rev-parse", "HEAD") == base and not git(agent, "tag", "--list", "v1.01.36")
git(agent, "reset", "-q", "--hard", start)
# The packages neither, although VERSION is right.
manifest = agent / "Cargo.toml"
manifest.write_text('[workspace.package]\nversion = "1.1.35"\n')
git(agent, "commit", "-qam", "versión de los paquetes")
before = git(agent, "rev-parse", "HEAD")
for said in ("1.1.37", "1.1.35"):
    write = f'[ "$1" != metadata ] || sed -i.bak "s/1.1.3[0-9]/{said}/" Cargo.toml\n'
    outcome = integrate_packages("1.1.36", write)
    assert outcome.returncode == 1 and "no se etiquetó" in outcome.stdout, outcome
    assert git(main, "rev-parse", "HEAD") == base and not git(agent, "tag", "--list", "v1.01.36")
    git(agent, "reset", "-q", "--hard", before)
    (agent / "Cargo.toml.bak").unlink()
git(agent, "reset", "-q", "--hard", start)
print("versión cambiada después de comprobarla aprobado")
# A commit that arrives just before the tag is neither tagged nor integrated.
real_git = shutil.which("git")
meddler = binaries / "git"
meddler.write_text(f"""#!/bin/sh
case "$1 $2" in "tag -a") {real_git} commit -q --allow-empty -m tarde ;; esac
exec {real_git} "$@"
""")
meddler.chmod(0o755)
outcome = integrate_packages("1.1.36")
meddler.unlink()
assert outcome.returncode == 0, outcome
assert git(agent, "log", "-1", "--format=%s") == "tarde"
assert git(agent, "rev-parse", "v1.01.36^{commit}") == git(agent, "rev-parse", "HEAD^")
assert git(main, "rev-parse", "HEAD") == git(agent, "rev-parse", "HEAD^")
print("commit de otro antes del tag aprobado")
git(agent, "tag", "-d", "v1.01.36")
git(main, "reset", "-q", "--hard", base)
git(agent, "reset", "-q", "--hard", start)
# What comes after the verification stays in the index, out of the version.
cargo_edit = 'printf "tarde\\n" >código.rs; git add código.rs\n'
outcome = integrate_packages("1.1.36", cargo_edit)
assert outcome.returncode == 0, (outcome.stdout, outcome.stderr)
assert git(main, "rev-parse", "HEAD") == git(agent, "rev-parse", "v1.01.36^{commit}")
assert not git(main, "status", "--porcelain")
assert git(agent, "diff", "--cached", "--name-only", "-z").strip("\0") == "código.rs"
assert "código.rs" not in git(agent, "ls-tree", "-r", "-z", "--name-only", "v1.01.36")
print("camino normal aprobado")
# The lock file that goes back to the old one after it was read leaves no line in the diff.
git(main, "reset", "-q", "--hard", base)
git(agent, "tag", "-d", "v1.01.36")
git(agent, "reset", "-q", "--hard", start)
(agent / "Cargo.lock").write_text('version = "1.1.35"\n')
git(agent, "commit", "-qam", "bloqueo con paquetes locales")
outcome = integrate_packages(
    "1.1.36",
    """case "$*" in
  check*) sed -i.bak "s/1.1.35/1.1.36/" Cargo.toml Cargo.lock && rm Cargo.toml.bak Cargo.lock.bak ;;
  *--locked*) grep -q 1.1.36 Cargo.lock || exit 101 ;;
  metadata*) git checkout -q -- Cargo.lock ;;
esac
""",
)
assert outcome.returncode == 1 and "no se etiquetó" in outcome.stdout, outcome
assert git(main, "rev-parse", "HEAD") == base and not git(agent, "tag", "--list", "v1.01.36")
print("bloqueo anterior en el commit de versión aprobado")
shutil.rmtree(ROOT)
print("16 escenarios aprobados; repositorios aislados eliminados")
