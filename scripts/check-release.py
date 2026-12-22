"""Offline behavior checks for release.py. No GitHub calls or tag creation."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest

SCRIPT = Path(__file__).with_name("release.py").resolve()
SHA = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
VERSION = subprocess.check_output(["cargo", "pkgid", "--locked"], text=True).strip().split("#")[-1].split("@")[-1]
PREFIX = f"PureViewer-{VERSION}"


class Release(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        # Keep the real gh unreachable even if the stub cannot execute.
        git = self.root / "git"
        git.write_text("""#!/bin/sh
if [ "$*" = "show $CHECKED_SHA:CHANGELOG.md" ]; then
    printf '%s' "$CHANGELOG"
else
    exec "$REAL_GIT" "$@"
fi
""")
        git.chmod(0o755)
        (self.root / "cat").symlink_to(shutil.which("cat"))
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

    def publish(self, **overrides):
        gh = self.root / "gh"
        gh.write_text("""#!/bin/sh
case "$*" in
    "api "*/actions/runs/42) echo "$RUN" ;;
    "api "*/commits/refs/tags/*) echo "$COMMIT" ;;
    "api "*/releases*) echo "$EXISTING" ;;
    "release create "*) echo "$*" > "$RECORD"; cat > "$RECORD.notes" ;;
    *) exit 2 ;;
esac
""")
        gh.chmod(0o755)
        run = dict(path=".github/workflows/rust-ci.yml", conclusion="success",
                   head_sha=SHA, event="push", head_branch=f"v{VERSION}",
                   actor=dict(login="4ndrs"), triggering_actor=dict(login="4ndrs"))
        env = dict(os.environ, PATH=str(self.root),
                   CHECKED_SHA=SHA, REAL_GIT=shutil.which("git"),
                   CHANGELOG=f"## Unreleased\nFuture\n## [{VERSION}] - 2026-01-01\n\n"
                             "### Added\n\n- **Zoom** with `+`.\n\n## [0.0.0]\nOlder\n",
                   RUN=json.dumps(run), COMMIT=json.dumps(dict(sha=SHA)), EXISTING="", RECORD=str(self.root / "created"),
                   RELEASE_SHA=SHA, RUN_ID="42", RELEASE_TAG=f"v{VERSION}")
        if "run_fields" in overrides:
            run.update(overrides.pop("run_fields"))
            env["RUN"] = json.dumps(run)
        env.update(overrides)
        return subprocess.run([sys.executable, SCRIPT, "publish", self.assets],
                              env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True)

    def test_workflow_isolates_release_from_documentation(self):
        self.assertEqual(self.prepare().returncode, 0)
        checkout = self.root / "checkout"
        docs = checkout / "assets"
        docs.mkdir(parents=True)
        (docs / "Fit.webp").write_bytes(b"documentation")
        runner = self.root / "runner"
        runner.mkdir()

        # Simulate the workflow paths without executing workflow code.
        workflow = Path(".github/workflows/publish.yml").read_text()
        destination = workflow.split("path: ", 1)[1].splitlines()[0]
        source = workflow.split("scripts/release.py publish ", 1)[1].splitlines()[0]
        download = checkout / destination.replace("${{ runner.temp }}", str(runner))
        self.assertEqual(download.parent, runner)
        self.assertIn(f'run: mkdir "$RUNNER_TEMP/{download.name}"', workflow)
        download.mkdir()
        shutil.copytree(self.assets, download, dirs_exist_ok=True)
        self.assets = checkout / source.strip('"').replace("$RUNNER_TEMP", str(runner))
        self.assertEqual(self.assets, download)
        result = self.publish()
        self.assertEqual(result.returncode, 0, result.stderr)
        record = self.root / "created"
        command = record.read_text()
        self.assertNotIn("Fit.webp", command)
        self.assertEqual(command.count(str(download) + "/"), 6)
        for asset in download.iterdir():
            self.assertIn(str(asset), command)

        record.unlink()
        shutil.copy(docs / "Fit.webp", download)
        self.assertIn("Unexpected release files", self.publish().stderr)
        self.assertFalse(record.exists())

    def test_publication(self):
        self.assertEqual(self.prepare().returncode, 0)
        result = self.publish()
        self.assertEqual(result.returncode, 0, result.stderr)
        command = (self.root / "created").read_text()
        self.assertIn(f"release create v{VERSION} ", command)
        self.assertIn("--verify-tag", command)
        self.assertIn("--notes-file -", command)
        self.assertNotIn("--generate-notes", command)
        self.assertEqual((self.root / "created.notes").read_text(),
                         "### Added\n\n- **Zoom** with `+`.\n\n"
                         f"[Full history](https://github.com/4ndrs/pureviewer/commits/v{VERSION})\n")
        for asset in self.assets.iterdir():
            self.assertIn(asset.name, command)

    def test_only_headings_outside_fences_delimit_notes(self):
        self.assertEqual(self.prepare().returncode, 0)
        body = (f"Example\n\n````md\n```\n## [{VERSION}]\n````\n"
                "  ~~~text\n## Older\n  ~~~~\nEnd")
        result = self.publish(CHANGELOG=f"# Changes\n   ## [{VERSION}]\n{body}\n ## Older\nOld")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / "created.notes").read_text(),
                         f"{body}\n\n[Full history](https://github.com/4ndrs/pureviewer/commits/v{VERSION})\n")

    def test_invalid_notes_never_create_a_release(self):
        self.assertEqual(self.prepare().returncode, 0)
        for notes in ("", f"## [{VERSION}0]\nOther version",
                      f"## [{VERSION}]\n \n## Older\nOld notes",
                      f"~~~md\n## [{VERSION}]\nExample\n~~~",
                      f"## [{VERSION}]\nOne\n   ## [{VERSION}]\nTwo",
                      f"## [{VERSION}]\nOne\n```\n~~~",
                      f"## [{VERSION}]\nOne\n## [{VERSION}] - 2026-01-01\nTwo"):
            with self.subTest(notes=notes):
                result = self.publish(CHANGELOG=notes)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("CHANGELOG.md", result.stderr)
                self.assertFalse((self.root / "created").exists())

    def test_refusals_never_create_a_release(self):
        self.assertEqual(self.prepare().returncode, 0)
        for override in (dict(RELEASE_SHA="0" * 40), dict(RELEASE_TAG="v0.0.0"),
                         dict(EXISTING=f"v{VERSION}"), dict(COMMIT=""),
                         dict(COMMIT=json.dumps(dict(sha="0" * 40))),
                         dict(run_fields=dict(path="wrong.yml")),
                         dict(run_fields=dict(conclusion="failure")),
                         dict(run_fields=dict(event="pull_request")),
                         dict(run_fields=dict(triggering_actor=dict(login="other"))),
                         dict(run_fields=dict(actor=dict(login="other")))):
            with self.subTest(override=override):
                self.assertNotEqual(self.publish(**override).returncode, 0)
        (self.assets / "SHA256SUMS").write_text("bad")
        self.assertIn("Invalid release checksums", self.publish().stderr)
        (self.assets / f"{PREFIX}-x86_64.dmg").unlink()
        self.assertIn("Missing or empty", self.publish().stderr)
        self.assertFalse((self.root / "created").exists())


if __name__ == "__main__":
    unittest.main()
