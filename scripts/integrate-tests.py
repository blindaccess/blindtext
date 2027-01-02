import os
import re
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
ROOT = Path(tempfile.mkdtemp(prefix="blindtext-integrate-tests-", dir=tempfile.gettempdir()))


def prepare(object_name: str) -> tuple[Any, Any, Any, Any, Any]:
    folder = ROOT / object_name
    primary = folder / "main with spaces"
    agent = folder / "codex with spaces"
    primary.mkdir(parents=True)

    def git(file_path: Path, *args: str) -> str:
        return subprocess.run(
            ["git", "-C", str(file_path), *args], check=True, capture_output=True, text=True
        ).stdout.strip()

    git(primary, "init", "-q", "-b", "main")
    git(primary, "config", "core.hooksPath", "/dev/null")
    git(primary, "config", "commit.gpgsign", "false")
    git(primary, "config", "tag.gpgSign", "false")
    git(primary, "config", "user.name", "trial")
    git(primary, "config", "user.email", "trial@localhost")
    (primary / "CLAUDE.md").write_text("before\n")
    (primary / "VERSION").write_text("1.01.34\n")
    (primary / ".gitignore").write_text("new.txt\n")
    git(primary, "add", ".")
    git(primary, "commit", "-qm", "base")
    base = git(primary, "rev-parse", "HEAD")
    git(primary, "worktree", "add", "-qb", "codex", str(agent))
    (agent / "CLAUDE.md").write_text("updated\n")
    (agent / "VERSION").write_text("1.01.35\n")
    (agent / "new.txt").write_text("file of the version\n")
    git(agent, "add", "CLAUDE.md", "VERSION")
    git(agent, "add", "-f", "new.txt")
    git(agent, "commit", "-qm", "verified version")
    destination = git(agent, "rev-parse", "HEAD")
    git(agent, "tag", "-a", "v1.01.35", "-m", "build 1.01.35")
    (agent / "future.txt").write_text("main does not get this far\n")
    git(agent, "add", ".")
    git(agent, "commit", "-qm", "later work")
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
    "clean",
    "identical",
    "different",
    "index",
    "mode",
    "ignored",
    "light_tag",
    "false_version",
    "content_of_the_version",
    "main_moved_on",
]:
    main, agent, base, destination, git = prepare(use_case)
    if use_case in ["identical", "mode", "ignored"]:
        (main / "CLAUDE.md").write_text("updated\n")
    if use_case == "main_moved_on":
        (main / "VERSION").write_text("1.01.36\n")
        git(main, "add", "VERSION")
        git(main, "commit", "-qm", "another agent integrated")
        base = git(main, "rev-parse", "HEAD")
    if use_case == "different":
        (main / "CLAUDE.md").write_text("edit of the user\n")
    if use_case == "index":
        (main / "CLAUDE.md").write_text("index of the user\n")
        git(main, "add", "CLAUDE.md")
    if use_case == "mode":
        (main / "CLAUDE.md").chmod(0o755)
    if use_case == "ignored":
        (main / "new.txt").write_text("ignored file of the user\n")
    if use_case == "light_tag":
        git(agent, "tag", "-d", "v1.01.35")
        git(agent, "tag", "v1.01.35", destination)
    if use_case == "content_of_the_version":
        git(agent, "tag", "-d", "v1.01.35")
        git(agent, "tag", "-a", "v1.01.35", base, "-m", "build 1.01.35")
    content_before = (main / "CLAUDE.md").read_bytes()
    index_before = git(main, "diff", "--cached", "--binary")
    outcome = run_command(agent, "1.01.99" if use_case == "false_version" else "1.01.35")
    if use_case in ["clean", "identical"]:
        assert outcome.returncode == 0, (use_case, outcome.stdout, outcome.stderr)
        assert git(main, "rev-parse", "HEAD") == destination, use_case
        assert not git(main, "status", "--porcelain"), use_case
        assert not (main / "future.txt").exists(), use_case
        assert (main / "CLAUDE.md").read_text() == "updated\n"
    else:
        assert outcome.returncode != 0, (use_case, outcome.stdout)
        assert git(main, "rev-parse", "HEAD") == base, use_case
        if use_case == "main_moved_on":
            assert "is not used again" in outcome.stdout, outcome.stdout
            # the guide that it names is there, and so is what the guide runs
            [guide] = re.findall(r"docs/\S+\.md", outcome.stdout)
            project = Path(__file__).resolve().parents[1]
            orders = re.findall(r"`(scripts/\S+\.sh)", (project / guide).read_text())
            assert orders and all(os.access(project / order, os.X_OK) for order in orders), orders
            assert "resume with scripts/integrate.sh --reanudar" not in outcome.stdout, (
                outcome.stdout
            )
            assert git(agent, "rev-parse", "refs/tags/v1.01.35^{commit}") == destination
            assert git(agent, "cat-file", "-t", "refs/tags/v1.01.35") == "tag"
        assert (main / "CLAUDE.md").read_bytes() == content_before, use_case
        assert git(main, "diff", "--cached", "--binary") == index_before, use_case
        if use_case == "ignored":
            assert (main / "new.txt").read_text() == "ignored file of the user\n"
        if use_case == "mode":
            assert (main / "CLAUDE.md").stat().st_mode & 0o111
    print(use_case, "passed")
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
git(agent, "commit", "-qm", "substitutes of the build")
(main / "CLAUDE.md").write_text("updated\n")
binaries = ROOT / "programs"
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
        ["/bin/bash", SCRIPT, "normal test (f09.035)"],
        cwd=agent,
        text=True,
        capture_output=True,
        timeout=15,
        env=environment,
        check=False,
    )


outcome = integrate_packages("1.1.35")
assert outcome.returncode == 1 and "the packages say 1.1.35" in outcome.stdout, (
    outcome.stdout,
    outcome.stderr,
)
assert git(main, "rev-parse", "HEAD") == base and not git(agent, "tag", "--list", "v1.01.36")
print("another version in the packages passed")
git(agent, "checkout", "-q", "--", "VERSION")


# Somebody prepares a change at this moment, and it is neither tagged nor lost.
def late_edit(moment: str, order: Callable, reason: str) -> None:
    before = git(agent, "rev-parse", "HEAD")
    late.write_text(f"arrived during {moment}\n")
    result = order()
    assert result.returncode == 1, (moment, result.stdout, result.stderr)
    assert reason in result.stdout, (moment, result.stdout)
    assert git(main, "rev-parse", "HEAD") == base and not git(agent, "tag", "--list", "v1.01.36")
    # the commit of the agent, the file and what was prepared of it stay
    assert git(agent, "rev-parse", "HEAD") == before, moment
    assert (agent / "cöde.rs").read_bytes() == late.read_bytes(), moment
    assert git(agent, "show", ":cöde.rs") == late.read_text().strip(), moment
    git(agent, "reset", "-q", "--hard", before)
    print("change during", moment, "passed")


late = ROOT / "late"
verify = agent / "scripts/verify_project.sh"
verify.write_text(f'#!/bin/sh\n[ ! -f "{late}" ] || {{ cp "{late}" cöde.rs; git add cöde.rs; }}\n')
git(agent, "commit", "-qam", "the check leaves a change")
late_edit(
    "the check",
    lambda: integrate_packages("1.1.36"),
    "the tree changed during the check",
)
# The state after the check cannot be known, which is not a clean tree.
real_git, meddler = shutil.which("git"), binaries / "git"
meddler.write_text(f"""#!/bin/sh
if [ "$1 $2" = "status --porcelain" ]; then
  [ ! -e '{ROOT}/asked' ] || exit 1
  : >'{ROOT}/asked'
fi
exec {real_git} "$@"
""")
meddler.chmod(0o755)
late_edit(
    "a check whose state is unknown",
    lambda: integrate_packages("1.1.36"),
    "git could not tell the state",
)
meddler.unlink()
late.unlink()
# The version that is written after the packages were read is not the one of the tag.
start = git(agent, "rev-parse", "HEAD")
outcome = integrate_packages("1.1.36", '[ "$1" != metadata ] || echo 1.01.37 >VERSION\n')
assert outcome.returncode == 1 and "got no tag" in outcome.stdout, outcome
assert git(main, "rev-parse", "HEAD") == base and not git(agent, "tag", "--list", "v1.01.36")
git(agent, "reset", "-q", "--hard", start)
# The packages neither, although VERSION is right.
manifest = agent / "Cargo.toml"
manifest.write_text('[workspace.package]\nversion = "1.1.35"\n')
git(agent, "commit", "-qam", "version of the packages")
before = git(agent, "rev-parse", "HEAD")
for said in ("1.1.37", "1.1.35"):
    write = f'[ "$1" != metadata ] || sed -i.bak "s/1.1.3[0-9]/{said}/" Cargo.toml\n'
    outcome = integrate_packages("1.1.36", write)
    assert outcome.returncode == 1 and "got no tag" in outcome.stdout, outcome
    assert git(main, "rev-parse", "HEAD") == base and not git(agent, "tag", "--list", "v1.01.36")
    git(agent, "reset", "-q", "--hard", before)
    (agent / "Cargo.toml.bak").unlink()
git(agent, "reset", "-q", "--hard", start)
print("version changed after it was checked passed")
# The real script of the version keeps how the manifest is written, and so does the commit.
(agent / "scripts/lib").mkdir()
for object_name in ("version.sh", "lib/workspace_version.sh"):
    shutil.copy(Path(SCRIPT).parent / object_name, agent / "scripts" / object_name)
git(agent, "add", ".")
git(agent, "commit", "-qm", "script of the version")
scripted = git(agent, "rev-parse", "HEAD")
lock = agent / "Cargo.lock"
for heading, line in (
    ("[workspace.package]", '  version = "1.1.35" # the last one'),
    ("  [workspace.package] # the version", 'version="1.1.35"'),
):
    # the last line has its newline in one of them, and not in the other
    text = f'{heading}\n{line}\n[dependencies]\nversion = "1.1.35"' + "\n" * heading.startswith("[")
    manifest.write_text(text)
    lock.write_text('version = "1.1.35"\n')
    git(agent, "commit", "-qam", "manifest with another format")
    write = (
        '[ "$1" != check ] || { sed -i.bak "s/1.1.35/1.1.36/" Cargo.lock && rm Cargo.lock.bak; }\n'
    )
    # somebody changes another line of the manifest, or nobody does
    for meddle, status in (
        ('[ "$1" != check ] || echo "# x" >>Cargo.toml\n', 1),
        ('[ "$1" != check ] || chmod +x Cargo.toml\n', 1),
        ("", 0),
    ):
        outcome = integrate_packages("1.1.36", write + meddle)
        assert outcome.returncode == status, (line, outcome.stdout, outcome.stderr)
        if status:
            assert "got no tag" in outcome.stdout, outcome
            git(agent, "reset", "-q", "--hard", "HEAD^")
    kept = subprocess.check_output(["git", "-C", str(main), "show", "HEAD:Cargo.toml"])
    assert kept == text.replace("1.1.35", "1.1.36", 1).encode(), kept
    assert git(main, "rev-parse", "HEAD") == git(agent, "rev-parse", "v1.01.36^{commit}")
    git(agent, "tag", "-d", "v1.01.36")
    git(main, "reset", "-q", "--hard", base)
    git(agent, "reset", "-q", "--hard", scripted)
git(agent, "reset", "-q", "--hard", start)
print("formats of the manifest passed")
# A commit that arrives just before the tag is neither tagged nor integrated.
meddler.write_text(f"""#!/bin/sh
case "$1 $2" in "tag -a") {real_git} commit -q --allow-empty -m late ;; esac
exec {real_git} "$@"
""")
meddler.chmod(0o755)
outcome = integrate_packages("1.1.36")
meddler.unlink()
assert outcome.returncode == 0, outcome
assert git(agent, "log", "-1", "--format=%s") == "late"
assert git(agent, "rev-parse", "v1.01.36^{commit}") == git(agent, "rev-parse", "HEAD^")
assert git(main, "rev-parse", "HEAD") == git(agent, "rev-parse", "HEAD^")
print("commit of somebody else before the tag passed")
git(agent, "tag", "-d", "v1.01.36")
git(main, "reset", "-q", "--hard", base)
git(agent, "reset", "-q", "--hard", start)
# What comes after the verification stays in the index, out of the version.
cargo_edit = 'printf "late\\n" >cöde.rs; git add cöde.rs\n'
outcome = integrate_packages("1.1.36", cargo_edit)
assert outcome.returncode == 0, (outcome.stdout, outcome.stderr)
assert git(main, "rev-parse", "HEAD") == git(agent, "rev-parse", "v1.01.36^{commit}")
assert not git(main, "status", "--porcelain")
assert git(agent, "diff", "--cached", "--name-only", "-z").strip("\0") == "cöde.rs"
assert "cöde.rs" not in git(agent, "ls-tree", "-r", "-z", "--name-only", "v1.01.36")
print("normal path passed")
# The lock file that goes back to the old one after it was read leaves no line in the diff.
git(main, "reset", "-q", "--hard", base)
git(agent, "tag", "-d", "v1.01.36")
git(agent, "reset", "-q", "--hard", start)
(agent / "Cargo.lock").write_text('version = "1.1.35"\n')
git(agent, "commit", "-qam", "lock with local packages")
outcome = integrate_packages(
    "1.1.36",
    """case "$*" in
  check*) sed -i.bak "s/1.1.35/1.1.36/" Cargo.toml Cargo.lock && rm Cargo.toml.bak Cargo.lock.bak ;;
  *--locked*) grep -q 1.1.36 Cargo.lock || exit 101 ;;
  metadata*) git checkout -q -- Cargo.lock ;;
esac
""",
)
assert outcome.returncode == 1 and "got no tag" in outcome.stdout, outcome
assert git(main, "rev-parse", "HEAD") == base and not git(agent, "tag", "--list", "v1.01.36")
print("old lock in the version commit passed")
shutil.rmtree(ROOT)
print("17 scenarios passed; the isolated repositories were deleted")
