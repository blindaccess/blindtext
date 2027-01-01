#!/usr/bin/env python3
"""Checks the VS Code accessibility helper on temporary home folders."""

import importlib.util
import os
import sys
import tempfile
import unittest
import unittest.mock
from pathlib import Path
from typing import Any

from lib.script_tests import with_deadline

HELPER = Path(__file__).resolve().parents[1] / "project_data" / "debian" / "vscode-accessibility.py"
SPEC = importlib.util.spec_from_file_location("vscode_accessibility", HELPER)
helper = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = helper
SPEC.loader.exec_module(helper)
# Only VS Code counts as installed in these tests.
helper.find_command = lambda name: "/usr/bin/code" if name == "code" else None

# The argv.json that VS Code 1.150 writes on first start, with a commented example key.
ARGV = """// This configuration file allows you to pass permanent command line arguments to VS Code.
{
\t// "disable-hardware-acceleration": true,
\t// "force-renderer-accessibility": false,
\t"enable-crash-reporter": false,
\t"crash-reporter-id": "f3de2ec9-2e2a-44f7-832c-5a8fd6ffdf6f"
}
"""


def read_jsonc(path: Path) -> dict[str, Any]:
    return helper.read_object(helper.read(path))


class Helper(unittest.TestCase):
    # Runs one action against a temporary home folder.
    def run_action(self, home: Path, action: str) -> str | None:
        state = home / ".config" / "blindtext" / "vscode-before"
        return getattr(helper, action)(home, state)

    def test_enable_keeps_comments_and_restore_returns_original(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            (home / ".vscode").mkdir()
            (home / ".vscode" / "argv.json").write_text(ARGV, encoding="utf-8")
            self.assertEqual(self.run_action(home, "enable"), 0)
            argv = home / ".vscode" / "argv.json"
            self.assertIs(read_jsonc(argv)[helper.ARGV_KEY], True)
            self.assertIn('// "force-renderer-accessibility": false', argv.read_text())
            settings = home / ".config" / "Code" / "User" / "settings.json"
            self.assertEqual(read_jsonc(settings)[helper.SETTINGS_KEY], "on")
            self.assertEqual(self.run_action(home, "enable"), 0)
            self.assertEqual(self.run_action(home, "restore"), 0)
            self.assertEqual(argv.read_text(encoding="utf-8"), ARGV)
            self.assertFalse(settings.exists())
            self.assertFalse((home / ".config" / "blindtext" / "vscode-before").exists())

    def test_existing_value_is_replaced_and_other_settings_kept(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            settings = home / ".config" / "VSCodium" / "User" / "settings.json"
            settings.parent.mkdir(parents=True)
            original = '{\n  "editor.accessibilitySupport": "off",\n  "editor.fontSize": 14,\n}\n'
            settings.write_text(original, encoding="utf-8")
            self.assertEqual(self.run_action(home, "enable"), 0)
            values = read_jsonc(settings)
            self.assertEqual(values, {"editor.accessibilitySupport": "on", "editor.fontSize": 14})
            self.assertIs(read_jsonc(home / ".vscode-oss" / "argv.json")[helper.ARGV_KEY], True)
            self.assertFalse((home / ".config" / "Code - OSS").exists())
            self.run_action(home, "restore")
            self.assertEqual(settings.read_text(encoding="utf-8"), original)
            self.assertFalse((home / ".vscode-oss" / "argv.json").exists())

    # The first window of an editor that nobody has opened has to speak too.
    def test_an_editor_that_was_never_opened_is_ready(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            self.assertEqual(self.run_action(home, "enable"), 0)
            settings = home / ".config" / "Code" / "User" / "settings.json"
            self.assertEqual(read_jsonc(settings), {"editor.accessibilitySupport": "on"})
            self.assertIs(read_jsonc(home / ".vscode" / "argv.json")[helper.ARGV_KEY], True)
            self.assertFalse((home / ".vscode-oss").exists())
            self.run_action(home, "restore")
            self.assertEqual([path for path in home.rglob("*") if path.is_file()], [])

    def test_unused_editors_and_broken_files_are_left_alone(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            with unittest.mock.patch.object(helper, "find_command", return_value=None):
                self.assertEqual(self.run_action(home, "enable"), 0)
            self.assertEqual(list(home.iterdir()), [])
            (home / ".vscode").mkdir()
            (home / ".vscode" / "argv.json").write_text("[1, 2]", encoding="utf-8")
            self.assertEqual(self.run_action(home, "enable"), 1)
            self.assertEqual((home / ".vscode" / "argv.json").read_text(), "[1, 2]")

    # A pipe in the place of the settings must not hold the installation, and not this test either.
    @with_deadline(30)
    def test_a_pipe_is_not_read(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            settings = home / ".config" / "Code" / "User" / "settings.json"
            settings.parent.mkdir(parents=True)
            os.mkfifo(settings)
            self.assertEqual(self.run_action(home, "enable"), 1)
            self.assertTrue(settings.is_fifo())

    def test_strings_with_comment_markers_survive(self) -> None:
        text = '{"url": "http://example.com/*x*/", "a": [1,], "b": "x,}",}'
        self.assertEqual(
            helper.read_object(text), {"url": "http://example.com/*x*/", "a": [1], "b": "x,}"}
        )

    def test_a_last_line_with_a_comma_or_a_comment_stays_valid(self) -> None:
        for original in (
            '{\n\t"a": 1,\n}\n',
            '{\n\t"a": 1 // note\n}\n',
            '{\n\t"a": 1, // note\n\t/* end */\n}\n',
            "{} // nothing yet\n",
        ):
            with self.subTest(original):
                changed = helper.set_key(original, "b", True)
                self.assertIs(helper.read_object(changed)["b"], True)
                self.assertEqual(changed.count("//"), original.count("//"))
                removed = helper.remove_key(changed, "b")
                self.assertEqual(helper.read_object(removed), helper.read_object(original))

    # A comment that the user puts before the comma of the setting is not part of it.
    def test_a_comment_before_the_comma_stays(self) -> None:
        text = '{\n\t"a": "on" /* mine */,\n\t"b": 1\n}\n'
        removed = helper.remove_key(text, "a")
        self.assertIn("/* mine */", removed)
        self.assertEqual(helper.read_object(removed), {"b": 1})

    def test_a_nested_key_with_the_same_name_is_not_touched(self) -> None:
        nested = '{"[markdown]": {"k": 1}, "k": 2}'
        self.assertEqual(helper.set_key(nested, "k", 3), '{"[markdown]": {"k": 1}, "k": 3}')
        self.assertEqual(helper.remove_key(nested, "k"), '{"[markdown]": {"k": 1}}')

    def test_restore_keeps_what_the_user_changed_later(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            settings = home / ".config" / "Code" / "User" / "settings.json"
            settings.parent.mkdir(parents=True)
            settings.write_text('{"editor.accessibilitySupport": "off"}', encoding="utf-8")
            self.run_action(home, "enable")
            argv = home / ".vscode" / "argv.json"
            for path in (settings, argv):
                path.write_text(helper.set_key(helper.read(path), "later", 1), encoding="utf-8")
            self.assertEqual(self.run_action(home, "restore"), 0)
            expected = {"editor.accessibilitySupport": "off", "later": 1}
            self.assertEqual(read_jsonc(settings), expected)
            self.assertEqual(read_jsonc(argv), {"later": 1})

    # The only copy of a folder that was moved away stays until it comes back.
    def test_the_copy_of_a_moved_folder_is_kept(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            settings = home / ".config" / "Code" / "User" / "settings.json"
            settings.parent.mkdir(parents=True)
            settings.write_text('{"own": 1}', encoding="utf-8")
            self.run_action(home, "enable")
            moved = home / "moved"
            settings.parent.rename(moved)
            self.assertEqual(self.run_action(home, "restore"), 0)
            moved.rename(settings.parent)
            self.assertEqual(self.run_action(home, "restore"), 0)
            self.assertEqual(settings.read_text(encoding="utf-8"), '{"own": 1}')

    def test_restore_respects_another_value_and_a_removed_file(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            settings = home / ".config" / "Code" / "User" / "settings.json"
            settings.parent.mkdir(parents=True)
            self.run_action(home, "enable")
            settings.write_text('{"editor.accessibilitySupport": "auto"}', encoding="utf-8")
            (home / ".vscode" / "argv.json").unlink()
            self.assertEqual(self.run_action(home, "restore"), 0)
            self.assertEqual(read_jsonc(settings), {"editor.accessibilitySupport": "auto"})
            self.assertFalse((home / ".vscode" / "argv.json").exists())

    def test_links_and_line_endings_are_kept(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            real = home / "dotfiles" / "settings.json"
            real.parent.mkdir()
            real.write_bytes(b'{\r\n\t"a": 1\r\n}\r\n')
            real.chmod(0o600)
            settings = home / ".config" / "Code" / "User" / "settings.json"
            settings.parent.mkdir(parents=True)
            settings.symlink_to(real)
            self.assertEqual(self.run_action(home, "enable"), 0)
            self.assertEqual(read_jsonc(real)[helper.SETTINGS_KEY], "on")
            self.assertTrue(settings.is_symlink())
            self.assertIn(b'"a": 1\r\n', real.read_bytes())
            self.assertEqual(real.stat().st_mode & 0o777, 0o600)
            self.assertEqual(self.run_action(home, "restore"), 0)
            self.assertEqual(real.read_bytes(), b'{\r\n\t"a": 1\r\n}\r\n')

    # A link whose file does not exist yet stays, and what it led to is missing again.
    def test_a_link_that_leads_nowhere_is_kept(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            real = home / "dotfiles" / "settings.json"
            settings = home / ".config" / "Code" / "User" / "settings.json"
            settings.parent.mkdir(parents=True)
            settings.symlink_to(real)
            self.assertEqual(self.run_action(home, "enable"), 0)
            self.assertEqual(read_jsonc(real)[helper.SETTINGS_KEY], "on")
            self.assertEqual(self.run_action(home, "restore"), 0)
            self.assertEqual((settings.readlink(), real.exists()), (real, False))
            # a link that leads to another file now does not take that one away
            self.assertEqual(self.run_action(home, "enable"), 0)
            other = home / "other.json"
            other.write_bytes(real.read_bytes())
            settings.unlink()
            settings.symlink_to(other)
            self.assertEqual(self.run_action(home, "restore"), 0)
            self.assertEqual(read_jsonc(other)[helper.SETTINGS_KEY], "on")

    # The link leads now to a file that has the same setting, put there by the user with some more.
    def test_a_link_to_another_file_changes_nothing(self) -> None:
        for existed in (False, True):
            with self.subTest(existed=existed), tempfile.TemporaryDirectory() as folder:
                home = Path(folder)
                real, other = home / "first.json", home / "other.json"
                settings = home / ".config" / "Code" / "User" / "settings.json"
                settings.parent.mkdir(parents=True)
                settings.symlink_to(real)
                if existed:
                    real.write_text('{"a": 1}\n', encoding="utf-8")
                self.assertEqual(self.run_action(home, "enable"), 0)
                own = f'{{"{helper.SETTINGS_KEY}": "on", "mine": 2}}\n'
                other.write_text(own, encoding="utf-8")
                settings.unlink()
                settings.symlink_to(other)
                self.assertEqual(self.run_action(home, "restore"), 0)
                self.assertEqual(other.read_text(encoding="utf-8"), own)
                # the copy of the first file is still there
                saved = home / ".config/blindtext/vscode-before/.config/Code/User/settings.json"
                self.assertEqual(saved.exists(), existed)

    # A copy from before does not say its file, so a link may lead to another profile now.
    def test_an_older_copy_is_not_put_on_another_profile(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            settings = home / ".config" / "Code" / "User" / "settings.json"
            settings.parent.mkdir(parents=True)
            settings.write_text(f'{{"{helper.SETTINGS_KEY}": "off"}}\n', encoding="utf-8")
            self.assertEqual(self.run_action(home, "enable"), 0)
            saved = home / ".config/blindtext/vscode-before/.config/Code/User/settings.json"
            Path(str(saved) + helper.TARGET).unlink()
            other = home / "other.json"
            own = f'{{"{helper.SETTINGS_KEY}": "on", "mine": 2}}\n'
            other.write_text(own, encoding="utf-8")
            settings.unlink()
            settings.symlink_to(other)
            self.assertEqual(self.run_action(home, "restore"), 0)
            self.assertEqual(other.read_text(encoding="utf-8"), own)
            self.assertTrue(saved.exists())

    # A second installation finds the link in another profile, whose own value would be lost.
    def test_a_second_installation_leaves_another_profile_alone(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            first, second = home / "first.json", home / "second.json"
            own = f'{{"{helper.SETTINGS_KEY}": "off"}}\n'
            settings = home / ".config" / "Code" / "User" / "settings.json"
            settings.parent.mkdir(parents=True)
            for profile in (first, second):
                profile.write_text(own, encoding="utf-8")
            settings.symlink_to(first)
            self.assertEqual(self.run_action(home, "enable"), 0)
            settings.unlink()
            settings.symlink_to(second)
            for action in ("enable", "restore"):
                self.assertEqual(self.run_action(home, action), 0)
                self.assertEqual(second.read_text(encoding="utf-8"), own)
            saved = home / ".config/blindtext/vscode-before/.config/Code/User/settings.json"
            self.assertEqual(saved.read_text(encoding="utf-8"), own)

    # The editor and its settings are gone, but the file that it shared stays with its old value.
    def test_an_editor_that_was_removed_gets_its_file_back(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            argv = home / ".vscode" / "argv.json"
            settings = home / ".config" / "Code" / "User"
            argv.parent.mkdir()
            settings.mkdir(parents=True)
            argv.write_text('{\n\t"force-renderer-accessibility": false\n}\n', encoding="utf-8")
            self.assertEqual(self.run_action(home, "enable"), 0)
            (settings / "settings.json").unlink()
            settings.rmdir()
            argv.write_text(helper.set_key(helper.read(argv), "locale", "es"), encoding="utf-8")
            with unittest.mock.patch.object(helper, "find_command", return_value=None):
                self.assertEqual(self.run_action(home, "restore"), 0)
            self.assertEqual(read_jsonc(argv), {helper.ARGV_KEY: False, "locale": "es"})
            self.assertFalse((home / ".config" / "blindtext" / "vscode-before").exists())

    # A file that only looks like one of ours is not ours.
    def test_other_files_beside_the_settings_are_not_touched(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            settings = home / ".config" / "Code" / "User" / "settings.json"
            settings.parent.mkdir(parents=True)
            settings.write_text("{}\n", encoding="utf-8")
            settings.chmod(0o640)
            sentinel = settings.with_name("settings.json.blindtext")
            sentinel.write_text("mine", encoding="utf-8")
            for action in ("enable", "restore"):
                self.assertEqual(self.run_action(home, action), 0)
                self.assertEqual(sentinel.read_text(encoding="utf-8"), "mine")
                self.assertEqual(settings.stat().st_mode & 0o777, 0o640)
                self.assertEqual(
                    sorted(path.name for path in settings.parent.iterdir()),
                    ["settings.json", "settings.json.blindtext"],
                )


if __name__ == "__main__":
    unittest.main()
