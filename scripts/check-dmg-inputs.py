"""Exercise the PR packaging decision with real Git trees, without building a DMG."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).with_name("dmg-inputs.py").resolve()


class Packaging(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.git("init", "-q")
        self.change("packaging/macos/Info.plist")
        self.base = self.tree()

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.root, text=True).strip()

    def tree(self):
        self.git("add", "-A")
        return self.git("write-tree")

    def change(self, name):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(name)

    def decision(self):
        return subprocess.check_output(
            [sys.executable, SCRIPT, self.base, self.tree()], cwd=self.root, text=True
        ).strip()

    def test_viewer_and_documentation_changes_skip_disk_images(self):
        self.change("src/view.rs")
        self.change("docs/usage.md")
        self.assertEqual(self.decision(), "false")

    def test_build_packaging_and_workflow_changes_require_both_images(self):
        for name in (
            "Cargo.toml", "Cargo.lock", "build.rs", ".cargo/config.toml",
            ".github/workflows/rust-ci.yml", "scripts/package-macos.sh",
            "packaging/macos/PureViewer.iconset/icon.png", "LICENSE",
            "src/finder.m", "src/loading/image_io.c", "rust-toolchain.toml",
        ):
            with self.subTest(path=name):
                self.change(name)
                self.assertEqual(self.decision(), "true")
                self.base = self.tree()

    def test_removing_or_renaming_a_package_input_still_builds_images(self):
        plist = self.root / "packaging/macos/Info.plist"
        plist.rename(self.root / "moved.txt")
        self.assertEqual(self.decision(), "true")
        (self.root / "moved.txt").unlink()
        self.assertEqual(self.decision(), "true")

    def test_unknown_base_fails_instead_of_skipping(self):
        with self.assertRaises(subprocess.CalledProcessError):
            subprocess.check_output(
                [sys.executable, SCRIPT, "missing", self.tree()],
                cwd=self.root, stderr=subprocess.PIPE,
            )


if __name__ == "__main__":
    unittest.main()
