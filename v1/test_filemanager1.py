"""The bridge from "Show in folder" to rustyfiles. The bus test needs dbus-run-session and PyGObject."""
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

import filemanager1 as f

HERE = Path(__file__).resolve().parent


class Commands(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        (self.root / "My Mixes").mkdir()
        (self.root / "Stems").mkdir()
        self.take = self.root / "My Mixes" / "take #1.wav"
        self.take.write_bytes(b"")
        (self.root / "My Mixes" / "take #2.wav").write_bytes(b"")

    def tearDown(self):
        self.tmp.cleanup()

    def run_for(self, method, *uris):
        return f.commands(method, list(uris), "rustyfiles", "dolphin")

    def test_an_item_is_shown_selected_with_its_name_decoded(self):
        self.assertEqual(self.run_for("ShowItems", self.take.as_uri()), [["rustyfiles", "--select", str(self.take)]])

    def test_one_window_call_for_each_folder_of_the_items(self):
        second = self.root / "My Mixes" / "take #2.wav"
        other = self.root / "Stems"
        self.assertEqual(
            self.run_for("ShowItems", self.take.as_uri(), second.as_uri(), other.as_uri()),
            [["rustyfiles", "--select", str(self.take)], ["rustyfiles", "--select", str(other)]])

    def test_folders_open_together_as_tabs(self):
        a, b = self.root / "My Mixes", self.root / "Stems"
        self.assertEqual(self.run_for("ShowFolders", a.as_uri(), b.as_uri()), [["rustyfiles", str(a), str(b)]])

    def test_a_file_given_as_a_folder_is_shown_in_its_folder(self):
        self.assertEqual(self.run_for("ShowFolders", self.take.as_uri()), [["rustyfiles", "--select", str(self.take)]])

    def test_properties_show_the_item(self):
        self.assertEqual(self.run_for("ShowItemProperties", self.take.as_uri()), [["rustyfiles", "--select", str(self.take)]])

    def test_a_name_that_is_not_utf8_reaches_the_program_unchanged(self):
        [[_, _, path]] = self.run_for("ShowItems", "file:///tmp/caf%E9.wav")
        self.assertEqual(os.fsencode(path), b"/tmp/caf\xe9.wav")

    def test_places_that_are_not_on_this_computer_go_to_dolphin(self):
        self.assertEqual(self.run_for("ShowFolders", "trash:/", "smb://nas/music"), [["dolphin", "trash:/", "smb://nas/music"]])
        self.assertEqual(self.run_for("ShowItems", "file://nas/music/a.wav"), [["dolphin", "--select", "file://nas/music/a.wav"]])

    def test_anything_that_is_no_address_is_left_alone(self):
        for junk in ("--help", "-x", "relative/path", "", "file:", "file:///a%00b"):
            self.assertEqual(self.run_for("ShowItems", junk), [], junk)
        self.assertEqual(self.run_for("Delete", self.take.as_uri()), [])


def bus_tools():
    try:
        from gi.repository import Gio  # noqa: F401
    except ImportError:
        return False
    return bool(shutil.which("dbus-run-session") and shutil.which("gdbus"))


@unittest.skipUnless(bus_tools(), "no D-Bus tools or PyGObject")
class OnTheBus(unittest.TestCase):
    def test_a_call_on_the_bus_starts_the_file_manager(self):
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "args"
            fake = Path(tmp) / "fake"
            fake.write_text(f"#!{sys.executable}\nimport sys\nopen({str(log)!r}, 'a').write(repr(sys.argv[1:]) + '\\n')\n")
            fake.chmod(0o755)
            target = Path(tmp) / "kick.wav"
            target.write_bytes(b"")
            script = (
                f'"{sys.executable}" "{HERE / "filemanager1.py"}" --manager "{fake}" --other "{fake}" & S=$!\n'
                "gdbus wait --session --timeout 20 org.freedesktop.FileManager1\n"
                "gdbus call --session --dest org.freedesktop.FileManager1 --object-path /org/freedesktop/FileManager1 "
                f"--method org.freedesktop.FileManager1.ShowItems \"['{target.as_uri()}']\" ''\n"
                f'for i in $(seq 50); do [ -s "{log}" ] && break; sleep 0.2; done\n'
                "kill $S\n"
            )
            # A build sandbox has no /etc/dbus-1: name the bus settings that ship with dbus.
            conf = Path(shutil.which("dbus-run-session")).resolve().parents[1] / "share/dbus-1/session.conf"
            bus = [f"--config-file={conf}"] if conf.exists() else []
            done = subprocess.run(["dbus-run-session", *bus, "--", "bash", "-ec", script], capture_output=True, text=True, timeout=60)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertEqual(log.read_text(), repr(["--select", str(target)]) + "\n")


if __name__ == "__main__":
    unittest.main()
