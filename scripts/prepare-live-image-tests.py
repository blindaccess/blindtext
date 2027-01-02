"""Check the live build staging and its reader handoff on the local host."""

import os
import select
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
STAGING = ROOT / "scripts/prepare-live-image.sh"


# Use an isolated package and build directory instead of modifying the host.
class LiveImageTests(unittest.TestCase):
    # Create an isolated release fixture for each test.
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.package = self.directory / "Debian package"
        self.package.mkdir()
        (self.package / "package-release.txt").write_text("debian13\n")
        binary = self.package / "blindtext-generico"
        binary.write_text("#!/bin/sh\nexit 0\n")
        binary.chmod(0o755)
        (self.package / "blindtext.service").write_bytes(
            (ROOT / "project_data/systemd/blindtext.service").read_bytes()
        )
        self.destination = self.directory / "live build"

    # Stage only; no Linux builder, package manager or session is invoked.
    def stage(self) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [
                "sh",
                "-c",
                'umask 002; exec sh "$@"',
                "sh",
                str(STAGING),
                str(self.package),
                str(self.destination),
            ],
            capture_output=True,
            text=True,
            check=False,
        )

    # The reader rejects a desktop whose parent folders accept group writes.
    def test_image_folders_reject_group_writes(self) -> None:
        self.assertEqual(self.stage().returncode, 0)
        root = self.destination / "config/includes.chroot"
        writable = [path for path in root.rglob("*") if path.stat().st_mode & 0o022]
        self.assertEqual(writable, [])

    # A step that fails leaves nothing, and the next attempt can use the same name.
    def test_a_failure_does_not_block_the_next_attempt(self) -> None:
        tools = self.directory / "tools"
        tools.mkdir()
        fake = tools / "install"
        real = shutil.which("install")
        fake.write_text(
            f'#!/bin/sh\ncase "$*" in *startup-limits*) exit 1 ;; esac\nexec {real} "$@"\n'
        )
        fake.chmod(0o755)
        with patch.dict(os.environ, PATH=f"{tools}:{os.environ['PATH']}"):
            self.assertNotEqual(self.stage().returncode, 0)
        self.assertEqual([path.name for path in self.directory.glob("*l*ive*")], [])
        binary = self.package / "blindtext-generico"
        kept = binary.read_text()
        binary.unlink()
        binary.mkdir()
        self.assertNotEqual(self.stage().returncode, 0)
        self.assertFalse(self.destination.exists())
        binary.rmdir()
        binary.write_text(kept)
        binary.chmod(0o755)
        self.assertEqual(self.stage().returncode, 0)
        self.assertTrue((self.destination / "build-live-image.sh").is_file())

    # The shell takes the newlines at the end of a name away, and what is left is another folder.
    def test_a_newline_does_not_lead_to_another_folder(self) -> None:
        for wrong in (
            self.directory / "live build\n",
            self.directory / "live build\n/inside",
        ):
            self.destination = wrong
            result = self.stage()
            self.assertEqual(result.returncode, 2, result.stderr)
        self.assertEqual([path.name for path in self.directory.glob("*l*ive*")], [])

    # Nor does it take the package of another folder for the one that was asked for.
    def test_a_newline_does_not_lead_to_another_package(self) -> None:
        asked = self.directory / "Debian package\n"
        shutil.copytree(self.package, asked)
        self.package = asked
        self.assertEqual(self.stage().returncode, 2)
        self.assertFalse(self.destination.exists())

    # The last step is one: what fails there leaves no half of an image.
    def test_a_failed_publication_leaves_the_name_free(self) -> None:
        tools = self.directory / "tools"
        tools.mkdir()
        for name in ("python3", "mv"):
            (tools / name).write_text("#!/bin/sh\nexit 1\n")
            (tools / name).chmod(0o755)
        with patch.dict(os.environ, PATH=f"{tools}:{os.environ['PATH']}"):
            self.assertNotEqual(self.stage().returncode, 0)
        self.assertFalse(self.destination.exists())
        self.assertEqual(self.stage().returncode, 0)

    # Verify the complete configuration and the portable executable's contents.
    def test_stages_accessible_debian_image(self) -> None:
        result = self.stage()
        self.assertEqual(result.returncode, 0, result.stderr)
        config = self.destination / "config"
        image_root = config / "includes.chroot"
        binary = image_root / "usr/local/bin/blindtext"
        self.assertEqual(binary.read_bytes(), (self.package / "blindtext-generico").read_bytes())
        self.assertTrue(os.access(binary, os.X_OK))
        service = image_root / "usr/lib/systemd/user/blindtext.service"
        unit = service.read_text()
        self.assertIn("ExecStart=/usr/local/bin/blindtext --compatibilidad orca", unit)
        self.assertIn("Type=notify-reload", unit)
        self.assertIn("PartOf=graphical-session.target", unit)
        limits = service.with_name("blindtext.service.d") / "startup-limits.conf"
        self.assertIn("JobTimeoutSec=20s", limits.read_text())
        self.assertIn("StartLimitBurst=3", limits.read_text())
        self.assertIn("TimeoutStartSec=15s", limits.read_text())
        self.assertIn("TimeoutStopSec=3s", limits.read_text())
        autostart = image_root / "etc/skel/.config/autostart"
        self.assertIn("Hidden=true", (autostart / "orca-autostart.desktop").read_text())
        self.assertIn(
            "screen-reader-enabled", (autostart / "blindtext-autostart.desktop").read_text()
        )
        self.assertIn(
            "Exec=/usr/local/bin/blindtext-live-start",
            (autostart / "blindtext-autostart.desktop").read_text(),
        )
        greeter = image_root / "usr/share/gdm/greeter/autostart/orca-autostart.desktop"
        greeter_source = ROOT / "project_data/live/blindtext-greeter.desktop"
        self.assertEqual(greeter.read_bytes(), greeter_source.read_bytes())
        greeter_launcher = image_root / "usr/local/bin/blindtext-greeter-start"
        launcher_source = ROOT / "project_data/live/greeter-start.sh"
        self.assertEqual(greeter_launcher.read_bytes(), launcher_source.read_bytes())
        settings = image_root / "usr/share/glib-2.0/schemas/99-blindtext-live.gschema.override"
        self.assertIn("screen-reader-enabled=true", settings.read_text())
        dependencies = (config / "package-lists/blindtext.list.chroot").read_text().splitlines()
        for name in (
            "gnome-core",
            "gdm3",
            "live-config",
            "orca",
            "speech-dispatcher-espeak-ng",
            "libespeak-ng1",
            "pipewire-bin",
        ):
            self.assertIn(name, dependencies)
        for script in (
            self.destination / "build-live-image.sh",
            image_root / "usr/local/bin/blindtext-live-start",
            greeter_launcher,
            config / "hooks/normal/0100-blindtext-settings.hook.chroot",
        ):
            self.assertTrue(os.access(script, os.X_OK))
            self.assertEqual(subprocess.run(["sh", "-n", str(script)], check=False).returncode, 0)
        self.assertNotEqual(self.stage().returncode, 0)
        self.assertEqual(service.read_text(), unit)

    # Reject a package from the wrong distribution before creating a build tree.
    def test_rejects_wrong_package_release(self) -> None:
        (self.package / "package-release.txt").write_text("fedora45\n")
        self.assertNotEqual(self.stage().returncode, 0)
        self.assertFalse(self.destination.exists())

    # Record service calls and the fallback without starting either real reader.
    def handoff(self, status: int | str, stop_status: int = 0, active_status: int = 1) -> list[str]:
        tools = self.directory / "tools"
        tools.mkdir(exist_ok=True)
        programs = {
            "systemctl": '#!/bin/sh\nprintf "systemctl %s\\n" "$*" >> "$TEST_RECORD"\n'
            'case "$*" in "--user start --wait blindtext.service") '
            'if [ "$TEST_STATUS" = waiting ]; then echo waiting; exec sleep 30; fi; '
            'exit "$TEST_STATUS" ;; '
            '"--user stop blindtext.service") exit "$TEST_STOP_STATUS" ;; '
            '"--user is-active --quiet blindtext.service") exit "$TEST_ACTIVE_STATUS" ;; '
            "*) exit 2 ;; esac\n",
            "orca": '#!/bin/sh\nprintf "orca %s\\n" "$*" >> "$TEST_RECORD"\n',
        }
        for name, body in programs.items():
            script = tools / name
            script.write_text(body)
            script.chmod(0o700)
        record = self.directory / "commands"
        environment = {
            **os.environ,
            "PATH": f"{tools}:{os.environ['PATH']}",
            "TEST_RECORD": str(record),
            "TEST_STATUS": str(status),
            "TEST_STOP_STATUS": str(stop_status),
            "TEST_ACTIVE_STATUS": str(active_status),
        }
        with subprocess.Popen(
            ["sh", str(ROOT / "project_data/live/reader-start.sh")],
            env=environment,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        ) as launcher:
            try:
                if status == "waiting":
                    ready, _, _ = select.select([launcher.stdout], [], [], 3)
                    self.assertTrue(ready)
                    self.assertEqual(launcher.stdout.readline().strip(), "waiting")
                    launcher.terminate()
                _, stderr = launcher.communicate(timeout=3)
                self.assertEqual(launcher.returncode, 0, stderr)
            finally:
                if launcher.poll() is None:
                    launcher.terminate()
        return record.read_text().splitlines()

    # A clean exit finishes the single start-and-wait job without starting Orca.
    def test_ready_reader_owns_the_live_session(self) -> None:
        self.assertEqual(self.handoff(0), ["systemctl --user start --wait blindtext.service"])

    # Stop restart attempts before recovering speech with Orca.
    def test_failed_start_recovers_orca(self) -> None:
        self.assertEqual(
            self.handoff(1),
            [
                "systemctl --user start --wait blindtext.service",
                "systemctl --user stop blindtext.service",
                "orca --replace",
            ],
        )

    # A failed user-service stop must still permit the speech fallback.
    def test_unavailable_service_manager_recovers_orca(self) -> None:
        self.assertEqual(
            self.handoff(1, stop_status=1),
            [
                "systemctl --user start --wait blindtext.service",
                "systemctl --user stop blindtext.service",
                "systemctl --user is-active --quiet blindtext.service",
                "orca --replace",
            ],
        )

    # A wait failure can leave the reader active if the stop request fails as well.
    def test_failed_stop_leaves_active_reader_alone(self) -> None:
        self.assertEqual(
            self.handoff(1, stop_status=1, active_status=0),
            [
                "systemctl --user start --wait blindtext.service",
                "systemctl --user stop blindtext.service",
                "systemctl --user is-active --quiet blindtext.service",
            ],
        )

    # Disabling the GNOME entry interrupts an in-flight wait without launching Orca.
    def test_interrupted_wait_stops_reader(self) -> None:
        self.assertEqual(
            self.handoff("waiting"),
            [
                "systemctl --user start --wait blindtext.service",
                "systemctl --user stop blindtext.service",
            ],
        )


if __name__ == "__main__":
    unittest.main()
