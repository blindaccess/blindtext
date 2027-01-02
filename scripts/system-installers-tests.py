"""Check the installers that change the session or the login screen, with substitute programs."""

import fcntl
import hashlib
import os
import shutil
import signal
import subprocess
import sys
import tarfile
import tempfile
import time
import unittest
import unittest.mock
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

from lib.script_tests import with_deadline

ROOT = Path(__file__).resolve().parent.parent
DEBIAN = ROOT / "project_data/debian"
GREETER = ROOT / "project_data/greeter"
PLASMA = ROOT / "project_data/plasma/plasma-session.sh"
# The programs of the system that the scripts use. Any other one is missing for them.
TOOLS = (
    "cat",
    "chmod",
    "cksum",
    "cmp",
    "cp",
    "cut",
    "dirname",
    "env",
    "find",
    "flock",
    "grep",
    "id",
    "install",
    "ln",
    "mkdir",
    "mktemp",
    "mv",
    "nohup",
    "python3",
    "rm",
    "rmdir",
    "sed",
    "sh",
    "sha256sum",
    "sort",
    "tee",
    "touch",
    "tr",
)


# What the package needs for the voices.
VOICE_FILES = (
    "libRHVoice.so.5",
    "libRHVoice_core.so.10",
    "libonnxruntime.so",
    "RHVoice-language-Spanish/language.info",
    "RHVoice-language-Spanish/LICENSE",
    "licenses/ONNX-Runtime-LICENSE.txt",
    "licenses/ONNX-Runtime-ThirdPartyNotices.txt",
    "licenses/RHVoice-LICENSE.md",
    "licenses/SOURCES.txt",
    "licenses/gpl-2.0.txt",
    "licenses/gpl-3.0.txt",
)


# Read a tree of files as names and contents.
def contents(folder: Path) -> dict[str, Any]:
    return {
        str(path.relative_to(folder)): str(path.readlink())
        if path.is_symlink()
        else path.read_bytes()
        for path in sorted(folder.rglob("*"))
        if path.is_symlink() or path.is_file()
    }


@unittest.skipUnless(sys.platform == "linux", "the installers use GNU programs")
class ScriptTests(unittest.TestCase):
    # Prepare a home folder and a PATH that only has these programs.
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.home = Path(temporary.name) / "home"
        self.programs = Path(temporary.name) / "bin"
        self.home.mkdir()
        self.programs.mkdir()
        for tool in TOOLS:
            (self.programs / tool).symlink_to(shutil.which(tool))
        self.program("sleep", "exit 0")

    # The copy of a script asks for the open sessions to a folder with one desktop.
    def isolate_sessions(self, script: Path) -> Path:
        sessions = self.home / "sessions"
        self.write(sessions / "1", f"UID={os.getuid()}\nTYPE=wayland\n")
        text = script.read_text()
        self.assertIn("=/run/systemd/sessions\n", text)
        script.write_text(text.replace("=/run/systemd/sessions\n", f"={sessions}\n"))
        return sessions

    # The scripts of a package find the state of the whole computer in a folder, and not the one of
    # the computer that runs the tests: the rule of the keyboard, its note and the login accounts.
    def isolate_computer(self, package: Path) -> Path:
        computer = self.home / "computer"
        for name, settings in (
            ("login-voice.sh", ("login_accounts",)),
            ("own-keyboard.sh", ("keyboard_rule", "keyboard_rule_note")),
        ):
            text = (package / name).read_text()
            for setting in settings:
                self.assertEqual(text.count(f"\n{setting}=/"), 1)
                text = text.replace(f"\n{setting}=/", f"\n{setting}={computer}/")
            (package / name).write_text(text)
        return computer

    def program(self, name: str, body: str) -> None:
        path = self.programs / name
        path.unlink(missing_ok=True)
        path.write_text(f"#!/bin/sh\n{body}\n")
        path.chmod(0o755)

    # Let a program of the system fail the Nth time that it is used.
    def fail_program(self, name: str, failure: int) -> None:
        (self.home / "count").write_text("0")
        self.program(
            name,
            f"""count=$(($(cat "$HOME/count") + 1))
echo "$count" > "$HOME/count"
[ "$count" -ne {failure} ] || exit 1
exec {shutil.which(name)} "$@"
""",
        )

    # Write a file and its folders.
    def write(self, path: Path | str, text: str, mode: int = 0o644) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        path.chmod(mode)

    def run_script(
        self,
        script: Path | str,
        *arguments: str,
        status: int,
        answers: str = "",
        **environment: str,
    ) -> str:
        result = subprocess.run(
            ["sh", str(script), *arguments],
            check=False,
            capture_output=True,
            text=True,
            timeout=30,
            input=answers,
            env={"HOME": str(self.home), "PATH": str(self.programs), **environment},
        )
        self.assertEqual(result.returncode, status, result.stdout + result.stderr)
        return result.stdout + result.stderr

    # Kill everything in the session of a login screen before waiting for it.
    def end_session(self, wrapper: subprocess.Popen) -> None:
        subprocess.run(["pkill", "-KILL", "-s", str(wrapper.pid)], check=False)
        wrapper.wait(timeout=10)

    # What stays of a session. The last nap of a reader that was killed is given its time.
    def left(self, session: int) -> str:
        for _ in range(20):
            found = subprocess.run(
                ["pgrep", "-a", "-s", str(session)], check=False, capture_output=True, text=True
            )
            if found.returncode == 1:
                return ""
            self.assertEqual(found.returncode, 0, found.stderr)
            time.sleep(0.05)
        return found.stdout


class UninstallerTests(ScriptTests):
    # Install a reader in an account where Orca was reading, or not.
    def setUp(self) -> None:
        super().setUp()
        self.package = self.home / "package"
        self.package.mkdir()
        for name in ("session-autostart.sh", "thunar-view.sh"):
            shutil.copy(DEBIAN / name, self.package)
        for name in (
            "desinstalar.sh",
            "orca-sesion.sh",
            "own-keyboard.sh",
            "cinnamon-menu.sh",
            "recorded-files.sh",
            "voices.sh",
            "login-voice.sh",
            "vscode-accessibility.py",
        ):
            shutil.copy(DEBIAN / name, self.package)
        shutil.copy(PLASMA, self.package)
        self.sessions = self.isolate_sessions(self.package / "orca-sesion.sh")
        self.computer = self.isolate_computer(self.package)
        # the program of this account is one that some version published
        functions = self.package / "recorded-files.sh"
        known = f'older_program="{hashlib.sha256(b"reader").hexdigest()}\n'
        functions.write_text(functions.read_text().replace('older_program="', known, 1))
        self.reader = self.home / ".local/bin/blindtext"
        self.autostart = self.home / ".config/autostart/orca-autostart.desktop"
        self.write(self.reader, "reader")
        self.write(self.home / ".config/systemd/user/blindtext.service", "unit")
        self.write(
            self.autostart,
            "[Desktop Entry]\nType=Application\nName=Orca\nHidden=true\nX-BlindText=true\n",
        )
        self.write(Path(f"{self.autostart}.blindtext-antes"), "the entry of the user")
        self.state = self.home / ".config/blindtext/orca-antes"
        self.write(self.home / "service", "active")
        self.write(self.home / "gnome", "true")
        self.program(
            "systemctl",
            """shift
case "$1" in
  is-active) cat "$HOME/service" ;;
  disable) echo inactive > "$HOME/service" ;;
  restart) echo active > "$HOME/service" ;;
esac""",
        )
        self.program(
            "gsettings",
            """case "$1" in
  get) cat "$HOME/gnome" ;;
  set) case "$2" in
    org.cinnamon.*) echo "$4" > "$HOME/cinnamon-switch" ;;
    *) [ ! -e "$HOME/locked" ] && echo "$4" > "$HOME/gnome" ;;
  esac ;;
esac""",
        )
        # Each question takes the next answer, and the last one stays. A name with an owner gives
        # its process.
        self.program("pgrep", "exit 1")
        self.program(
            "gdbus",
            """answer=$(sed -n 1p "$HOME/orca")
[ "$(sed -n '$=' "$HOME/orca")" -eq 1 ] || sed -i 1d "$HOME/orca"
[ "$answer" != false ] || exit 1
echo "(uint32 $answer,)"
""",
        )

    # Remove the reader with these answers about whether Orca is there, one for each question.
    def uninstall(self, previous: str, answers: list[str], *arguments: str, status: int = 0) -> str:
        self.write(self.state, f"{previous}\n")
        self.write(self.home / "orca", "\n".join(answers) + "\n")
        return self.run_script(self.package / "desinstalar.sh", *arguments, status=status)

    def assert_reader_stays(self) -> None:
        self.assertEqual(self.reader.read_text(), "reader")
        self.assertEqual((self.home / "service").read_text().strip(), "active")
        self.assertIn("X-BlindText=true", self.autostart.read_text())
        self.assertTrue(self.state.exists())

    # Cinnamon had its reader on and GNOME did not, so nobody is left without a voice.
    def test_the_switch_of_cinnamon_counts_too(self) -> None:
        self.program("cinnamon", "exit 0")
        self.write(self.home / ".config/blindtext/cinnamon-antes", "true\n")
        self.program("orca", "exit 0")
        self.assertIn(
            "Orca está en marcha de nuevo", self.uninstall("false", ["false", "false", "1"])
        )
        self.assertEqual((self.home / "cinnamon-switch").read_text().strip(), "true")
        self.assertEqual((self.home / "gnome").read_text().strip(), "false")
        self.assertFalse(self.reader.exists())

    # Without a record, a program that nobody published is of the user, whatever its name.
    def test_an_unknown_program_stays(self) -> None:
        self.write(self.reader, "mine")
        output = self.uninstall("false", ["false"])
        self.assertEqual(self.reader.read_text(), "mine")
        self.assertIn(f"lo dejo: {self.reader}", output)

    # Orca reads before the other reader goes away, and its entry is the one of the user.
    def test_orca_comes_back_first(self) -> None:
        self.program("orca", "exit 0")
        # two names are asked each time
        output = self.uninstall("true", ["false", "false", "1"])
        self.assertIn("Orca está en marcha de nuevo", output)
        self.assertFalse(self.reader.exists())
        self.assertFalse(self.state.exists())
        self.assertEqual(self.autostart.read_text(), "the entry of the user")

    # The Orca of Debian 13 has no name in the bus, only its process, which starts and stays.
    def test_an_orca_without_a_name_comes_back_too(self) -> None:
        self.program("orca", 'touch "$HOME/runs"')
        self.program("pgrep", '[ "$*" = "-u $(id -u) -x orca" ] && [ -e "$HOME/runs" ] && echo 1')
        output = self.uninstall("true", ["false"])
        self.assertIn("Orca está en marcha de nuevo", output)
        self.assertFalse(self.reader.exists())

    # An Orca that reads another desktop of the same user leaves this one without a voice.
    def test_only_an_orca_of_this_screen_counts(self) -> None:
        other = subprocess.Popen(["/bin/sleep", "60"], env={"WAYLAND_DISPLAY": "wayland-0"})
        self.addCleanup(other.wait)
        self.addCleanup(other.kill)
        # It is known by its process, or by its name in the bus that both desktops share.
        for process, owner in (("exit 1", other.pid), (f"echo {other.pid}", "false")):
            self.program("pgrep", process)
            self.write(self.reader, "reader")
            for screen, status in (("wayland-1", 1), ("wayland-0", 0)):
                with self.subTest(owner=owner, screen=screen):
                    (self.state.parent / "program-files").unlink(missing_ok=True)
                    self.write(self.state, "true\n")
                    self.write(self.home / "orca", f"{owner}\n")
                    self.run_script(
                        self.package / "desinstalar.sh", status=status, WAYLAND_DISPLAY=screen
                    )
                    self.assertEqual(self.reader.exists(), status == 1)

    # From a console nobody knows which desktop hears the Orca that is running.
    def test_an_orca_of_some_desktop_does_not_count_in_a_console(self) -> None:
        self.program("pgrep", "echo 1")
        self.write(self.sessions / "2", f"UID={os.getuid()}\nTYPE=wayland\n")
        self.uninstall("true", ["false"], status=1)
        self.assert_reader_stays()
        (self.sessions / "2").unlink()
        self.uninstall("true", ["false"])
        self.assertFalse(self.reader.exists())

    # The real Orca erases its own variables, and it still counts when no other desktop is open.
    def test_an_orca_that_hides_its_screen_counts(self) -> None:
        orca = subprocess.Popen(["/bin/sleep", "60"], env={})
        self.addCleanup(orca.wait)
        self.addCleanup(orca.kill)
        self.program("pgrep", f"echo {orca.pid}")
        self.write(self.state, "true\n")
        self.write(self.home / "orca", "false\n")
        self.run_script(self.package / "desinstalar.sh", status=0, WAYLAND_DISPLAY="wayland-0")
        self.assertFalse(self.reader.exists())

    # Without a clear note of how Orca was, the reader is not removed unless another one speaks.
    def test_an_unknown_state_keeps_the_reader(self) -> None:
        for previous in ("desconocido", "", "tru", "falsee"):
            self.uninstall(previous, ["false"], status=1)
            self.assert_reader_stays()
        self.state.unlink()
        self.run_script(self.package / "desinstalar.sh", status=1)
        self.assertEqual(self.reader.read_text(), "reader")

    # Without Orca, or with one that falls at once, the reader that works stays.
    def test_the_reader_stays_if_orca_cannot_come_back(self) -> None:
        output = self.uninstall("true", ["false"], status=1)
        self.assertIn("No está instalado", output)
        self.assert_reader_stays()
        self.program("orca", "exit 0")
        output = self.uninstall("true", ["false", "false", "1", "false"], status=1)
        self.assertIn("No desinstalé nada", output)
        self.assert_reader_stays()

    # The user may prefer to stay without a reader.
    def test_it_can_be_removed_anyway(self) -> None:
        output = self.uninstall("true", ["false"], "--forzar")
        self.assertIn("Orca no habla", output)
        self.assertFalse(self.reader.exists())

    # The entry of Orca cannot be put back, so nothing else changes.
    def test_the_reader_stays_if_the_entry_cannot_be_restored(self) -> None:
        self.program("mv", "exit 1")
        output = self.uninstall("true", ["1"], status=1)
        self.assertIn("No pude devolver el autoarranque", output)
        self.assert_reader_stays()

    # Whoever had no reader stays without one, and the setting changes before anything else.
    def test_a_disabled_reader_stays_disabled(self) -> None:
        (self.home / "locked").touch()
        self.uninstall("false", ["false"], status=1)
        self.assert_reader_stays()
        (self.home / "locked").unlink()
        self.uninstall("false", ["false"])
        self.assertEqual((self.home / "gnome").read_text().strip(), "false")
        self.assertFalse(self.reader.exists())

    # GNOME had its reader off, but Plasma had it on: its user needs a voice too.
    def test_the_reader_stays_if_plasma_had_one(self) -> None:
        self.write(self.home / ".config/blindtext/plasma-before", "true\n")
        self.assertIn("No desinstalé nada", self.uninstall("false", ["false"], status=1))
        self.assert_reader_stays()
        self.program("orca", "exit 0")
        output = self.uninstall("false", ["false", "false", "1"])
        self.assertIn("Orca está en marcha de nuevo", output)
        self.assertEqual((self.home / "gnome").read_text().strip(), "false")
        self.assertFalse(self.reader.exists())

    # A service that cannot be stopped goes on with its files.
    def test_a_service_that_does_not_stop_keeps_its_files(self) -> None:
        self.program("systemctl", 'shift; [ "$1" != is-active ] || echo active')
        self.assertIn("No pude apagar el servicio", self.uninstall("false", ["false"], status=1))
        self.assert_reader_stays()

    # A manager that stops answering says nothing of the reader, so its files stay.
    def test_a_manager_without_an_answer_keeps_the_files(self) -> None:
        self.program(
            "systemctl",
            """case "$2" in
  is-active) [ ! -e "$HOME/gone" ] && cat "$HOME/service" ;;
  *) : >"$HOME/gone"; exit 1 ;;
esac""",
        )
        unit = self.home / ".config/systemd/user/blindtext.service"
        output = self.uninstall("false", ["false"], status=1)
        self.assertIn("No pude saber si blindtext se apagó", output)
        self.assertEqual((self.reader.read_text(), unit.read_text()), ("reader", "unit"))

    # How the applications were is not forgotten when its note cannot be read.
    def test_a_note_that_cannot_be_read_is_kept(self) -> None:
        note = self.home / ".config/blindtext/toolkit-antes"
        self.write(note, "false\n")
        real = shutil.which("sed")
        self.program("sed", f'case "$*" in *toolkit-antes*) exit 4 ;; esac\nexec {real} "$@"')
        output = self.uninstall("false", ["false"], status=1)
        self.assertIn("la accesibilidad de las aplicaciones", output)
        self.assertIn("quedó a medias", output)
        self.assertEqual(note.read_text(), "false\n")

    # What could not end is told, and can be tried again.
    def test_a_step_that_fails_is_left_pending(self) -> None:
        plasma = self.home / ".config/blindtext/plasma-before"
        self.write(plasma, "false\n")
        self.plasma("true")
        self.program(
            "rm",
            f'''for path in "$@"; do
  [ "$path" != "{self.reader}" ] || [ ! -e "$HOME/stuck" ] || exit 1
done
exec {shutil.which("rm")} "$@"''',
        )
        self.write(self.home / "stuck", "")
        output = self.uninstall("false", ["false"], status=1)
        for problem in (
            f"No pude borrar {self.reader}",
            "el interruptor de Plasma",
            "quedó a medias",
        ):
            self.assertIn(problem, output)
        self.assertTrue(plasma.exists() and self.state.exists() and self.reader.exists())
        (self.home / "stuck").unlink()
        self.assertIn("quedó desinstalado", self.uninstall("false", ["false"]))
        self.assertFalse(plasma.exists() or self.state.exists() or self.reader.exists())

    # Plasma keeps its switch in a file, and it cannot be changed while the home has "stuck".
    def plasma(self, switch: str) -> None:
        self.program("plasmashell", "exit 0")
        self.write(self.home / "plasma", switch)
        self.program("kreadconfig6", 'cat "$HOME/plasma"')
        self.program(
            "kwriteconfig6",
            '[ ! -e "$HOME/stuck" ] || exit 1\nfor value; do :; done\necho "$value" '
            '>"$HOME/plasma"',
        )

    # Without Plasma nothing was installed, and the files with those names are of the user.
    def test_the_files_of_plasma_of_the_user_stay(self) -> None:
        launcher = self.home / ".local/share/blindtext/plasma/orca"
        drop_in = self.home / ".config/systemd/user/plasma-kaccess.service.d/blindtext.conf"
        for path in (launcher, drop_in):
            self.write(path, "mine")
        self.uninstall("false", ["false"])
        self.assertEqual({launcher.read_text(), drop_in.read_text()}, {"mine"})
        # with Plasma they are not replaced, and the switch does not point to them
        self.plasma("false")
        for name in ("plasma-orca", "plasma-kaccess.conf"):
            self.write(self.package / name, "new")
        script = self.home / "plasma.sh"
        self.write(
            script,
            f'''. "{self.package}/recorded-files.sh"
. "{self.package}/plasma-session.sh"
"$1"_plasma_switch "{self.package}"
''',
        )
        self.run_script(script, "install", status=1)
        self.assertEqual((self.home / "plasma").read_text(), "false")
        launcher.unlink()
        drop_in.unlink()
        self.run_script(script, "install", status=0)
        self.assertEqual({launcher.read_text(), drop_in.read_text()}, {"new"})
        self.write(drop_in, "changed")
        self.run_script(script, "remove", status=0)
        self.assertEqual((launcher.exists(), drop_in.read_text()), (False, "changed"))
        # an installation without a record only owns the files that it published
        drop_in.unlink()
        self.run_script(script, "install", status=0)
        (self.home / ".config/blindtext/plasma-files").unlink()
        shutil.copy(PLASMA.parent / "orca", launcher)
        # a file that cannot be read now leaves no half of a record
        self.fail_program("sha256sum", 2)
        shutil.copy(PLASMA.parent / "plasma-kaccess.conf", drop_in)
        self.run_script(script, "remove", status=1)
        self.assertFalse((self.home / ".config/blindtext/plasma-files").exists())
        drop_in.write_text("new")
        self.run_script(script, "remove", status=0)
        self.assertEqual((launcher.exists(), drop_in.read_text()), (False, "new"))

    # The switch that was on comes back on, although it was turned off meanwhile.
    def test_the_switch_of_plasma_comes_back(self) -> None:
        note = self.home / ".config/blindtext/plasma-before"
        self.plasma("false")
        self.program("orca", "exit 0")
        self.write(note, "true\n")
        self.write(self.home / "stuck", "")
        self.assertIn("el interruptor de Plasma", self.uninstall("false", ["1"], status=1))
        self.assertTrue(note.exists())
        (self.home / "stuck").unlink()
        self.uninstall("false", ["1"])
        self.assertEqual((self.home / "plasma").read_text().strip(), "true")
        self.assertFalse(note.exists())

    # A note of Plasma that says nothing is not an account without a reader.
    def test_an_unknown_switch_of_plasma_keeps_the_reader(self) -> None:
        self.write(self.home / ".config/blindtext/plasma-before", "")
        self.assertIn("No desinstalé nada", self.uninstall("false", ["false"], status=1))
        self.assert_reader_stays()

    # What had changed goes back, and a reader that is not there is not said to work.
    def test_a_failed_removal_puts_the_switches_back(self) -> None:
        self.program("cinnamon", "exit 0")
        self.write(self.home / ".config/blindtext/cinnamon-antes", "false\n")
        self.write(self.home / "locked", "")
        self.assertIn("sigue funcionando", self.uninstall("false", ["false"], status=1))
        self.assertEqual((self.home / "cinnamon-switch").read_text().strip(), "true")
        self.program(
            "systemctl",
            """[ "$2" != is-active ] || { [ -e "$HOME/asked" ] && echo failed || echo active; }
touch "$HOME/asked" """,
        )
        output = self.uninstall("false", ["false"], status=1)
        self.assertIn("no volvió a arrancar", output)
        self.assertIn("orca --replace", output)

    # The settings of an editor that cannot be read are left pending with their copy.
    def test_the_settings_of_an_editor_are_left_pending(self) -> None:
        copy = self.home / ".config/blindtext/vscode-before/.config/Code/User/settings.json"
        settings = self.home / ".config/Code/User/settings.json"
        self.write(copy, "{}\n")
        self.write(settings, '{"editor.accessibilitySupport": ')
        self.assertIn("los ajustes de VS Code", self.uninstall("false", ["false"], status=1))
        self.assertTrue(copy.exists() and self.state.exists())
        self.write(settings, '{"editor.accessibilitySupport": "on"}')
        self.assertIn("quedó desinstalado", self.uninstall("false", ["false"]))
        self.assertFalse(copy.exists())

    # The access to the keyboard is taken back, and what fails is tried again.
    def test_the_access_to_the_keyboard_is_taken_back(self) -> None:
        access = self.home / ".config/blindtext/keyboard-access"
        self.write(access, "prepared\n")
        self.program(
            "id",
            '[ "$1" = -u ] && echo 1000 || { [ "$1" = -nG ] && echo "ana blindtext" || echo ana; }',
        )
        self.program("getent", "echo blindtext:x:999:")
        self.program("sudo", '[ ! -e "$HOME/denied" ] || exit 1\necho "$*" >>"$HOME/sudo"')
        self.write(self.home / "denied", "")
        self.assertIn("el permiso del teclado", self.uninstall("false", ["false"], status=1))
        self.assertTrue(access.exists())
        (self.home / "denied").unlink()
        self.uninstall("false", ["false"])
        self.assertFalse(access.exists())
        orders = (self.home / "sudo").read_text()
        self.assertIn("gpasswd -d ana blindtext", orders)
        # there is no rule in this computer, so there is nothing to remove
        self.assertNotIn("rm ", orders)
        # with the rule of an installation, and nobody else in the group, it goes away too
        rule = self.computer / "etc/udev/rules.d/90-blindtext-input.rules"
        self.write(rule, "rule")
        noted = f"{hashlib.sha256(b'rule').hexdigest()}  -\n"
        self.write(self.computer / "var/lib/blindtext/keyboard-rule", noted)
        self.program("getent", '[ "$1" = passwd ] || echo blindtext:x:999:ana')
        self.write(access, "prepared\n")
        self.uninstall("false", ["false"])
        self.assertIn("90-blindtext-input.rules", (self.home / "sudo").read_text())

    # The voice of the login screen goes away with the reader, or is left to try again.
    def test_the_voice_of_the_login_screen_goes_away(self) -> None:
        note = self.computer / "usr/local/libexec/blindtext-login/accounts"
        account = str(os.getuid())
        self.write(note, f"7{account}\n")
        self.uninstall("false", ["false"])
        self.assertFalse((self.home / "sudo").exists())
        self.write(note, f"computer\n{account}\n")
        self.program("sudo", '[ ! -e "$HOME/denied" ] || exit 1\necho "$*" >>"$HOME/sudo"')
        self.write(self.home / "denied", "")
        self.assertIn("la pantalla de ingreso", self.uninstall("false", ["false"], status=1))
        (self.home / "denied").unlink()
        self.uninstall("false", ["false"])
        orders = (self.home / "sudo").read_text()
        self.assertIn(f"install-login-reader.sh disable {account}", orders)

    # A launcher of Plasma that stays also keeps what is needed to try again.
    def test_a_launcher_that_stays_is_left_pending(self) -> None:
        plasma = self.home / ".config/blindtext/plasma-before"
        launcher = self.home / ".local/share/blindtext/plasma/orca"
        self.write(launcher, (PLASMA.parent / "orca").read_text())
        self.program(
            "rm",
            f'''for path in "$@"; do
  [ "$path" != "{launcher}" ] || [ ! -e "$HOME/stuck" ] || exit 1
done
exec {shutil.which("rm")} "$@"''',
        )
        self.write(self.home / "stuck", "")
        for before in ("true\n", None):
            if before:
                self.write(plasma, before)
                self.program("orca", "exit 0")
            else:
                plasma.unlink()
            output = self.uninstall("false", ["false", "false", "1"], status=1)
            self.assertIn("el interruptor de Plasma", output)
            self.assertEqual(plasma.exists(), before is not None)
            self.assertTrue(launcher.exists() and self.state.exists())
        (self.home / "stuck").unlink()
        self.uninstall("false", ["false", "false", "1"])
        self.assertFalse(launcher.exists() or self.state.exists())


class CinnamonMenuTests(ScriptTests):
    # An account of Cinnamon that already has an extension of its own.
    def setUp(self) -> None:
        super().setUp()
        self.enabled = self.home / "enabled"
        self.write(self.enabled, "['other@somebody']\n")
        self.copied = self.home / ".local/share/cinnamon/extensions/blindtext-menu@blindtext"
        self.program("cinnamon", "exit 0")
        self.program(
            "gsettings",
            """case "$1" in
  get) cat "$HOME/enabled" ;;
  set) echo "$4" > "$HOME/enabled" ;;
esac""",
        )
        source = DEBIAN.parent / "cinnamon/blindtext-menu@blindtext"
        self.script = self.home / "menu.sh"
        self.write(
            self.script,
            f""". '{DEBIAN / "cinnamon-menu.sh"}'
case $1 in install) install_menu_extension '{source}' ;; *) remove_menu_extension '{source}' ;; esac
""",
        )

    # The extension is added once, and removing it leaves the one of the user.
    def test_the_extension_comes_and_goes(self) -> None:
        for _ in range(2):
            self.run_script(self.script, "install", status=0)
            self.assertEqual(
                self.enabled.read_text(), "['other@somebody', 'blindtext-menu@blindtext']\n"
            )
        self.assertEqual(
            sorted(path.name for path in self.copied.iterdir()), ["extension.js", "metadata.json"]
        )
        self.run_script(self.script, "remove", status=0)
        self.assertEqual(self.enabled.read_text(), "['other@somebody']\n")
        self.assertFalse(self.copied.exists())

    # The folder of somebody else is not touched, and what the user added to this one stays.
    def test_only_the_files_of_the_package_go_away(self) -> None:
        self.write(self.copied / "metadata.json", '{"name": "Mine"}')
        self.run_script(self.script, "install", status=1)
        self.run_script(self.script, "remove", status=0)
        self.assertEqual((self.copied / "metadata.json").read_text(), '{"name": "Mine"}')
        (self.copied / "metadata.json").unlink()
        self.copied.rmdir()
        self.run_script(self.script, "install", status=0)
        self.write(self.copied / "notes", "mine")
        self.run_script(self.script, "remove", status=0)
        self.assertEqual([path.name for path in self.copied.iterdir()], ["notes"])

    # A code that somebody has changed is not deleted, and a first copy that fails leaves nothing.
    def test_a_changed_extension_stays(self) -> None:
        self.fail_program("install", 1)
        self.run_script(self.script, "install", status=1)
        self.assertFalse(self.copied.exists())
        self.fail_program("install", 9)
        self.run_script(self.script, "install", status=0)
        self.write(self.copied / "extension.js", "mine")
        self.run_script(self.script, "remove", status=0)
        self.assertEqual((self.copied / "extension.js").read_text(), "mine")

    # An update that cannot copy leaves the extension that worked.
    def test_a_copy_that_fails_leaves_the_extension(self) -> None:
        self.run_script(self.script, "install", status=0)
        package = self.home / "new"
        for name in ("extension.js", "metadata.json"):
            self.write(package / name, "newer")
        source = str(DEBIAN.parent / "cinnamon/blindtext-menu@blindtext")
        self.write(self.script, self.script.read_text().replace(source, str(package)))
        before = contents(self.copied)
        self.fail_program("install", 1)
        self.run_script(self.script, "install", status=1)
        # the copy was tried, and both files are still the ones of before
        self.assertEqual((self.home / "count").read_text().strip(), "1")
        self.assertEqual(contents(self.copied), before)

    # The two files change together, or none of them does.
    def test_a_failed_publication_mixes_nothing(self) -> None:
        self.run_script(self.script, "install", status=0)
        package = self.home / "new"
        for name in ("extension.js", "metadata.json"):
            self.write(package / name, "newer")
        script = self.script.read_text().replace(
            str(DEBIAN.parent / "cinnamon/blindtext-menu@blindtext"), str(package)
        )
        self.write(self.script, script)
        before = contents(self.copied)
        for failure in (1, 2):
            self.fail_program("mv", failure)
            with self.subTest(failure=failure):
                self.run_script(self.script, "install", status=1)
                self.assertEqual(contents(self.copied), before)
        self.run_script(self.script, "install", status=0)
        self.assertEqual(set(contents(self.copied).values()), {b"newer"})

    # What the user keeps beside the extension, with any name, is not a copy of the installer.
    def test_the_copies_of_the_user_stay(self) -> None:
        self.run_script(self.script, "install", status=0)
        names = "metadata.json.old", "metadata.json.new", "extension.js.new"
        own = {name: name.encode() for name in names}
        for name in own:
            self.write(self.copied / name, name)
        for failure in (2, 9):
            self.fail_program("mv", failure)
            self.run_script(self.script, "install", status=0 if failure == 9 else 1)
            self.assertLessEqual(own.items(), contents(self.copied).items())
        self.run_script(self.script, "remove", status=0)
        self.assertEqual(contents(self.copied), own)

    # The file of before cannot go back, so its only copy stays and is told.
    def test_a_copy_that_cannot_go_back_is_told(self) -> None:
        self.run_script(self.script, "install", status=0)
        before = (self.copied / "metadata.json").read_text()
        self.program(
            "mv",
            f"""count=$(($(cat "$HOME/count" 2>/dev/null || echo 0) + 1))
echo "$count" > "$HOME/count"
[ "$count" -eq 1 ] || exit 1
exec {shutil.which("mv")} "$@\"""",
        )
        output = self.run_script(self.script, "install", status=1)
        kept = Path(output.split("quedó en ")[1].split("\n")[0].rstrip("."))
        self.assertEqual(kept.read_text(), before)

    # A copy made by hand, or one whose name or description the user has changed, is of the user.
    def test_an_extension_of_the_user_is_not_replaced(self) -> None:
        source = DEBIAN.parent / "cinnamon/blindtext-menu@blindtext"
        shutil.copytree(source, self.copied)
        self.write(self.copied / "extension.js", "mine")
        self.run_script(self.script, "install", status=1)
        self.run_script(self.script, "remove", status=0)
        self.assertEqual((self.copied / "extension.js").read_text(), "mine")
        shutil.copy(source / "extension.js", self.copied)
        self.run_script(self.script, "install", status=0)
        metadata = (self.copied / "metadata.json").read_text() + "\n"
        self.write(self.copied / "metadata.json", metadata)
        self.run_script(self.script, "remove", status=0)
        self.assertEqual((self.copied / "metadata.json").read_text(), metadata)

    # The notes of the version before only had the sum of the code.
    def test_a_note_from_before_is_understood(self) -> None:
        self.run_script(self.script, "install", status=0)
        note = self.home / ".config/blindtext/cinnamon-menu"
        self.write(note, note.read_text().splitlines(keepends=True)[0])
        self.run_script(self.script, "install", status=0)
        self.assertEqual(len(note.read_text().splitlines()), 2)
        # that note says nothing of the other file, which the user may have changed
        self.write(note, note.read_text().splitlines(keepends=True)[0])
        metadata = (self.copied / "metadata.json").read_text()
        self.write(self.copied / "metadata.json", metadata + "\n")
        self.run_script(self.script, "install", status=1)
        self.assertEqual((self.copied / "metadata.json").read_text(), metadata + "\n")
        self.write(self.copied / "metadata.json", metadata)
        self.run_script(self.script, "remove", status=0)
        self.assertFalse(self.copied.exists())

    # A cut note does not say that the files are the installed ones, and unreadable files are not
    # the same as the installed ones either.
    def test_a_cut_note_deletes_nothing(self) -> None:
        self.run_script(self.script, "install", status=0)
        note = self.home / ".config/blindtext/cinnamon-menu"
        whole = note.read_text()
        files = [self.copied / name for name in ("extension.js", "metadata.json")]
        self.program(
            "cksum",
            f"""[ ! -e "$HOME/broken-cksum" ] || exit 1
exec {shutil.which("cksum")} "$@\"""",
        )
        for path in files:
            self.write(path, "mine")
        cases = ("", True, 0), ("", False, 0), ("12", False, 0), (whole, True, 1)
        for text, broken, status in cases:
            with self.subTest(text=text, broken=broken):
                self.write(note, text)
                (self.home / "broken-cksum").unlink(missing_ok=True)
                if broken:
                    self.write(self.home / "broken-cksum", "")
                output = self.run_script(self.script, "remove", status=status)
                self.assertEqual("está cortado" in output, status == 0)
                self.assertEqual([path.read_text() for path in files], ["mine", "mine"])
        # the files of the package are known without the note
        (self.home / "broken-cksum").unlink()
        source = DEBIAN.parent / "cinnamon/blindtext-menu@blindtext"
        shutil.copytree(source, self.copied, dirs_exist_ok=True)
        self.write(note, "")
        self.run_script(self.script, "remove", status=0)
        self.assertFalse(self.copied.exists())

    # A list that was never written has its own form.
    def test_an_empty_list_is_understood(self) -> None:
        self.write(self.enabled, "@as []\n")
        self.run_script(self.script, "install", status=0)
        self.assertEqual(self.enabled.read_text(), "['blindtext-menu@blindtext']\n")

    # Without Cinnamon nothing is written.
    def test_other_desktops_are_left_alone(self) -> None:
        (self.programs / "cinnamon").unlink()
        self.run_script(self.script, "install", status=0)
        self.assertFalse(self.copied.exists())


class KeyboardAccessTests(ScriptTests):
    # An account and a rule that these programs keep in files.
    def setUp(self) -> None:
        super().setUp()
        self.rule, self.members = self.home / "rule", self.home / "members"
        self.write(self.members, "")
        self.write(self.home / "source", "rule")
        self.program(
            "id",
            """[ ! -e "$HOME/broken-id" ] || exit 1
case "$1" in -un) echo ana ;;
  *) echo "ana $(grep -qx ana "$HOME/members" && echo blindtext)" ;; esac""",
        )
        self.program(
            "getent",
            """[ ! -e "$HOME/broken-getent" ] || exit 1
[ "$1" != passwd ] || { echo "eva:x:8:$(cat "$HOME/own-group" 2>/dev/null || echo 7):::"; exit; }
echo "blindtext:x:9:$(paste -sd, "$HOME/members")" """,
        )
        self.program(
            "sudo",
            """case "$1" in
  install) cp "$5" "$HOME/rule" ;;
  usermod) grep -qx ana "$HOME/members" || echo ana >>"$HOME/members" ;;
  gpasswd) grep -vx ana "$HOME/members" >"$HOME/rest"; mv "$HOME/rest" "$HOME/members" ;;
  udevadm) [ ! -e "$HOME/broken-udev" ] ;;
  rm) for path; do :; done
    case "$path" in */keyboard-rule) rm -f "$path" ;; *) rm -f "$HOME/rule" ;; esac ;;
  sh) exec "$@" ;;
esac""",
        )
        for tool in ("paste", "grep", "cp", "mv", "rm", "cat", "mkdir", "dirname"):
            if not (self.programs / tool).exists():
                (self.programs / tool).symlink_to(shutil.which(tool))
        self.script = self.home / "keyboard.sh"
        self.write(
            self.script,
            f""". '{DEBIAN / "own-keyboard.sh"}'
keyboard_rule="$HOME/rule"
keyboard_rule_note="$HOME/shared/keyboard-rule"
older_keyboard_rules="$older_keyboard_rules
$(printf rule | sha256sum | cut -d ' ' -f 1)"
case $1 in
  prepare) prepare_own_keyboard "$HOME/source" ;;
  undo) prepare_own_keyboard "$HOME/source" && undo_own_keyboard ;;
  *) remove_own_keyboard ;;
esac
""",
        )

    def state(self) -> tuple[list[str], bool]:
        return self.members.read_text().split(), self.rule.exists()

    # Whatever was there before the installation is there after the uninstall.
    def test_only_what_was_added_goes_away(self) -> None:
        for members, rule in (
            ([], False),
            ([], True),
            (["ana"], False),
            (["ana"], True),
            (["eva"], True),
        ):
            with self.subTest(members=members, rule=rule):
                self.write(self.members, "".join(f"{name}\n" for name in members))
                self.rule.unlink(missing_ok=True)
                if rule:
                    self.write(self.rule, "own")
                self.run_script(self.script, "prepare", status=0)
                self.assertEqual(
                    self.state(), (sorted({*members, "ana"}, key=lambda name: name != "eva"), True)
                )
                self.run_script(self.script, "remove", status=0)
                # the rule that others in the group still use stays
                self.assertEqual(self.state(), (members, rule))

    # A user who was in the group left it, and a later installation adds them again.
    def test_a_repair_joins_the_note_of_before(self) -> None:
        note = self.home / ".config/blindtext/keyboard-access"
        self.write(note, " rule\n")
        self.write(self.rule, "rule")
        self.write(self.members, "eva\n")
        self.run_script(self.script, "undo", status=0)
        self.assertEqual(self.state(), (["eva"], True))
        self.assertEqual(note.read_text().split(), ["rule"])
        self.run_script(self.script, "prepare", status=0)
        self.assertEqual(self.state(), (["eva", "ana"], True))
        self.write(self.members, "ana\n")
        self.run_script(self.script, "remove", status=0)
        self.assertEqual(self.state(), ([], False))
        self.assertFalse(note.exists())

    # The rule is of all the accounts: it goes away with the last one, whoever installed it. A
    # rule that somebody has changed stays.
    def test_the_last_account_removes_the_rule(self) -> None:
        note = self.home / ".config/blindtext/keyboard-access"
        for first, changed in (("ana", False), ("eva", False), ("eva", True)):
            with self.subTest(first=first, changed=changed):
                self.write(self.members, "")
                self.run_script(self.script, "prepare", status=0)
                other = note.read_text()
                # the other account joins, and only finds the rule
                self.write(self.members, "ana\neva\n")
                self.write(note, other if first == "ana" else "member\n")
                if changed:
                    self.write(self.rule, "mine")
                self.run_script(self.script, "remove", status=0)
                self.assertEqual(self.state(), (["eva"], True))
                # now the script is the one of the account that is left
                self.write(self.members, "ana\n")
                self.write(note, "member\n" if first == "ana" else other)
                self.run_script(self.script, "remove", status=0)
                self.assertEqual(self.state(), ([], changed))
                self.rule.unlink(missing_ok=True)
                (self.home / "shared/keyboard-rule").unlink(missing_ok=True)

    # An installation from before left no note for all the accounts. The rule that the
    # administrator put in its place stays, and nothing says later that it was installed.
    def test_a_changed_rule_without_its_note_stays(self) -> None:
        note = self.home / ".config/blindtext/keyboard-access"
        cases = ("prepared", "mine"), (" member rule", "mine"), ("prepared", "rule")
        for kept, text in cases:
            stays = text == "mine"
            with self.subTest(kept=kept, text=text):
                self.write(self.members, "ana\n")
                self.write(self.rule, text)
                self.write(note, f"{kept}\n")
                output = self.run_script(self.script, "remove", status=0)
                self.assertEqual(self.state(), ([], stays))
                self.assertEqual("no es como la instala" in output, stays)
                self.assertFalse((self.home / "shared/keyboard-rule").exists() or note.exists())

    # Two accounts take turns, so that the rule never goes away behind the one that has just come.
    def test_an_account_waits_for_the_other_one(self) -> None:
        folder = os.open(self.rule.parent, os.O_RDONLY)
        self.addCleanup(os.close, folder)
        fcntl.flock(folder, fcntl.LOCK_EX)
        # it says that the turn is of somebody else, and then waits for it
        lock = shutil.which("flock")
        found = self.home / "turn-taken"
        self.program("flock", f"""{lock} -n -x 8 || echo taken >"{found}"\nexec {lock} "$@\"""")
        with ThreadPoolExecutor() as pool:
            waiting = pool.submit(self.run_script, self.script, "prepare", status=0)
            try:
                limit = time.monotonic() + 20
                while not found.exists() and not waiting.done() and time.monotonic() < limit:
                    time.sleep(0.01)
                self.assertTrue(found.exists(), "nobody waited for the turn")
                self.assertEqual((waiting.done(), self.state()), (False, ([], False)))
            finally:
                fcntl.flock(folder, fcntl.LOCK_UN)
            waiting.result()
        self.assertEqual(self.state(), (["ana"], True))

    # An account that has the group as its own still needs the rule.
    def test_a_group_may_have_members_that_it_does_not_name(self) -> None:
        self.write(self.home / "own-group", "9")
        self.run_script(self.script, "prepare", status=0)
        self.run_script(self.script, "remove", status=0)
        self.assertEqual(self.state(), ([], True))

    # A preparation that fails at its last step leaves nothing.
    def test_a_preparation_that_fails_is_taken_back(self) -> None:
        self.write(self.home / "broken-udev", "")
        self.run_script(self.script, "prepare", status=1)
        self.assertEqual(self.state()[0], [])
        (self.home / "broken-udev").unlink()
        self.run_script(self.script, "remove", status=0)
        self.assertEqual(self.state(), ([], False))

    # The rule is deleted, and the system still has to forget it.
    def test_a_reload_that_fails_is_tried_again(self) -> None:
        self.run_script(self.script, "prepare", status=0)
        note = self.home / ".config/blindtext/keyboard-access"
        shared = self.home / "shared/keyboard-rule"
        self.write(self.home / "broken-udev", "")
        for _ in range(2):
            self.run_script(self.script, "remove", status=1)
            self.assertEqual(self.state(), ([], False))
            self.assertTrue(note.exists() and shared.exists())
        (self.home / "broken-udev").unlink()
        self.run_script(self.script, "remove", status=0)
        self.assertFalse(note.exists() or shared.exists())

    # What cannot be known is not taken for an answer.
    def test_a_question_without_answer_deletes_nothing(self) -> None:
        self.write(self.members, "eva\n")
        self.run_script(self.script, "prepare", status=0)
        self.write(self.home / "broken-id", "")
        self.run_script(self.script, "remove", status=1)
        self.assertEqual(self.state(), (["eva", "ana"], True))
        (self.home / "broken-id").unlink()
        self.write(self.home / "broken-getent", "")
        self.run_script(self.script, "remove", status=1)
        self.assertEqual(self.state(), (["eva"], True))
        (self.home / "broken-getent").unlink()
        self.run_script(self.script, "remove", status=0)
        self.assertEqual(self.state(), (["eva"], True))


class InstallerTests(ScriptTests):
    # Prepare a package, and an account without Orca where the version before is reading.
    def setUp(self) -> None:
        super().setUp()
        self.package = self.home / "package"
        self.package.mkdir()
        for path in (
            DEBIAN / "instalar.sh",
            DEBIAN / "orca-sesion.sh",
            DEBIAN / "vscode-accessibility.py",
            PLASMA,
        ):
            shutil.copy(path, self.package)
        for name in (
            "own-keyboard.sh",
            "session-autostart.sh",
            "session-start.sh",
            "thunar-view.sh",
            "desinstalar.sh",
        ):
            shutil.copy(DEBIAN / name, self.package)
        shutil.copy(DEBIAN.parent / "autostart/blindtext-session.desktop", self.package)
        shutil.copy(DEBIAN / "cinnamon-menu.sh", self.package)
        shutil.copy(DEBIAN / "recorded-files.sh", self.package)
        shutil.copy(DEBIAN / "voices.sh", self.package)
        shutil.copy(DEBIAN / "login-voice.sh", self.package)
        shutil.copy(DEBIAN / "sound-server.sh", self.package)
        self.isolate_sessions(self.package / "orca-sesion.sh")
        self.isolate_computer(self.package)
        self.write(self.package / "90-blindtext-input.rules", "rule")
        self.write(
            self.package / "package-platform.sh",
            """package_release() { echo debian13; }
package_fits() { [ "$1" = "$2" ]; }
""",
        )
        self.write(
            self.package / "package-dependencies.sh",
            """select_package_dependencies() {
  distribution=Debian; package_manager=apt; requirements=; optional=
}
missing_packages() { :; }
runtime_package_installed() { return 1; }
""",
        )
        self.write(self.package / "package-release.txt", "debian13")
        self.reader = self.home / ".local/bin/blindtext"
        config = self.home / ".config"
        self.installed = [
            self.reader,
            config / "systemd/user/blindtext.service",
            config / "autostart/blindtext-autostart.desktop",
        ]
        for path in self.installed:
            self.write(path, "old", mode=0o755)
            self.write(self.package / path.name, "new", mode=0o755)
        self.write(self.package / "blindtext-generico", "new", mode=0o755)
        self.write(self.home / "service", "active\n")
        self.write(self.home / "process", "7\n")
        self.write(self.home / "gnome", "false\n")
        self.program("gnome-shell", "exit 0")
        self.program("pgrep", "exit 1")
        self.program("gdbus", "exit 1")
        self.program(
            "gsettings",
            """case "$1" in
  get) cat "$HOME/gnome" ;;
  set) echo "$4" > "$HOME/gnome" ;;
esac""",
        )
        self.manager("start")

    # A service manager that remembers the reader. RESTART says what a restart does.
    def manager(self, restart: str, reload: str = "exit 0") -> None:
        self.program(
            "systemctl",
            f"""start() {{ echo active >"$HOME/service"; echo 8 >"$HOME/process"; }}
shift
case "$1 $2 $3" in
  is-active*) cat "$HOME/service" ;;
  "show -p MainPID") cat "$HOME/process" ;;
  "show -p NRestarts") echo 0 ;;
  daemon-reload*) {reload} ;;
  "disable --now "*) echo inactive >"$HOME/service"; echo 0 >"$HOME/process" ;;
  restart*) {restart} ;;
esac""",
        )

    def install(self, status: int, display: str = "", answers: str = "") -> str:
        installer = self.package / "instalar.sh"
        return self.run_script(installer, status=status, answers=answers, DISPLAY=display)

    # A Debian where PulseAudio has the sound card. PLAN is what apt would do.
    def use_pulseaudio(self, plan: str = "Remv pulseaudio [17]\nInst pipewire-audio") -> None:
        for name in ("pulse-package", "pulse-process"):
            self.write(self.home / name, "")
        self.write(self.home / "plan", f"{plan}\n")
        self.write(
            self.package / "package-dependencies.sh",
            """select_package_dependencies() {
  distribution=Debian; package_manager=apt; requirements=pipewire; optional=
}
runtime_package_installed() { [ "$1" != pulseaudio ] || [ -e "$HOME/pulse-package" ]; }
missing_packages() {
  [ ! -e "$HOME/other" ] || printf ' other'
  case "$*" in *pipewire-audio*) [ ! -e "$HOME/pulse-package" ] || printf ' pipewire-audio' ;; esac
}
download_runtime_packages() { [ ! -e "$HOME/no-download" ]; }
install_runtime_packages() {
  echo "install $*" >>"$HOME/orders"
  [ ! -e "$HOME/offline" ] || return 1
  case "$*" in
    *pulseaudio*) : >"$HOME/pulse-package" ;;
    *) rm "$HOME/pulse-package" ;;
  esac
}
""",
        )
        self.program("apt-get", 'cat "$HOME/plan"')
        self.program(
            "pgrep",
            """case "$*" in
  *pulseaudio) [ -e "$HOME/pulse-process" ] ;;
  *) exit 1 ;;
esac""",
        )
        self.program("pkill", 'echo "kill $4" >>"$HOME/orders"; rm "$HOME/pulse-process"')
        self.program("wpctl", '[ ! -e "$HOME/mute" ]')
        self.program("pulseaudio", '[ "$1" = --check ] && [ -e "$HOME/pulse-process" ]')
        self.manager('echo reader >>"$HOME/orders"; start')
        services = self.programs / "services"
        (self.programs / "systemctl").rename(services)
        self.program(
            "systemctl",
            f"""case "$2 $3" in
  "is-active pipewire-pulse.service") echo inactive ;;
  "start "* | "stop "*) echo "$2 $3" >>"$HOME/orders" ;;
  *) exec {services} "$@" ;;
esac""",
        )

    # Where the change of sound is noted until it ends.
    @property
    def sound_change(self) -> Path:
        return self.home / ".config/blindtext/pulseaudio-packages"

    def orders(self) -> list[str]:
        path = self.home / "orders"
        return path.read_text().splitlines() if path.exists() else []

    def assert_installed(self, version: str, process: int) -> None:
        self.assertEqual({path.read_text() for path in self.installed}, {version})
        self.assertEqual((self.home / "service").read_text(), "active\n")
        self.assertEqual((self.home / "process").read_text(), f"{process}\n")

    def test_an_update_replaces_the_reader(self) -> None:
        self.assertIn("blindtext quedó instalado", self.install(0))
        self.assert_installed("new", 8)

    # The manager does not even load the new unit, so the reader never stopped.
    def test_a_reader_that_never_stopped_stays(self) -> None:
        self.manager("start", reload="exit 1")
        self.assertIn("Volví a la versión que tenías", self.install(1))
        self.assert_installed("old", 7)

    # What the user made in the place of the program is kept, and what changed after it stays.
    def test_the_program_of_the_user_is_kept(self) -> None:
        output = self.install(0)
        copies = [
            Path(line.split("Lo guardé en ")[1].rstrip("."))
            for line in output.splitlines()
            if "Lo guardé en " in line
        ]
        self.assertEqual([path.read_text() for path in copies], ["old"] * 3)
        # another installation knows its own files
        self.assertNotIn("Lo guardé en ", self.install(0))
        unit = self.installed[1]
        unit.write_text("mine")
        self.write(self.home / "gnome", "true\n")
        output = self.run_script(self.package / "desinstalar.sh", status=0)
        self.assertIn(f"lo dejo: {unit}", output)
        # the second removal is not one of an installation from before
        self.run_script(self.package / "desinstalar.sh", "--forzar", status=0)
        self.assertEqual([path.exists() for path in self.installed], [False, True, False])
        self.assertEqual(unit.read_text(), "mine")

    # The version before left no record of its files, and it is not of the user.
    def test_a_version_without_a_record_is_replaced(self) -> None:
        self.write(self.home / ".config/blindtext/orca-antes", "false\n")
        unit, start = self.installed[1:]
        # the service of the last versions without a record, which had no pause between its attempts
        service = (ROOT / "project_data/systemd/blindtext.service").read_text().splitlines(True)
        later = ("# A reader that fails again", "RestartSteps=", "RestartMaxDelaySec=")
        unit.write_text("".join(line for line in service if not line.startswith(later)))
        output = self.install(0)
        # nobody published that start nor that program, so they may be of the user
        self.assertEqual(output.count("Lo guardé en "), 2)
        for own in (start, self.reader):
            self.assertIn(f"Lo guardé en {own}.propio.", output)
        self.assert_installed("new", 8)
        self.run_script(self.package / "desinstalar.sh", status=0)
        self.assertFalse([path for path in self.installed if path.exists()])

    # Each thing goes back as it was: a link as a link, and nothing where there was nothing.
    def test_a_failed_update_gives_back_each_kind_of_file(self) -> None:
        unit, start = self.installed[1:]
        self.manager('grep -q old "$HOME/.local/bin/blindtext" && start || exit 1')
        for target in (self.home / "gone", self.home / "own-unit", None):
            unit.unlink(missing_ok=True)
            if target:
                unit.symlink_to(target)
            if target and target.name == "own-unit":
                target.write_text("mine")
            before = contents(self.home / ".config/systemd"), contents(self.reader.parent)
            with self.subTest(target=target):
                self.assertIn("Volví a la versión", self.install(1))
                after = contents(self.home / ".config/systemd"), contents(self.reader.parent)
                self.assertEqual(after, before)
                self.assertEqual(start.read_text(), "old")

    # A first installation that fails leaves the files of the user, with Orca speaking.
    def test_a_first_installation_that_fails_leaves_nothing(self) -> None:
        self.program("orca", "exit 0")
        self.program("gdbus", 'echo "(uint32 1,)"')
        self.reader.unlink()
        self.installed[1].unlink()
        start = self.installed[2]
        start.chmod(0o600)
        self.write(self.home / "service", "inactive\n")
        for failure in ("install", "systemctl"):
            if failure == "install":
                self.fail_program("install", 1)
            else:
                (self.programs / "install").unlink()
                (self.programs / "install").symlink_to(shutil.which("install"))
                self.manager("exit 1")
            with self.subTest(failure=failure):
                self.assertIn("Tus archivos están como antes", self.install(1))
                self.assertEqual((start.read_text(), start.stat().st_mode & 0o777), ("old", 0o600))
                left = [*self.reader.parent.iterdir(), *self.installed[1].parent.iterdir()]
                self.assertEqual([path.name for path in left if path.is_file()], [])

    # What the preparation changed besides the program goes back too.
    def test_a_first_installation_that_fails_undoes_the_settings(self) -> None:
        self.program("orca", "exit 0")
        self.program("gdbus", 'echo "(uint32 1,)"')
        for path in self.installed:
            path.unlink()
        self.write(self.home / "service", "inactive\n")
        self.program(
            "gsettings",
            """file="$HOME/gnome"
case "$*" in *toolkit-accessibility*) file="$HOME/toolkit" ;; esac
case "$1" in
  get) cat "$file" ;;
  set) echo "$4" > "$file" ;;
esac""",
        )
        self.write(self.home / "toolkit", "false\n")
        editor = self.home / ".config/Code/User/settings.json"
        self.write(editor, '{"mine": 1}\n')
        for name in ("libRHVoice.so.5", "libRHVoice_core.so.10", "libonnxruntime.so", "LEEME.txt"):
            self.write(self.package / "voices" / name, "voice")
        self.write(self.package / "voices/RHVoice-language-Spanish/language.info", "voice")
        self.fail_program("install", 6)
        self.assertIn("Tus archivos están como antes", self.install(1))
        self.assertEqual((self.home / "toolkit").read_text(), "false\n")
        self.assertEqual(editor.read_text(), '{"mine": 1}\n')
        for left in (".local/lib/blindtext", ".local/share/blindtext/voces", "BlindText"):
            self.assertFalse((self.home / left).exists(), left)

    # A program of the user is not a reader that was closed, so Orca starts in the next session.
    def test_a_program_of_the_user_is_not_a_closed_reader(self) -> None:
        self.program("orca", "exit 0")
        self.program("gdbus", 'echo "(uint32 1,)"')
        for path in self.installed[1:]:
            path.unlink()
        self.write(self.reader, "mine")
        self.reader.chmod(0o755)
        self.write(self.home / "service", "inactive\n")
        self.manager("exit 1")
        unit = self.installed[1]
        hidden = self.home / ".config/autostart/orca-autostart.desktop"
        # neither is the program with a service that leads nowhere
        for target in (None, self.home / "gone"):
            if target:
                unit.symlink_to(target)
            with self.subTest(target=target):
                self.assertIn("Tus archivos están como antes", self.install(1))
                self.assertEqual(self.reader.read_text(), "mine")
                self.assertEqual(unit.is_symlink(), target is not None)
                self.assertFalse(hidden.exists() and "X-BlindText" in hidden.read_text())

    # The entry of Xfce is of the user, so it is told that the reader does not start there.
    def test_an_entry_of_the_user_in_xfce_is_told(self) -> None:
        starter = self.home / ".local/share/blindtext/session-start.sh"
        self.write(starter, "mine")
        self.program("xfce4-session", "exit 0")
        self.program("sudo", "exit 0")
        self.write(self.home / "gnome", "false\n")
        output = self.install(0)
        self.assertIn("En Xfce blindtext no va a arrancar solo", output)
        self.assertEqual(starter.read_text(), "mine")

    # Wherever the copy fails, the files are the ones before.
    def test_a_copy_that_fails_leaves_the_version_before(self) -> None:
        for failure in (1, 2, 3):
            self.fail_program("install", failure)
            with self.subTest(failure=failure):
                self.assertIn("Volví a la versión que tenías", self.install(1))
                self.assert_installed("old", 8)

    # The disk is full: neither the new version nor the old one can be written, and the reader that
    # still runs is the only voice.
    def test_a_reader_whose_files_cannot_come_back_goes_on(self) -> None:
        self.fail_program("install", 2)
        self.program(
            "cp",
            f'''for path in "$@"; do
  case "$path" in */bin/blindtext.??????) exit 1 ;; esac
done
exec {shutil.which("cp")} "$@"''',
        )
        output = self.install(1)
        self.assertIn("Dejo encendido el blindtext que tenías", output)
        self.assertEqual((self.home / "service").read_text(), "active\n")
        self.assertEqual((self.home / "process").read_text(), "7\n")
        self.assertTrue(self.installed[2].exists())
        saved = Path(output.split("Quedó guardada en ")[1].split("\n")[0].rstrip("."))
        self.addCleanup(shutil.rmtree, saved, ignore_errors=True)
        self.assertEqual((saved / "blindtext").read_text(), "old")

    def test_a_version_that_does_not_start_is_replaced(self) -> None:
        self.manager(
            """grep -q old "$HOME/.local/bin/blindtext" && start || echo failed >"$HOME/service" """
        )
        self.assertIn("blindtext no arrancó", self.install(1))
        self.assert_installed("old", 8)

    # A reader that the user had closed comes back in the next session, and Orca speaks in this one.
    def test_a_closed_reader_keeps_its_start(self) -> None:
        self.write(self.home / "service", "inactive\n")
        self.program("orca", "exit 0")
        self.program("gdbus", 'echo "(uint32 1,)"')
        self.fail_program("install", 1)
        self.assertIn("que estaba cerrada", self.install(1))
        self.assertEqual({path.read_text() for path in self.installed}, {"old"})
        self.assertEqual((self.home / "service").read_text(), "inactive\n")
        self.assertIn(
            "X-BlindText=true", (self.home / ".config/autostart/orca-autostart.desktop").read_text()
        )

    # Plasma does not answer the first time, and it is asked again in the next installation.
    def test_a_failed_question_to_plasma_is_asked_again(self) -> None:
        self.program("plasmashell", "exit 0")
        self.program("kwriteconfig6", "exit 0")
        for name in ("plasma-orca", "plasma-kaccess.conf"):
            self.write(self.package / name, "")
        note = self.home / ".config/blindtext/plasma-before"
        self.program("kreadconfig6", "exit 1")
        self.assertIn("el interruptor de lector de pantalla de Plasma", self.install(0))
        self.assertFalse(note.exists())
        self.write(note, "")
        self.program("kreadconfig6", "echo false")
        self.install(0)
        self.assertEqual(note.read_text(), "false\n")

    # Nobody else can speak, so whatever is left of the reader is not stopped.
    def test_the_reader_only_stops_when_orca_reads(self) -> None:
        self.manager("""echo 9 >"$HOME/process"; exit 1""")
        self.assertIn("Dejo encendido el blindtext que tenías", self.install(1))
        self.assert_installed("old", 9)
        self.write(self.home / "process", "7\n")
        self.program("orca", "exit 0")
        self.program("gdbus", 'echo "(uint32 1,)"')
        self.assertIn("Orca está en marcha de nuevo", self.install(1))
        self.assertEqual((self.home / "service").read_text(), "inactive\n")

    # The setting of the desktop fails before anything of the reader changes.
    def test_a_locked_setting_changes_nothing(self) -> None:
        self.program("gsettings", "echo false")
        self.assertIn("No pude activar", self.install(1))
        self.assert_installed("old", 7)

    # Cinnamon gives no keys to a reader, so its user gets the access once, and only with a
    # password.
    def test_cinnamon_gives_the_access_to_the_keyboard(self) -> None:
        self.program("cinnamon", "exit 0")
        self.program("sudo", '[ ! -e "$HOME/denied" ] || exit 1\necho "$*" >>"$HOME/sudo"')
        self.write(self.home / "denied", "")
        self.assertIn("No instalé nada", self.install(1))
        self.assert_installed("old", 7)
        (self.home / "denied").unlink()
        output = self.install(0)
        self.assertIn("reiniciá la computadora", output)
        orders = (self.home / "sudo").read_text()
        self.assertIn("usermod -aG blindtext", orders)
        self.assertIn("/etc/udev/rules.d/90-blindtext-input.rules", orders)
        self.assertTrue((self.home / ".config/blindtext/keyboard-access").exists())

    # The login screen of Linux Mint gets its voice, and without the password it stays as it was.
    # Xfce gives no keys to a reader and has no switch for it.
    def test_xfce_starts_the_reader(self) -> None:
        entry = self.home / ".config/autostart/blindtext-session.desktop"
        starter = self.home / ".local/share/blindtext/session-start.sh"
        self.install(0)
        self.assertIn(f'Exec="{starter}"\n', entry.read_text())
        self.assertIn("OnlyShowIn=XFCE;KDE;", entry.read_text())
        self.program("xfce4-session", "exit 0")
        self.program("sudo", 'echo "$*" >>"$HOME/sudo"')
        self.write(self.home / "gnome", "false\n")
        self.install(0)
        self.assertIn("usermod -aG blindtext", (self.home / "sudo").read_text())
        self.run_script(self.package / "desinstalar.sh", status=0)
        self.assertFalse(entry.exists() or starter.exists())

    # Thunar only tells its files in the list with details, and it gets its view back.
    def test_thunar_shows_a_view_that_can_be_read(self) -> None:
        self.program("thunar", "exit 0")
        self.program(
            "xfconf-query",
            """setting=$HOME/xfconf$4
case "$5" in
  "") [ ! -e "$HOME/broken-xfconf" ] || exit 1
    cat "$setting" 2>/dev/null && exit
    echo "Property \\"$4\\" does not exist on channel \\"thunar\\"." >&2
    exit 1 ;;
  -r) rm "$setting" ;;
  *) mkdir -p "$HOME/xfconf"; echo "$9" >"$setting" ;;
esac""",
        )
        last, default = (self.home / "xfconf" / name for name in ("last-view", "default-view"))
        for before, fixed in (("ThunarIconView", None), (None, "ThunarCompactView")):
            for path, view in ((last, before), (default, fixed)):
                path.unlink(missing_ok=True)
                if view:
                    self.write(path, f"{view}\n")
            for _ in range(2):
                self.install(0)
            self.assertEqual(last.read_text(), "ThunarDetailsView\n")
            self.assertEqual(
                default.exists() and default.read_text(), "ThunarDetailsView\n" if fixed else False
            )
            self.run_script(self.package / "desinstalar.sh", status=0)
            for path, view in ((last, before), (default, fixed)):
                self.assertEqual(path.read_text().strip() if path.exists() else None, view)
        # a question without an answer changes nothing, and the note waits for one
        note = next((self.home / ".config/blindtext").glob("thunar*"), None)
        self.assertIsNone(note)
        self.write(self.home / "broken-xfconf", "")
        self.assertIn("No pude cambiar la vista de Thunar", self.install(0))
        self.assertEqual(default.read_text(), "ThunarCompactView\n")
        (self.home / "broken-xfconf").unlink()
        self.install(0)
        self.write(self.home / "broken-xfconf", "")
        self.run_script(self.package / "desinstalar.sh", status=1)
        (self.home / "broken-xfconf").unlink()
        # neither does a note that cannot be read
        self.program(
            "sed",
            f"""case "$*" in *thunar-before) exit 1 ;; esac
exec {shutil.which("sed")} "$@\"""",
        )
        self.run_script(self.package / "desinstalar.sh", status=1)
        self.assertEqual(default.read_text(), "ThunarDetailsView\n")
        (self.programs / "sed").unlink()
        (self.programs / "sed").symlink_to(shutil.which("sed"))
        self.run_script(self.package / "desinstalar.sh", status=0)
        self.assertEqual(default.read_text(), "ThunarCompactView\n")

    # A default that the installation did not change, or that the user fixed later, is not lost.
    def test_thunar_keeps_the_view_that_the_user_fixed(self) -> None:
        self.program("thunar", "exit 0")
        self.program(
            "xfconf-query",
            """setting=$HOME/xfconf$4
case "$5" in
  "") cat "$setting" 2>/dev/null && exit
    echo "Property \\"$4\\" does not exist on channel \\"thunar\\"." >&2
    exit 1 ;;
  -r) rm "$setting" ;;
  *) mkdir -p "$HOME/xfconf"; echo "$9" >"$setting" ;;
esac""",
        )
        default = self.home / "xfconf/default-view"
        for before in (None, "void"):
            for chosen, installs in (("ThunarDetailsView", 1), ("ThunarCompactView", 2)):
                default.unlink(missing_ok=True)
                if before:
                    self.write(default, f"{before}\n")
                self.install(0)
                self.write(default, f"{chosen}\n")
                if installs == 2:
                    self.install(0)
                self.run_script(self.package / "desinstalar.sh", status=0)
                with self.subTest(before=before, chosen=chosen):
                    self.assertEqual(default.read_text(), f"{chosen}\n")

    # In Plasma its own switch starts the reader, unless nobody prepared it.
    def test_plasma_keeps_its_switch(self) -> None:
        self.program("systemctl", 'echo "$*" >>"$HOME/orders"')
        orders = self.home / "orders"
        script = self.package / "session-start.sh"
        drop_in = self.home / ".config/systemd/user/plasma-kaccess.service.d/blindtext.conf"
        self.write(drop_in, "")
        self.run_script(script, status=0, XDG_CURRENT_DESKTOP="KDE")
        self.assertFalse(orders.exists())
        self.run_script(script, status=0, XDG_CURRENT_DESKTOP="XFCE", DISPLAY=":0")
        expected = [
            "import-environment DISPLAY",
            "import-environment XDG_CURRENT_DESKTOP",
            "start --wait blindtext.service",
        ]
        self.assertEqual(orders.read_text().splitlines(), [f"--user {order}" for order in expected])

    # The switch of GNOME wakes Orca at once, and two readers would speak.
    def test_an_orca_that_the_installation_woke_is_closed(self) -> None:
        for was_reading in (False, True):
            orca = subprocess.Popen([shutil.which("sleep"), "60"], env={"DISPLAY": ":0"})
            self.addCleanup(orca.wait)
            self.addCleanup(orca.kill)
            condition = "true" if was_reading else '[ "$(cat "$HOME/gnome")" = true ]'
            orca_only = 'case "$*" in *pulseaudio) exit 1 ;; esac'
            self.program("pgrep", f"{orca_only}\n{condition} && echo {orca.pid} || exit 1")
            self.write(self.home / "gnome", "false\n")
            # from a console nobody knows of which screen it is
            self.install(0)
            self.assertIsNone(orca.poll())
            self.write(self.home / "gnome", "false\n")
            self.install(0, display=":0")
            if was_reading:
                self.assertIsNone(orca.poll())
            else:
                self.assertEqual(orca.wait(timeout=5), -signal.SIGTERM)

    def test_mint_speaks_on_its_login_screen(self) -> None:
        self.program("slick-greeter", "exit 0")
        self.program("sudo", '[ ! -e "$HOME/denied" ] || exit 1\necho "$*" >>"$HOME/sudo"')
        self.write(self.home / "denied", "")
        self.assertIn("Sigue como estaba", self.install(0))
        (self.home / "denied").unlink()
        self.assertNotIn("Sigue como estaba", self.install(0))
        [order] = (self.home / "sudo").read_text().splitlines()
        self.assertRegex(order, rf"install-login-reader.sh enable \S+ {os.getuid()}$")

    # PulseAudio sounds until PipeWire is there, and the reader starts after them.
    def test_pipewire_takes_the_sound_of_pulseaudio(self) -> None:
        self.use_pulseaudio()
        self.assertIn("en lugar de PulseAudio", self.install(0, answers="\n"))
        self.assertEqual(
            self.orders(),
            [
                "install pipewire-audio",
                "start pipewire.service",
                "stop pulseaudio.socket",
                "kill pulseaudio",
                "start pipewire-pulse.socket",
                "reader",
            ],
        )
        self.assert_installed("new", 8)
        (self.home / "orders").unlink()
        self.assertNotIn("PulseAudio", self.install(0))
        self.assertEqual(self.orders(), ["reader"])

    # The user may keep PulseAudio, and nothing else goes with it. The account stays as it was.
    def test_pulseaudio_stays_unless_the_change_is_clean(self) -> None:
        self.use_pulseaudio()
        # an input that ends, and an answer without its Enter, are not a yes
        for answers in ("no\n", "", "no", "\x1b\n"):
            self.assertIn("No instalé blindtext", self.install(1, answers=answers))
        self.write(self.home / "no-download", "")
        self.assertIn("No pude guardar los paquetes", self.install(1, answers="\n"))
        (self.home / "no-download").unlink()
        plan = "Remv pulseaudio-module-bluetooth [17]\nRemv some-desktop [4]\n"
        self.write(self.home / "plan", plan)
        self.assertIn("sacar también: some-desktop\n", self.install(1))
        self.program("apt-get", "exit 100")
        self.assertIn("sudo apt update", self.install(1))
        self.assertEqual(self.orders(), [])
        self.program("apt-get", 'echo "Remv pulseaudio [17]"')
        self.write(self.home / "offline", "")
        self.assertIn("No se pudieron instalar los paquetes", self.install(1, answers="\n"))
        self.assert_installed("old", 7)
        self.assertTrue((self.home / "pulse-process").exists())

    # Two packages together may take away what one alone does not, so apt is asked for all of them.
    def test_the_whole_installation_is_looked_at(self) -> None:
        self.use_pulseaudio()
        self.write(self.home / "other", "")
        self.program(
            "apt-get",
            """echo "Remv pulseaudio [17]"
case "$*" in *other*pipewire-audio*) echo "Remv some-desktop [4]" ;; esac""",
        )
        self.assertIn("sacar también: some-desktop\n", self.install(1, answers="\n"))
        self.assertFalse((self.home / "orders").exists())

    # A PipeWire without sound does not leave the account with the new reader.
    def test_a_sound_that_does_not_come_installs_nothing(self) -> None:
        self.use_pulseaudio()
        self.write(self.home / "mute", "")
        # PulseAudio runs again when its service starts
        manager = self.programs / "systemctl"
        text = manager.read_text()
        again = 'echo "$2 $3" >>"$HOME/orders"; : >"$HOME/pulse-process"'
        woken = f'  "start pulseaudio.socket") {again} ;;\n'
        manager.write_text(text.replace('  "start "*', woken + '  "start "*', 1))
        output = self.install(1, answers="\n")
        self.assertIn("No pude pasar el sonido a PipeWire", output)
        self.assertEqual({path.read_text() for path in self.installed}, {"old"})
        # the sound of before is there again for the other reader
        self.assertIn("volví a poner PulseAudio", output)
        self.assertTrue((self.home / "pulse-package").exists())
        self.assertEqual(self.orders()[-2:], ["start pulseaudio.socket", "reader"])
        self.assertFalse(self.sound_change.exists())

    # Without the way back, the next run looks at the sound again although no process is left.
    def test_a_sound_that_was_lost_is_looked_at_again(self) -> None:
        self.use_pulseaudio()
        self.write(self.home / "mute", "")
        self.program("pkill", 'rm "$HOME/pulse-process"; : >"$HOME/offline"')
        self.assertIn("no pude volver a poner PulseAudio", self.install(1, answers="\n"))
        self.assertTrue(self.sound_change.exists())
        self.assertIn("No pude pasar el sonido a PipeWire", self.install(1, answers="\n"))
        (self.home / "mute").unlink()
        self.install(0)
        self.assertFalse(self.sound_change.exists())

    # What was made in Debian 13 also works in Ubuntu and Mint, and never the other way round.
    def test_a_package_fits_the_systems_with_its_libraries(self) -> None:
        script = self.home / "fits.sh"
        self.write(script, f'. {DEBIAN / "package-platform.sh"}\npackage_fits "$1" "$2"\n')
        for target, local, fits in (
            ("debian13", "debian13", True),
            ("debian13", "linuxmint27", True),
            ("debian13", "ubuntu26.04", True),
            ("debian13", "fedora45", False),
            ("ubuntu26.04", "debian13", False),
            ("unknown", "debian13", False),
        ):
            with self.subTest(target=target, local=local):
                self.run_script(script, target, local, status=0 if fits else 1)


class PackageTests(ScriptTests):
    # Prepare the files that the package takes, and another package from before.
    def setUp(self) -> None:
        super().setUp()
        for tool in ("diff", "du", "gzip", "tar"):
            (self.programs / tool).symlink_to(shutil.which(tool))
        self.program("uname", '[ "$1" = -s ] && echo Linux || echo x86_64')
        self.root = self.home / "root"
        shutil.copytree(ROOT / "project_data", self.root / "project_data")
        shutil.copytree(ROOT / "recursos/udev", self.root / "recursos/udev")
        for name in ("package-linux.sh", "lib/publish_package.sh", "lib/voice_files.sh"):
            (self.root / "scripts/lib").mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / "scripts" / name, self.root / "scripts" / name)
        platform = self.root / "project_data/debian/package-platform.sh"
        self.write(platform, "package_release() { echo debian13; }\n")
        self.write(self.root / "VERSION", "1.0")
        for folder in ("release", "generico/release"):
            self.write(self.root / "target" / folder / "blindtext", "new", mode=0o755)
        self.reader = self.root / "target/release/blindtext"
        self.voices = self.home / "voice-libraries"
        for name in VOICE_FILES:
            self.write(self.voices / name, name)
        self.list_voices()
        self.output = self.home / "packages"
        self.name = "blindtext-1.0-debian13-x86_64"
        self.write(self.output / self.name / "blindtext", "old")
        self.write(self.output / f"{self.name}.tar.gz", "old")
        # A folder of somebody else, with the name of a variable of the script.
        self.other = self.home / "other"
        self.write(self.other / "file", "kept")

    def build(self, status: int) -> str:
        output = self.run_script(
            self.root / "scripts/package-linux.sh",
            "--sin-compilar",
            "--salida",
            str(self.output),
            status=status,
            package_scratch=str(self.other),
        )
        self.assertEqual((self.other / "file").read_text(), "kept")
        return output

    # List the files of the voices, as their preparation does.
    def list_voices(self) -> None:
        script = self.home / "list.sh"
        self.write(script, f'. "{ROOT}/scripts/lib/voice_files.sh"\nlist_voice_files "$1"\n')
        self.run_script(script, str(self.voices), status=0)

    # The package takes only what the voices need of that folder, or says how to make it.
    def test_a_package_brings_what_the_voices_need(self) -> None:
        self.write(self.voices / "private.txt", "mine")
        self.write(self.voices / "RHVoice-language-Spanish/.notes", "mine")
        self.build(0)
        voices = contents(self.output / self.name / "voices")
        self.assertEqual(set(voices), {"LEEME.txt", *VOICE_FILES})
        before = contents(self.output)
        for name in VOICE_FILES:
            with self.subTest(name=name):
                self.write(self.voices / name, "changed")
                self.assertIn("prepare-voice-libraries.sh", self.build(2))
                (self.voices / name).unlink()
                self.list_voices()
                self.assertIn("prepare-voice-libraries.sh", self.build(2))
                self.write(self.voices / name, name)
                self.list_voices()
        self.assertEqual(contents(self.output), before)

    # The extension of Cinnamon goes whole, and what an editor left beside it does not go.
    def test_a_package_has_the_whole_extension(self) -> None:
        extension = self.root / "project_data/cinnamon/blindtext-menu@blindtext"
        self.write(extension / "extension.js~", "draft")
        self.build(0)
        packaged = contents(self.output / self.name / extension.name)
        self.assertEqual(set(packaged), {"extension.js", "metadata.json"})
        before = contents(self.output)
        (extension / "extension.js").unlink()
        self.build(1)
        self.assertEqual(contents(self.output), before)

    # A library that changes while the reader is built is not published.
    def test_a_package_has_what_was_checked(self) -> None:
        before = contents(self.output)
        library = self.voices / VOICE_FILES[0]
        # the output folder is made after the check and before the copy
        self.program(
            "mkdir",
            f"""case "$*" in *packages*) : >'{library}' ;; esac
exec {shutil.which("mkdir")} "$@\"""",
        )
        self.assertIn("changed while", self.build(1))
        self.assertEqual(contents(self.output), before)

    # The same bytes behind a link, or with other permissions, are a change of somebody.
    def test_links_and_permissions_are_changes_too(self) -> None:
        self.build(0)
        self.build(0)
        folder = self.output / self.name
        copy = self.home / "copy"
        shutil.copy(folder / "LEEME.txt", copy)
        (folder / "LEEME.txt").unlink()
        (folder / "LEEME.txt").symlink_to(copy)
        self.assertIn("had changes", self.build(0))
        self.assertTrue((self.output / f"{self.name}.changed.2/LEEME.txt").is_symlink())
        (folder / "LEEME.txt").chmod(0o600)
        self.assertIn("had changes", self.build(0))
        mode = (self.output / f"{self.name}.changed.3/LEEME.txt").stat().st_mode & 0o777
        self.assertEqual(mode, 0o600)

    # Nobody writes to these pipes, and the packaging does not wait for them.
    def test_a_pipe_is_not_a_voice_file(self) -> None:
        self.build(0)
        before = contents(self.output)
        for name in (VOICE_FILES[0], "files.sha256"):
            path = self.voices / name
            kept = path.read_bytes()
            path.unlink()
            os.mkfifo(path)
            with self.subTest(name=name):
                self.assertIn("not complete", self.build(2))
                self.assertEqual(contents(self.output), before)
            path.unlink()
            path.write_bytes(kept)

    # A link that leads nowhere has its name all the same.
    def test_a_broken_link_is_not_replaced(self) -> None:
        self.build(0)
        gone = self.home / "gone"
        second = self.output / f"{self.name}.changed.2"
        second.symlink_to(gone)
        self.write(self.output / self.name / "notes.txt", "mine")
        self.assertIn("had changes", self.build(0))
        self.assertEqual(second.readlink(), gone)
        self.assertTrue((self.output / f"{self.name}.changed.3/notes.txt").exists())
        shutil.rmtree(self.output / self.name)
        (self.output / self.name).symlink_to(gone)
        self.assertIn("had changes", self.build(0))
        self.assertEqual((self.output / f"{self.name}.changed.4").readlink(), gone)
        self.assertEqual((self.output / self.name / "blindtext").read_text(), "new")

    def test_a_package_takes_the_place_of_the_one_before(self) -> None:
        self.build(0)
        self.assertEqual((self.output / self.name / "blindtext").read_text(), "new")
        self.assertNotEqual((self.output / f"{self.name}.tar.gz").read_bytes(), b"old")
        # nobody knows what the first folder was, and the second one is the package as it was made
        kept = self.output / f"{self.name}.changed.1"
        self.assertEqual((kept / "blindtext").read_text(), "old")
        self.build(0)
        self.assertEqual(len(list(self.output.iterdir())), 3)

    # What somebody added to the folder of a package is not lost with it.
    def test_a_folder_with_changes_is_kept(self) -> None:
        self.build(0)
        self.write(self.output / self.name / "notes.txt", "mine")
        self.assertIn("had changes", self.build(0))
        self.assertEqual((self.output / f"{self.name}.changed.2/notes.txt").read_text(), "mine")
        self.assertFalse((self.output / self.name / "notes.txt").exists())

    # Whatever fails, the package from before is whole and nothing else is left.
    def test_a_package_that_fails_leaves_the_one_before(self) -> None:
        before = contents(self.output)
        self.program("tar", "exit 1")
        self.build(1)
        self.assertEqual(contents(self.output), before)
        (self.programs / "tar").unlink()
        (self.programs / "tar").symlink_to(shutil.which("tar"))
        for failure in (1, 2, 3):
            self.fail_program("mv", failure)
            with self.subTest(failure=failure):
                self.assertIn("the previous one stays", self.build(1))
                self.assertEqual(contents(self.output), before)

    # Neither the new package nor the one before can be moved: that one is kept where it is.
    def test_the_package_before_is_never_lost(self) -> None:
        (self.home / "count").write_text("0")
        self.program(
            "mv",
            f'''count=$(($(cat "$HOME/count") + 1))
echo "$count" > "$HOME/count"
[ "$count" -eq 1 ] || exit 1
exec {shutil.which("mv")} "$@"''',
        )
        output = self.build(1)
        self.assertNotIn("the previous one stays", output)
        kept = Path(output.split("the previous package is in ")[1].split("\n")[0])
        self.assertEqual((kept / "blindtext").read_text(), "old")
        self.assertEqual((self.output / f"{self.name}.tar.gz").read_text(), "old")

    # A signal between the folder and its archive does not leave two versions.
    def test_a_signal_does_not_split_a_package(self) -> None:
        self.build(0)
        real = shutil.which("mv")
        for step in (1, 2, 3):
            (self.home / "count").write_text("0")
            self.program(
                "mv",
                f"""count=$(($(cat "$HOME/count") + 1))
echo "$count" > "$HOME/count"
{real} "$@" || exit 1
[ "$count" -ne {step} ] || kill -TERM "$PPID" """,
            )
            self.reader.write_text(f"new {step}")
            self.build(0)
            with tarfile.open(self.output / f"{self.name}.tar.gz") as archive:
                packed = archive.extractfile(f"{self.name}/blindtext").read()
            self.assertEqual((self.output / self.name / "blindtext").read_bytes(), packed)

    # Without the lock two publications could mix, so nothing is published.
    def test_a_package_needs_the_lock(self) -> None:
        before = contents(self.output)
        (self.programs / "flock").unlink()
        self.assertIn("flock is missing", self.build(1))
        self.assertEqual(contents(self.output), before)

    # A pipe that can be executed would hold whoever copies it.
    def test_a_pipe_is_not_a_program(self) -> None:
        before = contents(self.output)
        kept = self.reader.read_text()
        self.reader.unlink()
        os.mkfifo(self.reader, 0o700)
        self.assertIn("is missing", self.build(2))
        self.reader.unlink()
        self.write(self.reader, kept, mode=0o755)
        self.assertEqual(contents(self.output), before)

    # A folder in the place of the archive is not filled with it.
    def test_a_folder_is_not_an_archive(self) -> None:
        archive = self.output / f"{self.name}.tar.gz"
        archive.unlink()
        self.write(archive / "file", "kept")
        before = contents(self.output)
        self.assertIn("is a folder", self.build(1))
        self.assertEqual(contents(self.output), before)

    # The new folder cannot be taken away again: the one before is not put inside it.
    def test_a_new_folder_that_stays_is_not_mixed(self) -> None:
        (self.home / "count").write_text("0")
        self.program(
            "mv",
            f'''count=$(($(cat "$HOME/count") + 1))
echo "$count" > "$HOME/count"
[ "$count" -le 2 ] || exit 1
exec {shutil.which("mv")} "$@"''',
        )
        output = self.build(1)
        kept = Path(output.split("the previous package is in ")[1].split("\n")[0])
        self.assertEqual((kept / "blindtext").read_text(), "old")
        self.assertEqual((self.output / self.name / "blindtext").read_text(), "new")
        self.assertFalse((self.output / self.name / "previous").exists())


class DanielaTests(ScriptTests):
    # Prepare a reader that speaks, and a voice package whose tools always succeed.
    def setUp(self) -> None:
        super().setUp()
        self.package = self.home / "package"
        shutil.copytree(DEBIAN / "daniela", self.package)
        shutil.copy(DEBIAN / "recorded-files.sh", self.package)
        benchmark = self.package / "benchmark"
        for name in ("tool.py", "piper_benchmark", "blindtext-voice-check.service"):
            self.write(benchmark / name, "", mode=0o755)
        self.program(
            "python3",
            """case "$*" in
  *measure-piper-profile.py*)
    while [ "$1" != --output ]; do shift; done
    mkdir -p "$2" && : >"$2/measured.toml" ;;
esac""",
        )
        self.voice = self.home / "voice"
        self.write(self.voice, "daniela")
        self.write(
            self.home / ".local/bin/blindtext",
            """#!/bin/sh
[ ! -e "$HOME/locked" ] || exit 1
[ "$3" != voice ] || echo "$4" >"$HOME/voice"
""",
            mode=0o755,
        )
        self.service = self.home / "service"
        self.write(self.service, "active")

    # A service manager that remembers the reader. RESTART says what a restart does.
    def manager(self, restart: str) -> None:
        self.program(
            "systemctl",
            f"""shift
case "$1" in
  is-active) [ "$(cat "$HOME/service")" = active ] ;;
  is-failed) [ "$(cat "$HOME/service")" = failed ] ;;
  restart) {restart} ;;
esac""",
        )

    # Daniela cannot start, and the reader comes back with the voice that needs nothing else.
    def test_a_reader_that_does_not_start_with_daniela_speaks_again(self) -> None:
        self.manager("""case "$(cat "$HOME/voice")" in
    espeak) echo active >"$HOME/service" ;;
    *) echo failed >"$HOME/service"; exit 1 ;;
  esac""")
        output = self.run_script(self.package / "instalar.sh", status=1)
        self.assertIn("volvió a hablar con eSpeak", output)
        self.assertEqual(self.service.read_text().strip(), "active")

    # Removing the voice also starts a reader that had failed, but not one that was stopped.
    def test_removing_daniela_brings_back_a_failed_reader(self) -> None:
        self.manager('echo active >"$HOME/service"')
        for before, after in (("failed", "active"), ("active", "active"), ("inactive", "inactive")):
            self.write(self.service, before)
            self.assertIn("Listo", self.run_script(self.package / "desinstalar.sh", status=0))
            self.assertEqual(self.service.read_text().strip(), after)
        self.assertEqual(self.voice.read_text().strip(), "espeak")

    # A folder that somebody put in the place of a file is not of the voice.
    def test_a_folder_in_the_place_of_a_file_stays(self) -> None:
        self.manager("exit 0")
        state = ".local/state/blindtext/voices/es_AR-daniela-high"
        for place, status in (
            (".local/lib/blindtext/libonnxruntime.so", 0),
            (f"{state}/hardware_profile.toml", 1),
            (f"{state}/measured.toml", 1),
            (".config/systemd/user/blindtext-voice-check.service", 0),
        ):
            work = self.home / place / "work"
            self.write(work, "kept")
            with self.subTest(place=place):
                output = self.run_script(self.package / "desinstalar.sh", status=status)
                self.assertEqual(f"No pude borrar {self.home / place}" in output, status == 1)
                self.assertEqual(work.read_text(), "kept")
            shutil.rmtree(self.home / place)

    # A model that the user kept beside the voice is not of the package.
    def test_the_files_of_the_user_stay_beside_the_voice(self) -> None:
        self.manager("exit 0")
        voice = self.home / ".local/share/blindtext/voces/es_AR-daniela-high"
        for name in (
            "es_AR-daniela-high.onnx.json",
            "transmision/es_AR-daniela-high.encoder.onnx",
            "transmision/es_AR-daniela-high.decoder.onnx",
            "transmision/mine",
        ):
            self.write(voice / name, name)
        self.publish(*voice.rglob("*high*"))
        self.run_script(self.package / "desinstalar.sh", status=0)
        self.assertEqual(set(contents(voice)), {"transmision/mine"})
        (voice / "transmision/mine").unlink()
        self.run_script(self.package / "desinstalar.sh", status=0)
        self.assertFalse(voice.exists())

    # The library that the package of the reader brought is also of the other voices of Piper.
    def test_the_library_of_the_other_voices_stays(self) -> None:
        self.manager("exit 0")
        library = self.home / ".local/lib/blindtext/libonnxruntime.so"
        self.write(library, "library")
        self.publish(library)
        record = self.home / ".config/blindtext/voice-files"
        self.write(record, f"sum  {library}\n")
        self.run_script(self.package / "desinstalar.sh", status=0)
        self.assertTrue(library.exists())
        # the bytes that stay are from now on of the package of the reader
        line = subprocess.check_output(["sha256sum", library], text=True)
        self.assertIn(line, record.read_text().splitlines(keepends=True))
        # nobody knows whether the others need it, so it stays
        self.program(
            "grep",
            f"""[ "$1" != -qF ] || exit 2
exec {shutil.which("grep")} "$@\"""",
        )
        self.run_script(self.package / "desinstalar.sh", status=1)
        self.assertTrue(library.exists())
        record.unlink()
        (record.parent / "daniela-files").unlink()
        self.run_script(self.package / "desinstalar.sh", status=0)
        self.assertFalse(library.exists())

    # Take these files for the ones of a version that had no record.
    def publish(self, *paths: Path) -> None:
        older = "".join(
            f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}\n" for path in paths
        )
        self.write(self.package / "older-files", older)

    # Note a file as the installer of the voice does.
    def note(self, path: Path, package: str = "daniela") -> None:
        package = package if package == "openvino" else "daniela"
        with (self.home / f".config/blindtext/{package}-files").open("a") as record:
            record.write(subprocess.check_output(["sha256sum", path], text=True))

    # What the user left among the tools, or changed in one of them, is not of the voice.
    def test_the_files_beside_the_tools_stay(self) -> None:
        self.manager("exit 0")
        library = self.home / ".local/lib/blindtext"
        for recorded in (False, True):
            names = (
                "daniela/hardware_profile.py",
                "daniela/piper_benchmark",
                "openvino/libopenvino.so.2651",
                "openvino/libonnxruntime_providers_openvino_plugin.so",
                "libonnxruntime.so",
            )
            for name in (*names, "daniela/notes", "daniela/.daniela-stage-a/old", "openvino/mine"):
                self.write(library / name, name)
            expected = {"daniela/notes", "daniela/.daniela-stage-a/old", "openvino/mine"}
            if not recorded:
                # what some version published is known by its contents, and never by its name
                self.publish(*(library / name for name in names))
                for name in ("daniela/piper_benchmark", "openvino/libopenvino.so.2651"):
                    (library / name).write_text("mine")
                    expected.add(name)
            else:
                self.write(self.home / ".config/blindtext/daniela-files", "")
                self.write(self.home / ".config/blindtext/openvino-files", "")
                for name in names:
                    self.note(library / name, name.partition("/")[0])
                for name in ("daniela/hardware_profile.py", "openvino/libopenvino.so.2651"):
                    (library / name).write_text("mine")
                    expected.add(name)
            with self.subTest(recorded=recorded):
                # what stayed the first time is of the user, also after a reader that did not start
                self.manager("exit 1")
                self.run_script(self.package / "desinstalar.sh", status=1)
                self.manager("exit 0")
                for _ in range(2):
                    self.run_script(self.package / "desinstalar.sh", status=0)
                    self.assertEqual(set(contents(library)), expected)

    # The plugin may be in any folder, which does not stay in the way of the next installation.
    def test_the_folder_of_the_plugin_goes_away(self) -> None:
        self.manager("exit 0")
        folder = self.home / "other libraries/openvino"
        plugin, record = folder / "libopenvino.so.2651", ".config/blindtext/openvino-files"
        draft = self.home / f"{record}.new"
        for is_shared in (False, True):
            self.write(plugin, "plugin")
            self.write(self.home / record, "")
            self.write(draft, "mine")
            self.note(plugin, "openvino")
            if is_shared:
                self.write(folder / "mine", "mine")
            self.run_script(self.package / "desinstalar.sh", status=0)
            self.assertFalse(plugin.exists())
            self.assertEqual(folder.exists(), is_shared)
            # a file with the old name of a copy is not of the uninstaller
            self.assertEqual(draft.read_text(), "mine")

    # Without the plugin, what has the name of one of its files is of the user.
    def test_a_plugin_that_was_not_installed_is_not_removed(self) -> None:
        self.manager("exit 0")
        own = self.home / ".local/lib/blindtext/openvino/cache.json"
        self.write(own, "mine")
        self.run_script(self.package / "desinstalar.sh", status=0)
        self.assertEqual(own.read_text(), "mine")

    # The package of the reader and Daniela use one library, whoever comes or goes first.
    def test_the_shared_library_stays_for_the_other_one(self) -> None:
        self.manager("exit 0")
        library = self.home / ".local/lib/blindtext/libonnxruntime.so"
        source = self.home / "reader-voices"
        self.write(source / "RHVoice-language-Spanish/language.info", "language")
        for name in ("libRHVoice.so.5", "libRHVoice_core.so.10", "libonnxruntime.so", "LEEME.txt"):
            self.write(source / name, "of the reader")
        script = self.home / "voices-test.sh"
        self.write(
            script,
            f'. "{DEBIAN}/recorded-files.sh"\n. "{DEBIAN}/voices.sh"\n'
            f'"$1"_voice_support "{source}"\n',
        )
        orders = (("install", "daniela", "install"), ("daniela", "install"), ("install", "daniela"))
        for order in orders:
            for changed in (False, True):
                with self.subTest(order=order, changed=changed):
                    for step in order:
                        if step == "daniela":
                            self.write(library, "of Daniela")
                            self.write(self.home / ".config/blindtext/daniela-files", "")
                            self.note(library)
                        else:
                            self.run_script(script, step, status=0)
                    if changed:
                        library.write_text("mine")
                    self.run_script(self.package / "desinstalar.sh", status=0)
                    self.assertEqual(library.read_text(), "mine" if changed else "of Daniela")
                    self.run_script(script, "remove", status=0)
                    self.assertEqual(library.exists(), changed)
                    library.unlink(missing_ok=True)

    # A preference that cannot be written is told, and it is not a success.
    def test_a_removal_that_does_not_end_says_so(self) -> None:
        self.manager("exit 1")
        self.write(self.home / "locked", "")
        output = self.run_script(self.package / "desinstalar.sh", status=1)
        for problem in ("volver la preferencia", "El lector no arrancó", "quedó a medias"):
            self.assertIn(problem, output)


class VoiceSupportTests(ScriptTests):
    # A package with what the voices need, and the place of each thing in the account.
    def setUp(self) -> None:
        super().setUp()
        self.package = self.home / "package"
        for name in (
            "libRHVoice.so.5",
            "libRHVoice_core.so.10",
            "libonnxruntime.so",
            "RHVoice-language-Spanish/language.info",
            "LEEME.txt",
        ):
            self.write(self.package / name, f"new {name}")
        self.libraries = self.home / ".local/lib/blindtext"
        self.language = self.home / ".local/share/blindtext/voces/RHVoice-language-Spanish"
        self.folder = self.home / "BlindText"

    # Run one of the functions with the package.
    def support(self, action: str, status: int = 0, **environment: str) -> None:
        script = self.home / "voices-test.sh"
        self.write(
            script,
            f'. "{DEBIAN}/recorded-files.sh"\n. "{DEBIAN}/voices.sh"\n'
            f'{action}_voice_support "{self.package}"\n',
        )
        self.run_script(script, status=status, **environment)

    # An update replaces everything, and nothing of the version before stays in the language.
    def test_an_update_replaces_the_libraries(self) -> None:
        self.write(self.package / "RHVoice-language-Spanish/gone.fst", "old")
        self.write(self.package / "libRHVoice.so.5", "old")
        self.support("install")
        self.assertTrue((self.language / "gone.fst").exists())
        (self.package / "RHVoice-language-Spanish/gone.fst").unlink()
        self.write(self.package / "libRHVoice.so.5", "new libRHVoice.so.5")
        self.support("install")
        self.assertEqual(set(contents(self.language)), {"language.info"})
        self.assertEqual((self.libraries / "libRHVoice.so.5").read_text(), "new libRHVoice.so.5")
        self.assertEqual(
            set(contents(self.libraries)),
            {"libRHVoice.so.5", "libRHVoice_core.so.10", "libonnxruntime.so"},
        )
        self.assertEqual(set(contents(self.folder)), {"LEEME.txt"})

    # A folder that was there before stays, although it is empty, and the created ones go away.
    def test_the_folders_of_the_user_stay(self) -> None:
        self.write(self.package / "RHVoice-language-Spanish/deep/down/rules", "new")
        own = [self.folder, self.language / "mine/empty"]
        for folder in own:
            folder.mkdir(parents=True)
        for _ in range(2):
            for action in ("install", "install", "remove"):
                self.support(action)
            self.assertEqual([folder.is_dir() for folder in own], [True, True])
            self.assertFalse((self.language / "deep").exists() or self.libraries.exists())
        # an empty one that the user adds inside after the installation stays too
        self.support("install")
        later = self.language / "deep/later"
        later.mkdir()
        self.support("remove")
        self.assertTrue(later.is_dir() and not (self.language / "deep/down").exists())

    # An installation from before left no note of its folders, which are the ones of its files.
    def test_the_folders_of_an_old_installation_go_away(self) -> None:
        self.write(self.package / "RHVoice-language-Spanish/deep/down/rules", "new")
        for update in (False, True):
            with self.subTest(update=update):
                self.support("install")
                (self.home / ".config/blindtext/voice-folders").unlink()
                if update:
                    self.support("install")
                self.support("remove")
                for place in (self.libraries, self.language, self.language.parent, self.folder):
                    self.assertFalse(place.exists(), place)
                self.assertEqual(contents(self.home / ".config"), {})

    # The removal leaves the voices of the user, a changed note and the library of Daniela.
    def test_what_is_of_the_user_stays(self) -> None:
        self.support("install")
        self.support("remove")
        for place in (self.libraries, self.language, self.folder):
            self.assertFalse(place.exists(), place)
        self.support("install")
        self.write(self.folder / "Mateo.zip", "voice")
        self.write(self.folder / "LEEME.txt", "changed")
        self.write(self.libraries / "daniela/piper_benchmark", "")
        self.support("remove")
        self.assertEqual(set(contents(self.folder)), {"Mateo.zip", "LEEME.txt"})
        left = {"daniela/piper_benchmark", "libonnxruntime.so"}
        self.assertEqual(set(contents(self.libraries)), left)

    # A note and a dictionary of the user are not replaced by an installation, nor removed after it.
    def test_an_installation_replaces_nothing_of_the_user(self) -> None:
        names = ("userdict/mine.txt", "language.info")
        own = [
            self.folder / "LEEME.txt",
            *(self.language / name for name in names),
            self.libraries / "libRHVoice.so.5",
        ]
        # one with the same bytes, or a link to them, was there too
        same = self.libraries / "libonnxruntime.so"
        for text in ("mine", None):
            for path in own:
                [source] = self.package.rglob(path.name) if path.name != "mine.txt" else [None]
                self.write(path, text or (source.read_text() if source else "mine"))
            self.write(self.home / "elsewhere", (self.package / same.name).read_text())
            same.unlink(missing_ok=True)
            same.symlink_to(self.home / "elsewhere")
            before = [path.read_text() for path in (*own, same)]
            for action in ("remove", "install", "install", "remove", "remove"):
                self.support(action)
                self.assertEqual([path.read_text() for path in (*own, same)], before)
                self.assertTrue(same.is_symlink())
            self.assertEqual(set(contents(self.language)), set(names))
            self.assertEqual(set(contents(self.libraries)), {"libRHVoice.so.5", same.name})

    # Without knowing which files have to stay, none is removed.
    def test_a_list_that_cannot_be_read_removes_nothing(self) -> None:
        self.support("install")
        self.write(self.libraries / "daniela/piper_benchmark", "")
        places = (self.libraries, self.language, self.folder)
        before = [contents(place) for place in places]
        self.program("cut", "exit 1")
        for action in ("install", "remove"):
            self.support(action, status=1)
            self.assertEqual([contents(place) for place in places], before)
        (self.programs / "cut").unlink()
        (self.programs / "cut").symlink_to(shutil.which("cut"))
        self.support("remove")
        self.assertFalse(self.language.exists())

    # A pipe in the place of a file is of the user, and nobody waits for it.
    def test_a_pipe_does_not_hold_the_installation(self) -> None:
        self.libraries.mkdir(parents=True)
        os.mkfifo(self.libraries / "libRHVoice.so.5")
        for action in ("install", "remove"):
            self.support(action)
            self.assertTrue((self.libraries / "libRHVoice.so.5").is_fifo())

    # A file that cannot be read now is left with its note, and the next removal ends.
    def test_what_cannot_be_known_is_left_pending(self) -> None:
        self.support("install")
        record = self.home / ".config/blindtext/voice-files"
        lines = record.read_text()
        self.program("sha256sum", "exit 1")
        self.support("remove", status=1)
        self.assertEqual(record.read_text(), lines)
        self.assertTrue((self.language / "language.info").exists())
        (self.programs / "sha256sum").unlink()
        (self.programs / "sha256sum").symlink_to(shutil.which("sha256sum"))
        self.support("remove")
        self.assertFalse(record.exists() or self.language.exists() or self.libraries.exists())

    # An installation that is cut knows its files the next time, also if that one has others.
    def test_an_installation_that_is_cut_goes_on(self) -> None:
        self.fail_program("mv", 5)
        self.support("install", status=1)
        (self.programs / "mv").unlink()
        (self.programs / "mv").symlink_to(shutil.which("mv"))
        for name in contents(self.package):
            self.write(self.package / name, "newer")
        self.support("install")
        self.assertEqual(set(contents(self.language).values()), {b"newer"})
        self.support("remove")
        self.assertFalse(self.language.exists())

    # The reader does not follow a relative folder, so nothing is left there.
    def test_a_relative_folder_is_not_used(self) -> None:
        for action in ("install", "remove"):
            self.support(action, XDG_DATA_HOME="data")
            self.assertEqual(self.language.exists(), action == "install")
            self.assertFalse(Path("data").exists())

    # When every folder was there before, none of them is of the installation.
    def test_folders_that_were_all_there_stay(self) -> None:
        folders = {self.libraries, self.language, self.home / "BlindText"}
        folders |= {self.language / path.parent for path in self.language_files()}
        for installations in (1, 2):
            for folder in folders:
                folder.mkdir(parents=True, exist_ok=True)
            for _ in range(installations):
                self.support("install")
            self.support("remove")
            self.assertEqual([folder for folder in folders if not folder.is_dir()], [])

    # The files of the language that the package brings, from its folder.
    def language_files(self) -> list[Path]:
        source = self.package / self.language.name
        return [path.relative_to(source) for path in source.rglob("*") if path.is_file()]

    # A package without voices changes nothing, and a copy that fails is told.
    def test_a_package_may_come_without_voices(self) -> None:
        (self.package / "libonnxruntime.so").unlink()
        self.support("install", status=1)
        self.package = self.home / "nothing"
        shutil.rmtree(self.libraries)
        self.support("install")
        self.assertFalse(self.libraries.exists())


class AccessibilityScriptTests(ScriptTests):
    # Both programs change or none does: Orca with the libraries of another version proves nothing.
    def test_a_failure_leaves_the_version_before(self) -> None:
        prefix = self.home / ".local/opt/blindtext"
        self.program("uname", "echo Linux")
        for name in ("pkg-config", "ninja", "curl", "sha256sum", "tar"):
            self.program(name, "exit 0")
        for name in ("paste", "find", "python3"):
            (self.programs / name).unlink(missing_ok=True)
            (self.programs / name).symlink_to(shutil.which(name))
        self.program("awk", "echo sum")
        self.program(
            "meson",
            f"""case "$*" in
  "install "*atspi*) mkdir -p '{prefix}/lib'; echo new >'{prefix}/lib/atspi' ;;
  "install "*orca*) echo new >'{prefix}/orca' ;;
  "setup "*orca*) [ ! -e "$HOME/broken" ] ;;
esac""",
        )
        script = ROOT / "scripts/prepare-accessibility.sh"
        broken = self.home / "broken"
        broken.touch()
        output = self.run_script(script, status=1, shell="bash")  # noqa: S604 # the name of the interpreter
        self.assertNotIn("is missing", output)
        self.assertFalse(prefix.exists())
        self.write(prefix / "lib/atspi", "old")
        self.write(prefix / "orca", "old")
        for is_broken, expected in ((True, "old"), (False, "new\n")):
            broken.touch() if is_broken else broken.unlink()
            with self.subTest(is_broken=is_broken):
                status = 1 if is_broken else 0
                self.run_script(script, status=status, shell="bash")  # noqa: S604 # the name of the interpreter
                texts = [(prefix / name).read_text() for name in ("lib/atspi", "orca")]
                self.assertEqual(texts, [expected] * 2)
                self.assertEqual([path.name for path in prefix.parent.iterdir()], ["blindtext"])

    # What somebody has in that place is neither replaced nor lost.
    def test_a_file_in_the_place_of_the_folder_stays(self) -> None:
        self.program("uname", "echo Linux")
        for name in ("pkg-config", "ninja", "curl", "tar", "meson", "paste", "find", "awk"):
            self.program(name, 'echo "$0" >>"$HOME/used"')
        self.write(self.home / ".local/opt/blindtext", "mine")
        script = ROOT / "scripts/prepare-accessibility.sh"
        output = self.run_script(script, status=1, shell="bash")  # noqa: S604 # the name of the interpreter
        self.assertIn("is not a folder", output)
        self.assertEqual((self.home / ".local/opt/blindtext").read_text(), "mine")
        self.assertNotIn("meson", (self.home / "used").read_text())


class ServiceScriptTests(ScriptTests):
    # The uninstaller of the development service only says that it ended when it did.
    def test_each_step_of_the_removal_is_checked(self) -> None:
        script = ROOT / "scripts/install-service.sh"
        self.program("uname", "echo Linux")
        unit = self.home / ".config/systemd/user/blindtext.service"
        binary = self.home / ".local/bin/blindtext"
        source, source_unit = self.home / "built/blindtext", self.home / "built/unit"
        self.write(source, "reader", mode=0o755)
        self.write(source_unit, "unit")
        options = ("--binario", str(source), "--unidad", str(source_unit))
        for failing, status, remains in (
            ("disable", 1, True),
            ("daemon-reload", 1, False),
            ("none", 0, False),
        ):
            self.program("systemctl", "exit 0")
            self.run_script(script, *options, status=0)
            self.program("systemctl", f'[ "$2" != {failing} ]')
            with self.subTest(failing=failing):
                output = self.run_script(script, "--desinstalar", status=status)
                self.assertEqual("listo" in output, status == 0)
                self.assertEqual((unit.exists(), binary.exists()), (remains, remains))
                # what is left can be done later with the same order
                self.program("systemctl", "exit 0")
                if status:
                    self.run_script(script, "--desinstalar", status=0)
        self.run_script(script, *options, status=0)
        self.program("rm", "exit 1")
        self.assertIn("no se pudieron borrar", self.run_script(script, "--desinstalar", status=1))

    # A pipe that can be run is not a program, and nobody waits for who writes it.
    def test_a_pipe_is_not_installed(self) -> None:
        self.program("uname", "echo Linux")
        self.program("systemctl", "exit 0")
        source, unit = self.home / "pipe", self.home / "unit"
        os.mkfifo(source, 0o755)
        self.write(unit, "unit")
        options = ("--binario", str(source), "--unidad", str(unit))
        self.run_script(ROOT / "scripts/install-service.sh", *options, status=2)
        self.assertFalse((self.home / ".local/bin/blindtext").exists())

    # The package uses the same places, and its reader is not of this script.
    def test_the_reader_of_the_package_stays(self) -> None:
        script = ROOT / "scripts/install-service.sh"
        self.program("uname", "echo Linux")
        self.program("systemctl", "exit 0")
        binary = self.home / ".local/bin/blindtext"
        self.write(binary, "of the package", mode=0o755)
        self.assertIn("no se borró nada", self.run_script(script, "--desinstalar", status=1))
        self.assertEqual(binary.read_text(), "of the package")

    # A link to the same bytes is of somebody else, and nobody waits for a pipe.
    def test_only_files_are_removed(self) -> None:
        _, unit, command = self.prepare_update()
        self.run_script(*command, status=0)
        copy = self.home / "copy"
        shutil.copy(unit, copy)
        self.program("systemctl", 'echo "$*" >>"$HOME/orders"')
        for prepare in (lambda: unit.symlink_to(copy), lambda: os.mkfifo(unit)):
            unit.unlink()
            prepare()
            output = self.run_script(command[0], "--desinstalar", status=1)
            self.assertIn("no se borró nada", output)
        self.assertTrue(unit.is_fifo() and not (self.home / "orders").exists())

    # Neither the removal nor an update waits for a pipe, and the other files stay.
    @with_deadline(20)
    def test_a_pipe_does_not_hold_the_service(self) -> None:
        binary, unit, command = self.prepare_update()
        self.run_script(*command, status=0)
        record = self.home / ".local/state/blindtext/service-files"
        for pipe, arguments in (
            (record, ("--desinstalar",)),
            (record, command[1:]),
            (unit, command[1:]),
            (binary, command[1:]),
        ):
            kept = pipe.read_bytes()
            others = {path: path.read_bytes() for path in (binary, unit, record) if path != pipe}
            pipe.unlink()
            os.mkfifo(pipe)
            with self.subTest(pipe=pipe.name, arguments=arguments[0]):
                self.assertNotIn("listo", self.run_script(command[0], *arguments, status=1))
                self.assertTrue(pipe.is_fifo())
                self.assertEqual({path: path.read_bytes() for path in others}, others)
            pipe.unlink()
            pipe.write_bytes(kept)

    # Whatever step fails, an update leaves both files as they were.
    def test_an_update_that_fails_changes_nothing(self) -> None:
        script = ROOT / "scripts/install-service.sh"
        self.program("uname", "echo Linux")
        unit = self.home / ".config/systemd/user/blindtext.service"
        binary = self.home / ".local/bin/blindtext"
        source, source_unit = self.home / "built/blindtext", self.home / "built/unit"
        self.write(source, "new", mode=0o755)
        self.write(source_unit, "new")
        options = ("--binario", str(source), "--unidad", str(source_unit))
        for failing in ("enable", "daemon-reload", "install"):
            self.write(binary, "old", mode=0o755)
            self.write(unit, "old")
            self.program("systemctl", f'[ "$2" != {failing} ]')
            if failing == "install":
                self.fail_program("install", 2)
            with self.subTest(failing=failing):
                self.run_script(script, *options, status=1)
                self.assertEqual((binary.read_text(), unit.read_text()), ("old", "old"))
                left = [*binary.parent.iterdir(), *unit.parent.iterdir()]
                self.assertEqual(len(left), 2)

    # A link goes back as a link, also one that leads nowhere, and nothing is left without its
    # record.
    def test_a_link_goes_back_as_a_link(self) -> None:
        binary, unit, command = self.prepare_update()
        versioned = self.home / "versions/blindtext-1"
        self.write(versioned, "old", mode=0o755)
        for path, target in ((binary, versioned), (unit, self.home / "gone")):
            path.unlink()
            path.symlink_to(target)
        record = self.home / ".local/state/blindtext/service-files"
        self.program(
            "mv",
            f"""case "$*" in *service-files) exit 1 ;; esac
exec {shutil.which("mv")} "$@\"""",
        )
        refused = ("systemctl", '[ "$2" != enable ]')
        for program, body in (("mv", None), refused, ("sha256sum", "exit 1")):
            if body:
                (self.programs / "mv").unlink()
                (self.programs / "mv").symlink_to(shutil.which("mv"))
                self.program(program, body)
            with self.subTest(program=program):
                self.assertNotIn("listo", self.run_script(*command, status=1))
                self.assertEqual(binary.readlink(), versioned)
                self.assertEqual(unit.readlink(), self.home / "gone")
                self.assertFalse(record.exists())
                self.assertEqual(versioned.read_text(), "old")

    # Prepare an account with an old reader, and give the script with its options.
    def prepare_update(self) -> tuple[Path, Path, tuple[Path | str, ...]]:
        self.program("uname", "echo Linux")
        self.program("systemctl", "exit 0")
        unit = self.home / ".config/systemd/user/blindtext.service"
        binary = self.home / ".local/bin/blindtext"
        self.write(binary, "old", mode=0o755)
        self.write(unit, "old")
        self.write(self.home / "built/blindtext", "new", mode=0o755)
        self.write(self.home / "built/unit", "new")
        built = self.home / "built"
        options = ("--binario", str(built / "blindtext"), "--unidad", str(built / "unit"))
        return binary, unit, (ROOT / "scripts/install-service.sh", *options)

    # A signal between both files does not leave one of each version.
    def test_an_update_that_is_interrupted_goes_back(self) -> None:
        binary, unit, command = self.prepare_update()
        self.program(
            "mv",
            f"""{shutil.which("mv")} "$@"
[ -e "$HOME/sent" ] || {{ : >"$HOME/sent"; kill -TERM "$PPID"; }}""",
        )
        self.assertIn("quedó lo que había antes", self.run_script(*command, status=143))
        self.assertEqual((binary.read_text(), unit.read_text()), ("old", "old"))
        self.assertEqual(len([*binary.parent.iterdir(), *unit.parent.iterdir()]), 2)

    # A file that cannot go back is told, and its copy is not removed.
    def test_a_copy_that_cannot_go_back_stays(self) -> None:
        binary, _, command = self.prepare_update()
        self.program("systemctl", '[ "$2" != enable ]')
        self.program(
            "mv",
            f"""case "$*" in *blindtext.old.*) exit 1 ;; esac
{shutil.which("mv")} "$@" || exit 1""",
        )
        output = self.run_script(*command, status=1)
        self.assertNotIn("quedó lo que había antes", output)
        [copy] = binary.parent.glob("blindtext.old.*")
        self.assertEqual(copy.read_text(), "old")
        self.assertIn(str(copy), output)

    # A copy that another run could not put back stays, also with the same process number.
    def test_a_copy_of_another_run_stays(self) -> None:
        binary, _, command = self.prepare_update()
        self.program("install", "exit 1")
        script = self.home / "same-number.sh"
        self.write(
            script,
            """echo before >"$HOME/.local/bin/blindtext.old.$$"
exec sh "$@"
""",
        )
        self.run_script(script, *map(str, command), status=1)
        [copy] = binary.parent.glob("blindtext.old.*")
        self.assertEqual(copy.read_text(), "before\n")
        self.assertEqual(
            sorted(path.name for path in binary.parent.iterdir()), ["blindtext", copy.name]
        )

    # A removal that ends half way can be tried again, and what somebody has put there since stays.
    def test_half_a_removal_can_be_finished(self) -> None:
        binary, unit, command = self.prepare_update()
        for stuck, gone in ((binary, unit), (unit, binary)):
            for changed in (False, True):
                self.program("systemctl", "exit 0")
                self.run_script(*command, status=0)
                # a manager refuses to disable a unit that is not there
                orders = self.home / "orders"
                orders.unlink(missing_ok=True)
                refusal = f"[ \"$2\" != disable ] || [ -e '{unit}' ]"
                self.program("systemctl", f'echo "$2" >>"$HOME/orders"; {refusal}')
                self.program(
                    "rm",
                    f"""for path; do
  [ "$path" != '{stuck}' ] || [ -e "$HOME/free" ] || continue
  case "$path" in -*) ;; *) {shutil.which("rm")} -f -- "$path" ;; esac
done""",
                )
                (self.home / "free").unlink(missing_ok=True)
                with self.subTest(stuck=stuck.name, changed=changed):
                    self.run_script(command[0], "--desinstalar", status=1)
                    self.assertEqual((stuck.exists(), gone.exists()), (True, False))
                    self.write(self.home / "free", "")
                    if changed:
                        self.write(stuck, "mine")
                    self.run_script(command[0], "--desinstalar", status=int(changed))
                    self.assertEqual(stuck.exists(), changed)
                    if stuck == binary:
                        self.assertEqual(orders.read_text().split().count("disable"), 1)
                stuck.unlink(missing_ok=True)

    # A signal while the files go back does not lose the copy of the other one.
    def test_a_signal_does_not_cut_the_way_back(self) -> None:
        binary, unit, command = self.prepare_update()
        self.program("systemctl", '[ "$2" != daemon-reload ]')
        self.program(
            "mv",
            f"""{shutil.which("mv")} "$@" || exit 1
case "$*" in *blindtext.old.*) kill -TERM "$PPID" ;; esac""",
        )
        self.assertIn("quedó lo que había antes", self.run_script(*command, status=1))
        self.assertEqual((binary.read_text(), unit.read_text()), ("old", "old"))

    # A manager that keeps the new unit is told, although both files went back.
    def test_a_manager_that_does_not_reload_is_told(self) -> None:
        binary, unit, command = self.prepare_update()
        self.program(
            "systemctl",
            """case "$2" in
  enable) exit 1 ;;
  daemon-reload) [ ! -e "$HOME/loaded" ] || exit 1; : >"$HOME/loaded" ;;
esac""",
        )
        output = self.run_script(*command, status=1)
        self.assertNotIn("quedó lo que había antes", output)
        self.assertIn("systemctl --user daemon-reload", output)
        self.assertEqual((binary.read_text(), unit.read_text()), ("old", "old"))

    # A sum that cannot be read is not a file that is as it was.
    def test_a_broken_sum_removes_nothing(self) -> None:
        binary, unit, command = self.prepare_update()
        self.run_script(*command, status=0)
        record = self.home / ".local/state/blindtext/service-files"
        first, second = record.read_text().splitlines()
        self.write(record, f"{first}\nz{second[1:]}\n")
        self.write(unit, "mine")
        self.assertIn("no se borró nada", self.run_script(command[0], "--desinstalar", status=1))
        self.assertEqual((binary.read_text(), unit.read_text()), ("new", "mine"))

    # The sum of one file says nothing of the other one.
    def test_half_a_record_removes_nothing(self) -> None:
        binary, unit, command = self.prepare_update()
        self.run_script(*command, status=0)
        record = self.home / ".local/state/blindtext/service-files"
        line = subprocess.check_output(["sha256sum", "--", binary], text=True)
        self.write(record, line)
        self.write(unit, "mine")
        self.assertIn("no se borró nada", self.run_script(command[0], "--desinstalar", status=1))
        self.assertEqual((binary.read_text(), unit.read_text()), ("new", "mine"))


class LoginInstallerTests(ScriptTests):
    # Prepare a system with SDDM and a package of this version.
    def setUp(self) -> None:
        super().setUp()
        self.system = self.home / "system"
        for folder in ("run/lock", "usr/share/sddm", "etc/lightdm"):
            (self.system / folder).mkdir(parents=True)
        self.package = self.home / "package"
        shutil.copytree(GREETER, self.package)
        self.program("id", "echo 0")

    def install(self, reader: str, *account: str, status: int = 0) -> str:
        self.write(self.home / "reader", reader)
        script = self.package / "install-login-reader.sh"
        options = ("enable", str(self.home / "reader"), *account)
        return self.run_script(script, *options, status=status, DESTDIR=str(self.system))

    def disable(self, *account: str) -> dict[str, bytes | str]:
        script = self.package / "install-login-reader.sh"
        self.run_script(script, "disable", *account, status=0, DESTDIR=str(self.system))
        return contents(self.system)

    # The folders that the administrator had are not of the installer, whether it was there or not.
    def test_the_folders_of_the_administrator_stay(self) -> None:
        names = ("usr/share/sddm/themes/blindtext", "usr/local/libexec/blindtext-login")
        own = [self.system / name for name in names]
        for folder in own:
            folder.mkdir(parents=True)
        self.disable("all")
        self.assertEqual([folder.is_dir() for folder in own], [True, True])
        self.fail_program("ln", 1)
        self.install("first", status=1)
        self.assertEqual([folder.is_dir() for folder in own], [True, True])
        (self.programs / "ln").unlink()
        (self.programs / "ln").symlink_to(shutil.which("ln"))
        for _ in range(2):
            self.install("first")
        self.disable("all")
        self.assertEqual([folder.is_dir() for folder in own], [True, True])
        self.assertEqual(set(contents(self.system)), {"run/lock/blindtext-login.lock"})
        # without them both are created, and then both go away
        for folder in own:
            folder.rmdir()
        for is_old in (False, True):
            self.install("first")
            if is_old:
                (own[1] / "created-folders").unlink()
                self.install("second")
            self.disable("all")
            self.assertEqual([folder.exists() for folder in own], [False, False])

    # greetd would open nothing without the launcher that its own settings call.
    def test_the_launcher_stays_while_greetd_calls_it(self) -> None:
        settings = self.system / "etc/greetd/config.toml"
        self.write(settings, 'command = "agreety"\n')
        self.assertIn("Take it out of there", self.install("first"))
        launcher = "/usr/local/libexec/blindtext-login/login-reader.sh"
        installer = self.package / "install-login-reader.sh"
        before = contents(self.system)
        self.write(settings, f'command = "{launcher} agreety"\n')
        output = self.run_script(installer, "disable", "all", status=1, DESTDIR=str(self.system))
        self.assertIn("greetd opens its screen with the reader", output)
        self.assertTrue(os.access(f"{self.system}{launcher}", os.X_OK))
        self.assertEqual(set(contents(self.system)), set(before))
        self.write(settings, f'# command = "{launcher} agreety"\ncommand = "agreety"\n')
        self.assertNotIn(launcher[1:], self.disable("all"))

    # A list of accounts that could not be sorted does not take the place of the one before.
    def test_accounts_that_cannot_be_sorted_are_not_lost(self) -> None:
        self.install("first", "1000")
        accounts = self.system / "usr/local/libexec/blindtext-login/accounts"
        before = accounts.read_bytes()
        real = shutil.which("sort")
        self.program(
            "sort",
            f"""text=$(cat)
[ "$text" != "1000
1001" ] || exit 2
printf '%s\\n' "$text" | {real} "$@" """,
        )
        self.install("second", "1001", status=1)
        self.assertEqual(accounts.read_bytes(), before)
        self.disable("1000")
        self.assertFalse(accounts.exists())

    # Leaving with others still asking keeps a copy that is of somebody else.
    def test_leaving_an_account_keeps_the_drafts(self) -> None:
        self.install("first", "1000")
        self.install("first", "1001")
        runtime = self.system / "usr/local/libexec/blindtext-login"
        self.write(runtime / "accounts.new", "mine")
        self.disable("1000")
        self.assertEqual((runtime / "accounts").read_text(), "1001\n")
        self.assertEqual((runtime / "accounts").stat().st_mode & 0o777, 0o644)
        self.assertEqual((runtime / "accounts.new").read_text(), "mine")
        self.install("first", "1000")
        before = contents(self.system)
        self.program("mv", "exit 1")
        script = self.package / "install-login-reader.sh"
        self.run_script(script, "disable", "1000", status=1, DESTDIR=str(self.system))
        self.assertEqual(contents(self.system), before)

    # Wherever an update fails, the installation that worked is still there.
    def test_a_failed_update_keeps_the_previous_installation(self) -> None:
        self.install("first")
        before = contents(self.system)
        self.assertEqual(before["usr/local/libexec/blindtext-login/blindtext"], b"first")
        for failure in range(1, 14):
            for program in ("install", "mv"):
                if program == "mv" and failure > 10:
                    continue
                self.fail_program(program, failure)
                with self.subTest(failure=failure, program=program):
                    self.assertIn("Nothing was changed", self.install("second", status=1))
                    self.assertEqual(contents(self.system), before)
                (self.programs / program).unlink()
                (self.programs / program).symlink_to(shutil.which(program))

    # Neither the update nor its way back can finish: no login screen may call a program that is not
    # there, and what was there is still somewhere.
    def test_a_way_back_that_fails_lets_everybody_in(self) -> None:
        self.install("first")
        self.program("ln", "exit 1")
        for broken in ("lightdm-greeter.sh", "login-reader.sh", "blindtext"):
            self.program(
                "cp",
                f"""case "$*" in */{broken}.??????) exit 1 ;; esac
exec {shutil.which("cp")} "$@\"""",
            )
            with self.subTest(broken=broken):
                output = self.install("second", status=1)
                self.assertNotIn("Nothing was changed", output)
                kept = Path(output.split("Its files are in ")[1].split("\n")[0])
                self.addCleanup(shutil.rmtree, kept)
                program = kept / "usr/local/libexec/blindtext-login/blindtext"
                self.assertEqual(program.read_text(), "first")
                self.assertFalse([name for name in contents(self.system) if ".conf.d/" in name])
            (self.programs / "cp").unlink()
            (self.programs / "cp").symlink_to(shutil.which("cp"))
            self.disable()
            (self.programs / "ln").unlink()
            (self.programs / "ln").symlink_to(shutil.which("ln"))
            self.install("first")
            self.program("ln", "exit 1")

    # No program is needed to go back, so one that fails leaves nothing in the middle.
    def test_a_search_that_fails_does_not_stop_the_way_back(self) -> None:
        self.install("first")
        before = contents(self.system)
        self.program("grep", "exit 2")
        self.program("sort", "exit 1")
        self.assertIn("Nothing was changed", self.install("second", status=1))
        self.assertEqual(contents(self.system), before)
        self.assertEqual(set(self.disable("all")), {"run/lock/blindtext-login.lock"})

    # A draft that somebody left beside a file is not of the installer.
    def test_the_drafts_of_the_administrator_stay(self) -> None:
        draft = self.system / "etc/lightdm/lightdm.conf.d/90-blindtext.conf.new"
        self.write(draft, "mine")
        self.install("first")
        self.assertEqual(draft.read_text(), "mine")
        for program in ("install", "ln"):
            self.fail_program(program, 1)
            self.install("second", status=1)
            self.assertEqual(draft.read_text(), "mine")
            (self.programs / program).unlink()
            (self.programs / program).symlink_to(shutil.which(program))

    # The voice of the login screen stays until the last account that asked for it leaves it.
    def test_each_account_leaves_its_own_part(self) -> None:
        self.install("first", "1000")
        self.install("first", "1001")
        everything = set(contents(self.system))
        self.assertEqual(set(self.disable("1002")), everything)
        self.assertEqual(set(self.disable("1000")), everything)
        self.assertEqual(set(self.disable("1000")), everything)
        self.assertEqual(set(self.disable("1001")), {"run/lock/blindtext-login.lock"})
        # what somebody enabled by hand is not of any account
        self.install("first")
        (self.system / "usr/local/libexec/blindtext-login/accounts").unlink()
        self.install("first", "1000")
        # who leaves it by hand only takes away their own part
        self.assertEqual(set(self.disable()), everything)
        self.assertEqual(set(self.disable()), everything)
        self.assertEqual(set(self.disable("1000")), {"run/lock/blindtext-login.lock"})
        self.install("first", "1000")
        self.assertEqual(set(self.disable("all")), {"run/lock/blindtext-login.lock"})

    # A list that was cut while it was written says nothing of who asked, so the voice stays.
    def test_an_empty_list_of_accounts_takes_nothing_away(self) -> None:
        self.install("first", "1000")
        accounts = self.system / "usr/local/libexec/blindtext-login/accounts"
        accounts.write_text("")
        everything = set(contents(self.system))
        self.assertEqual(set(self.disable("1000")), everything)
        self.install("first", "1001")
        self.assertEqual(set(self.disable("1001")), everything)
        self.assertEqual(set(self.disable("all")), {"run/lock/blindtext-login.lock"})

    # The new list takes the place of the one before at once: one that fails leaves it whole.
    def test_a_list_of_accounts_that_cannot_be_written_stays(self) -> None:
        self.install("first", "1000")
        before = contents(self.system)
        self.program("chmod", "exit 1")
        self.run_script(
            self.package / "install-login-reader.sh",
            *("enable", str(self.home / "reader"), "1001"),
            status=1,
            DESTDIR=str(self.system),
        )
        self.assertEqual(contents(self.system), before)

    # An account that cannot be read now is still one that asked for it.
    def test_accounts_that_cannot_be_read_are_not_lost(self) -> None:
        self.install("first", "1000")
        accounts = self.system / "usr/local/libexec/blindtext-login/accounts"
        before = contents(self.system)
        script = self.package / "install-login-reader.sh"
        for program, action in (("cat", "enable"), ("cat", "disable"), ("grep", "disable")):
            question = '"$*" = "-- ' + str(accounts) + '"' if program == "cat" else '"$1" = -vxF'
            self.program(
                program,
                f"""[ ! {question} ] || exit 2
exec {shutil.which(program)} "$@\"""",
            )
            options = ("disable", "1000")
            if action == "enable":
                options = ("enable", str(self.home / "reader"), "1001")
            with self.subTest(program=program, action=action):
                self.run_script(script, *options, status=1, DESTDIR=str(self.system))
                self.assertEqual(contents(self.system), before)
            (self.programs / program).unlink()
            (self.programs / program).symlink_to(shutil.which(program))

    # A first installation that fails leaves nothing.
    def test_a_failed_installation_leaves_nothing(self) -> None:
        before = contents(self.system)
        self.program("ln", "exit 1")
        self.install("first", status=1)
        after = contents(self.system)
        after.pop("run/lock/blindtext-login.lock")
        self.assertEqual(after, before)

    # Without SDDM a file of the administrator with that name is not of the package, and with it the
    # installation stops before it.
    def test_the_files_of_the_administrator_stay(self) -> None:
        (self.system / "usr/share/sddm").rmdir()
        settings = self.system / "etc/sddm.conf.d/90-blindtext.conf"
        self.write(settings, "own")
        script = self.package / "install-login-reader.sh"
        self.install("first")
        for _ in range(2):
            self.run_script(script, "disable", status=0, DESTDIR=str(self.system))
            self.assertEqual(settings.read_text(), "own")
        self.assertFalse((self.system / "usr/local/libexec/blindtext-login").exists())
        (self.system / "usr/share/sddm").mkdir()
        self.assertIn("was not installed here", self.install("first", status=1))
        self.assertEqual(settings.read_text(), "own")
        settings.unlink()
        self.install("first")
        self.run_script(script, "disable", status=0, DESTDIR=str(self.system))
        self.assertEqual(set(contents(self.system)), {"run/lock/blindtext-login.lock"})

    # LightDM only gets its setting when it is there, and then with everything that it names.
    def test_lightdm_calls_the_reader(self) -> None:
        self.install("first")
        setting = self.system / "etc/lightdm/lightdm.conf.d/90-blindtext.conf"
        wrapper = setting.read_text().split("greeter-wrapper=")[1].strip()
        self.assertTrue(os.access(f"{self.system}{wrapper}", os.X_OK))
        script = self.package / "install-login-reader.sh"
        self.run_script(script, "disable", status=0, DESTDIR=str(self.system))
        self.assertFalse(setting.exists())
        shutil.rmtree(self.system / "etc/lightdm")
        self.install("first")
        self.assertFalse(setting.exists())

    # What LightDM calls gives the greeter its arguments and its input, and returns its result.
    def test_the_wrapper_of_lightdm_opens_the_form(self) -> None:
        self.install('#!/bin/sh\n: >"$HOME/read"\nexec sleep 60\n')
        (self.programs / "sleep").unlink()
        (self.programs / "sleep").symlink_to(shutil.which("sleep"))
        for path in (self.system / "usr/local/libexec/blindtext-login").glob("*.sh"):
            path.write_text(path.read_text().replace("=/usr/", f"={self.system}/usr/"))
        form = self.write_program(
            "form",
            """naps=0
until [ -e "$HOME/read" ]; do
  [ "$naps" -lt "$NAPS" ] || exit 9
  naps=$((naps + 1))
  sleep 0.05
done
read -r line
echo "$1|$2|$line|$XDG_SESSION_CLASS|$FROM_MINT" >"$HOME/said"
exit 7""",
        )
        wrapper = self.system / "usr/local/libexec/blindtext-login/lightdm-greeter.sh"
        session = self.system / "usr/lib/lightdm/lightdm-greeter-session"
        for from_mint in ("", "yes"):
            if from_mint:
                self.write(session, '#!/bin/sh\nFROM_MINT=yes exec "$@"\n', mode=0o755)
            for left in ("read", "said"):
                (self.home / left).unlink(missing_ok=True)
            self.assertEqual(self.open_form(wrapper, form, naps=200), (7, ""))
            said = (self.home / "said").read_text()
            self.assertEqual(said, f"one argument|two|typed|greeter|{from_mint}\n")
        # without a reader the form gives up, and nothing of it stays waiting
        (self.home / "read").unlink()
        reader = self.system / "usr/local/libexec/blindtext-login/blindtext"
        self.write(reader, "#!/bin/sh\nexec sleep 60\n", mode=0o755)
        self.assertEqual(self.open_form(wrapper, form, naps=20), (9, ""))

    # Give the result of a form that waits this many naps for the reader, and what stays of it.
    def open_form(self, wrapper: Path, form: Path, naps: int) -> tuple[int, str]:
        greeter = subprocess.Popen(
            [wrapper, form, "one argument", "two"],
            start_new_session=True,
            stdin=subprocess.PIPE,
            text=True,
            env={"HOME": str(self.home), "PATH": str(self.programs), "NAPS": str(naps)},
        )
        self.addCleanup(self.end_session, greeter)
        greeter.communicate("typed\n", timeout=30)
        return greeter.returncode, self.left(greeter.pid)

    # Write a program of the greeter outside the PATH.
    def write_program(self, name: str, body: str) -> Path:
        self.write(self.home / name, f"#!/bin/sh\n{body}\n", mode=0o755)
        return self.home / name

    # An older installation was cut between the entry of LightDM and the end of the list.
    def test_an_entry_without_its_list_is_not_left_alone(self) -> None:
        self.install("first")
        runtime = self.system / "usr/local/libexec/blindtext-login"
        entry = self.system / "etc/lightdm/lightdm.conf.d/90-blindtext.conf"
        script = self.package / "install-login-reader.sh"
        whole = (runtime / "installed-files").read_text()
        shutil.copytree(self.system, self.home / "whole", symlinks=True)
        # the first line is the entry of LightDM, without the program that it calls
        for listed, changed, stays in (
            (None, False, False),
            (None, True, True),
            (whole.partition("\n")[0] + "\n", False, False),
        ):
            with self.subTest(listed=bool(listed), changed=changed):
                shutil.rmtree(self.system)
                shutil.copytree(self.home / "whole", self.system, symlinks=True)
                (runtime / "installed-files").unlink()
                if listed:
                    (runtime / "installed-files").write_text(listed)
                if changed:
                    entry.write_text(entry.read_text() + "# mine\n")
                self.run_script(
                    script, "disable", "all", status=int(stays), DESTDIR=str(self.system)
                )
                # an entry that stays has its programs, and one that goes away leaves nothing
                self.assertEqual(entry.exists(), stays)
                self.assertEqual((runtime / "lightdm-greeter.sh").exists(), stays)
                self.assertEqual((runtime / "blindtext").exists(), stays)

    # The list is whole before a login screen can call the reader.
    def test_the_list_goes_before_the_entries(self) -> None:
        listed = self.system / "usr/local/libexec/blindtext-login/installed-files"
        for name, entries in (("mv", "*90-blindtext.conf"), ("ln", "*blindtext-login.service")):
            self.program(
                name,
                f"""for place; do :; done
case "$place" in {entries})
  number=0
  while [ -e "$HOME/seen-$number" ]; do number=$((number + 1)); done
  cp "{listed}" "$HOME/seen-$number" || exit 1 ;; esac
exec {shutil.which(name)} "$@\"""",
            )
        self.install("first")
        # the service and the setting of SDDM, and the one of LightDM
        seen = [path.read_text() for path in self.home.glob("seen-*")]
        self.assertEqual(seen, [listed.read_text()] * 3)

    # An installation from before has no list, and it is still removed whole.
    def test_an_installation_without_a_list_is_removed(self) -> None:
        shutil.rmtree(self.system / "etc/lightdm")
        self.install("first")
        for name in ("installed-files", "accounts"):
            (self.system / "usr/local/libexec/blindtext-login" / name).unlink()
        self.run_script(
            self.package / "install-login-reader.sh", "disable", status=0, DESTDIR=str(self.system)
        )
        self.assertEqual(set(contents(self.system)), {"run/lock/blindtext-login.lock"})


class LoginStopTests(ScriptTests):
    # Prepare both login screens, with real naps.
    def setUp(self) -> None:
        super().setUp()
        (self.programs / "sleep").unlink()
        (self.programs / "sleep").symlink_to(shutil.which("sleep"))
        self.folder = self.home / "login"
        self.folder.mkdir()
        for path in (ROOT / "project_data/live/greeter-start.sh", GREETER / "login-reader.sh"):
            shutil.copy(path, self.folder)
        self.write(self.folder / "greeter", "#!/bin/sh\nexec sleep 60\n", mode=0o755)

    # Start a login screen with this reader, ask it to end, and give the seconds that it took. The
    # processes of its session that stay are given too.
    def stop(
        self, reader: str, *command: str, wait: int = 0, **environment: str
    ) -> tuple[Any, Any]:
        self.write(self.folder / "blindtext", f"#!/bin/sh\n{reader}\n", mode=0o755)
        ready = self.home / "ready"
        ready.unlink(missing_ok=True)
        wrapper = subprocess.Popen(
            ["sh", *command],
            cwd=self.folder,
            start_new_session=True,
            env={"HOME": str(self.home), "PATH": str(self.programs), **environment},
        )
        self.addCleanup(self.end_session, wrapper)
        for _ in range(200):
            if ready.exists():
                break
            time.sleep(0.05)
        if not ready.exists():
            self.end_session(wrapper)
            self.fail("the reader did not start")
        time.sleep(wait)
        start = time.monotonic()
        wrapper.terminate()
        self.assertEqual(wrapper.wait(timeout=10), 0)
        return time.monotonic() - start, self.left(wrapper.pid)

    # A reader that ends does not leave anything waiting, and the login goes on at once.
    def test_a_reader_that_ends_holds_nothing(self) -> None:
        for command in (["greeter-start.sh"], ["login-reader.sh", "./greeter"]):
            for _ in range(6):
                with self.subTest(command=command[0]):
                    seconds, left = self.stop(': >"$HOME/ready"; exec sleep 60', *command)
                    self.assertLess(seconds, 1)
                    self.assertEqual(left, "")

    # Both readers failed while the login screen is there, so the reader starts again. One that
    # ended
    # well does not.
    def test_a_login_screen_gets_its_reader_back(self) -> None:
        script = self.folder / "login-reader.sh"
        script.write_text(script.read_text().replace("/usr/bin/orca", str(self.programs / "orca")))
        self.program("orca", 'echo orca >>"$HOME/orca-runs"; exit 1')
        runs, others = self.home / "runs", self.home / "orca-runs"
        # the wait is longer than the first pause before another try
        for failures, ready in ((2, "exec sleep 60"), (0, "exit 0")):
            runs.unlink(missing_ok=True)
            others.write_text("")
            reader = f"""echo run >>"$HOME/runs"
[ "$(sed -n '$=' "$HOME/runs")" -gt {failures} ] || exit 1
: >"$HOME/ready"
{ready}"""
            with self.subTest(failures=failures):
                _, left = self.stop(reader, "login-reader.sh", "./greeter", wait=2.5)
                self.assertEqual(left, "")
                self.assertEqual(len(runs.read_text().split()), failures + 1)
                self.assertEqual(len(others.read_text().split()), failures)

    # A process that the login screen did not start keeps running, whatever its environment says.
    def test_only_its_own_reader_is_stopped(self) -> None:
        stranger = subprocess.Popen(["sleep", "60"])
        self.addCleanup(stranger.wait)
        self.addCleanup(stranger.kill)
        # The signal comes when the script has not started its reader yet.
        self.program("dirname", f': >"$HOME/ready"; sleep 0.5; exec {shutil.which("dirname")} "$@"')
        self.stop("exec sleep 60", "greeter-start.sh", reader_pid=str(stranger.pid))
        self.assertIsNone(stranger.poll())

    # A reader that ignores the end of the login does not hold it.
    def test_a_hung_reader_does_not_hold_the_login(self) -> None:
        hung = 'trap "" TERM; : >"$HOME/ready"; while :; do sleep 0.2; done'
        for command in (["greeter-start.sh"], ["login-reader.sh", "./greeter"]):
            with self.subTest(command=command[0]):
                seconds, left = self.stop(hung, *command)
                self.assertLess(seconds, 6)
                self.assertEqual(left, "")

    # The checks of this class notice a login screen that starts no reader, or leaves it there.
    def test_a_login_screen_that_fails_is_noticed(self) -> None:
        # it does not end when it is asked to either, and nothing of it stays
        self.write(
            self.folder / "mute.sh",
            """trap "" TERM
echo "$$" >"$HOME/mute"
while :; do sleep 0.2; done
""",
        )
        with self.assertRaisesRegex(AssertionError, "the reader did not start"):
            self.stop(': >"$HOME/ready"', "mute.sh")
        self.assertEqual(self.left(int((self.home / "mute").read_text())), "")
        failure = subprocess.CompletedProcess([], 2, "", "bad question")
        with (
            unittest.mock.patch.object(subprocess, "run", return_value=failure),
            self.assertRaisesRegex(AssertionError, "bad question"),
        ):
            self.left(1)
        self.write(self.folder / "leaving.sh", './blindtext &\ntrap "exit 0" TERM\nwait\n')
        _, left = self.stop(
            'trap "" TERM; : >"$HOME/ready"; while :; do sleep 0.2; done', "leaving.sh"
        )
        self.assertIn("blindtext", left)


class GreeterInstallerTests(ScriptTests):
    # Prepare a Debian whose login screen already has another version.
    def setUp(self) -> None:
        super().setUp()
        self.system = self.home / "system"
        self.entry = self.system / "usr/share/gdm/greeter/autostart/orca-autostart.desktop"
        self.runtime = self.system / "usr/local/libexec/blindtext-greeter"
        self.package = self.home / "package"
        (self.system / "run/lock").mkdir(parents=True)
        self.write(self.system / "etc/os-release", 'ID=debian\nVERSION_ID="13"\n')
        self.write(Path(f"{self.entry}.blindtext-distrib"), "Orca")
        self.write(self.entry, "installed")
        for name, text in (
            ("greeter.desktop", "installed"),
            ("blindtext", "old"),
            ("greeter-start.sh", ""),
        ):
            self.write(self.runtime / name, text)
        for name, text in (
            ("blindtext-generico", "new"),
            ("greeter-start.sh", ""),
            ("blindtext-greeter.desktop", ""),
            ("package-release.txt", "debian13"),
        ):
            self.write(self.package / name, text)
        shutil.copy(DEBIAN / "install-greeter.sh", self.package)
        self.program("id", "echo 0")
        self.program(
            "dpkg-divert",
            """case "$1" in
  --truename) echo "$2.blindtext-distrib" ;;
  --listpackage) echo LOCAL ;;
  *) exit 1 ;;
esac""",
        )

    def refuse(self, action: str) -> str:
        before = contents(self.system)
        script = self.package / "install-greeter.sh"
        output = self.run_script(script, action, status=1, DESTDIR=str(self.system))
        before["run/lock/blindtext-greeter.lock"] = b""
        self.assertEqual(contents(self.system), before)
        return output

    # Each refusal says its reason and changes nothing.
    def test_each_refusal_has_a_reason(self) -> None:
        self.assertIn("Ya hay otra versión instalada", self.refuse("enable"))
        self.entry.write_text("edited")
        self.assertIn("La entrada cambió", self.refuse("disable"))

    # Debian leaves the reader of the login screen off.
    def test_the_login_screen_speaks_by_itself(self) -> None:
        switch = self.system / "usr/share/gdm/dconf/95-blindtext"
        script = self.package / "install-greeter.sh"
        self.entry.write_text("Orca")
        Path(f"{self.entry}.blindtext-distrib").unlink()
        shutil.rmtree(self.runtime)
        shutil.copy(DEBIAN.parent / "live/blindtext-greeter.desktop", self.package)
        self.program(
            "dpkg-divert",
            """for last; do :; done
case "$*" in
  *--rename*--add*) mv "$last" "$last.blindtext-distrib" ;;
  *--rename*--remove*) mv "$last.blindtext-distrib" "$last" ;;
  --truename*) [ ! -e "$last.blindtext-distrib" ] || last=$last.blindtext-distrib; echo "$last" ;;
  --listpackage*) echo LOCAL ;;
esac""",
        )
        for _ in range(2):
            self.run_script(script, "enable", status=0, DESTDIR=str(self.system))
            self.assertIn("screen-reader-enabled=true", switch.read_text())
        self.run_script(script, "disable", status=0, DESTDIR=str(self.system))
        self.assertEqual((switch.exists(), self.entry.read_text()), (False, "Orca"))
        # one that was already there is not of the installer, although it says the same
        said = "[org/gnome/desktop/a11y/applications]\nscreen-reader-enabled=true\n"
        self.write(switch, said)
        for action in ("enable", "enable", "disable"):
            self.run_script(script, action, status=0, DESTDIR=str(self.system))
            self.assertEqual(switch.read_text(), said)
        self.assertFalse(self.runtime.exists())
        # an installation from before left no mark, so nobody knows whose it is
        for known in (False, True):
            self.write(switch, said)
            self.run_script(script, "enable", status=0, DESTDIR=str(self.system))
            (self.runtime / "switch-found").unlink()
            if known:
                self.write(self.runtime / "switch-created", "")
            output = self.run_script(script, "disable", status=0, DESTDIR=str(self.system))
            self.assertEqual((switch.exists(), "lo dejo" in output), (not known, not known))
        # a setting of the administrator, and what is beside it, are not of the installer
        beside = switch.with_name(f"{switch.name}.new")
        for path in (switch, beside):
            self.write(path, "mine")
        for action in ("enable", "disable"):
            output = self.run_script(script, action, status=0, DESTDIR=str(self.system))
            self.assertIn("no lo toco", output)
            self.assertEqual((switch.read_text(), beside.read_text()), ("mine", "mine"))

    # A removal that is cut after deleting the entry leaves the reader of the login screen.
    def test_an_interrupted_removal_keeps_a_voice(self) -> None:
        self.program(
            "rm",
            f"""{shutil.which("rm")} "$@"
kill -TERM "$PPID" """,
        )
        script = self.package / "install-greeter.sh"
        self.run_script(script, "disable", status=143, DESTDIR=str(self.system))
        self.assertEqual(self.entry.read_text(), "installed")
        self.assertTrue((self.runtime / "greeter.desktop").exists())


if __name__ == "__main__":
    unittest.main()
