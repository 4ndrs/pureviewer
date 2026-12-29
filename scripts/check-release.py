"""Offline behavior checks for release.py. No GitHub calls or tag creation."""
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import release

SCRIPT = Path(__file__).with_name("release.py").resolve()
SHA = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
VERSION = subprocess.check_output(["cargo", "pkgid", "--locked"], text=True).strip().split("#")[-1].split("@")[-1]
PREFIX = f"PureViewer-{VERSION}"


class Release(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.assets = self.root / "assets"
        for arch in ("arm64", "x86_64"):
            name = f"{PREFIX}-{arch}.dmg"
            (self.root / name).write_bytes(arch.encode())
            (self.root / (name + ".sha256")).write_text(
                f"{hashlib.sha256(arch.encode()).hexdigest()}  {name}\n")
            (self.root / (arch + ".txt")).write_text(arch)

    def prepare(self):
        return subprocess.run([sys.executable, SCRIPT, "prepare", self.root],
                              env=dict(os.environ, GITHUB_SHA=SHA), capture_output=True, text=True)

    def test_complete_review_bundle(self):
        result = self.prepare()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.assets / "LICENSE").read_bytes(), Path("LICENSE").read_bytes())
        with tarfile.open(self.assets / f"{PREFIX}-source.tar.gz") as archive:
            self.assertEqual(archive.extractfile(f"{PREFIX}/Cargo.toml").read(),
                             subprocess.check_output(["git", "show", f"{SHA}:Cargo.toml"]))
        notices = (self.assets / "THIRD-PARTY-NOTICES.txt").read_text()
        for arch in ("arm64", "x86_64"):
            self.assertIn(arch, notices)
        subprocess.run(["shasum", "-a", "256", "-c", "SHA256SUMS"], cwd=self.assets, check=True)

    def test_bad_image_checksum(self):
        (self.root / f"{PREFIX}-arm64.dmg").write_text("wrong")
        self.assertIn("Checksum mismatch", self.prepare().stderr)

    def test_only_headings_outside_fences_delimit_notes(self):
        body = (f"Example\n\n````md\n```\n## [{VERSION}]\n````\n"
                "  ~~~text\n## Older\n  ~~~~\nEnd")
        text = f"# Changes\n   ## [{VERSION}]\n{body}\n ## Older\nOld"
        with patch("subprocess.check_output", return_value=text):
            self.assertEqual(release.release_notes(SHA, VERSION, "4ndrs/pureviewer"),
                             f"{body}\n\n[Full history](https://github.com/4ndrs/pureviewer/commits/v{VERSION})\n")

    def test_invalid_notes_never_create_a_release(self):
        for notes in ("", f"## [{VERSION}0]\nOther version",
                      f"## [{VERSION}]\n \n## Older\nOld notes",
                      f"~~~md\n## [{VERSION}]\nExample\n~~~",
                      f"## [{VERSION}]\nOne\n   ## [{VERSION}]\nTwo",
                      f"## [{VERSION}]\nOne\n```\n~~~",
                      f"## [{VERSION}]\nOne\n## [{VERSION}] - 2026-01-01\nTwo"):
            with self.subTest(notes=notes), patch("subprocess.check_output", return_value=notes):
                with self.assertRaisesRegex(SystemExit, "CHANGELOG.md"):
                    release.release_notes(SHA, VERSION, "4ndrs/pureviewer")


if __name__ == "__main__":
    unittest.main()
