"""Offline release checks. No GitHub writes, signing keys or notarization."""
import hashlib
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

import distribute
import release


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.build = distribute.Build("v1.2.3", 42, self.root)

    def test_only_checked_owner_builds_of_the_signed_commit_are_accepted(self):
        owner = dict(login="4ndrs")
        run = dict(path=".github/workflows/rust-ci.yml", event="push", head_branch="v1.2.3",
                   actor=owner, triggering_actor=owner, head_sha="abc", id=42,
                   head_repository={"full_name": "4ndrs/pureviewer"},
                   status="completed", conclusion="success")
        self.build.check_run(run, "abc")
        self.build.check_run({**run, "event": "workflow_dispatch", "head_branch": "main"}, "abc")
        for key, value in [("event", "pull_request"), ("head_sha", "other"), ("id", 1),
                           ("head_branch", "main"), ("path", "other.yml"),
                           ("head_repository", {"full_name": "other/repo"}),
                           ("actor", dict(login="other")), ("triggering_actor", dict(login="other")),
                           ("conclusion", "failure"), ("status", "queued")]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.build.check_run({**run, key: value}, "abc")

    def test_non_owner_cannot_create_or_publish_even_an_approved_build(self):
        for step in ("draft", "publish"):
            with self.subTest(step=step), patch("distribute.gh", return_value={"login": "other"}) as api, \
                    patch("subprocess.run") as command:
                with self.assertRaisesRegex(ValueError, "owner"):
                    self.build.execute(step, self.root)
                api.assert_called_once_with("api", "user")
                command.assert_not_called()

    def test_changed_tag_after_download_cannot_publish(self):
        with patch.object(self.build, "verify_downloads", return_value="draft"), \
                patch.object(self.build, "verify_tag", side_effect=ValueError("Tag changed")), \
                patch("distribute.gh") as github:
            with self.assertRaisesRegex(ValueError, "Tag changed"):
                self.build.publish()
            github.assert_not_called()

    def test_verified_draft_and_public_downloads_bracket_publication(self):
        events = []

        def downloads(draft):
            events.append("draft" if draft else "public")
            return "releases/123"

        with patch.object(self.build, "verify_downloads", downloads), \
                patch.object(self.build, "verify_tag", lambda: events.append("tag")), \
                patch("distribute.gh", side_effect=lambda *args: events.append(args)):
            self.build.publish()
        self.assertEqual(events, ["draft", "tag", ("api", "-X", "PATCH", "releases/123",
                                                  "-F", "draft=false"), "public"])

    def test_exact_ci_archive_required_before_signing(self):
        archive = self.root / "artifact.zip"
        with zipfile.ZipFile(archive, "w") as z:
            z.writestr("LICENSE", b"original")
        digest = "sha256:" + hashlib.sha256(archive.read_bytes()).hexdigest()
        distribute.unpack(archive, digest, ["LICENSE"], self.root)
        self.assertEqual((self.root / "LICENSE").read_bytes(), b"original")
        with zipfile.ZipFile(archive, "a") as z:
            z.writestr("../unexpected", b"extra")
        for expected in [digest, "sha256:" + distribute.sha(archive)]:
            with self.assertRaises(ValueError):
                distribute.unpack(archive, expected, ["LICENSE"], self.root)

    def test_modified_input_stops_before_signing(self):
        with patch.object(self.build, "verify_tag", return_value="abc"), \
                patch.object(self.build, "fetch", return_value=None), \
                patch.object(distribute.mac, "sign") as sign:
            for name in self.build.files:
                (self.root / name).write_bytes(b"input")
            (self.root / "SHA256SUMS").write_text("wrong")
            with self.assertRaisesRegex(ValueError, "checksums"):
                self.build.execute("sign", self.root)
            sign.assert_not_called()


    def test_signing_requires_the_trusted_tag_signer(self):
        with patch.dict("os.environ", PUREVIEWER_TAG_SIGNER="A" * 40), \
                patch("subprocess.run") as verify, patch("distribute.gh") as github:
            verify.return_value.stderr = "[GNUPG:] VALIDSIG " + "B" * 40
            with self.assertRaisesRegex(ValueError, "signer"):
                self.build.verify_tag()
            github.assert_not_called()

    def test_rejected_submission_cannot_be_stapled(self):
        with patch.dict("os.environ", PUREVIEWER_NOTARY_PROFILE="test"), \
                patch.object(distribute.mac, "run", return_value='{"status":"Invalid"}') as run:
            with self.assertRaisesRegex(ValueError, "not accepted"):
                distribute.mac.notarize(self.root / "test.dmg", "arm64", "1.2.3")
            run.assert_called_once()

    def inputs(self, tmp):
        for name in self.build.files:
            (tmp / name).write_bytes(b"ci")
        return release.manifest(tmp, self.build.prefix)

    def execute(self, step):
        with tempfile.TemporaryDirectory(dir=self.root) as tmp:
            self.build.execute(step, Path(tmp))

    def test_incomplete_notarization_can_resume_but_cannot_create_a_draft(self):
        def sign(_, path, arch, version):
            path.write_bytes(b"signed")

        submissions = []

        def notarize(path, arch, version):
            submissions.append(arch)
            if len(submissions) == 2:
                raise ValueError("interrupted")
            path.write_bytes(b"stapled")

        with patch("distribute.gh", return_value={"login": "4ndrs"}), \
                patch.object(self.build, "inputs", self.inputs), patch.object(distribute.mac, "inspect"), \
                patch.object(distribute.mac, "sign", sign), patch.object(distribute.mac, "notarize", notarize), \
                patch("subprocess.run") as command:
            self.execute("sign")
            with self.assertRaisesRegex(ValueError, "interrupted"):
                self.execute("notarize")
            self.assertFalse(self.build.dist.exists())
            with self.assertRaises(FileNotFoundError):
                self.execute("draft")
            self.execute("notarize")
            self.assertEqual(submissions, ["arm64", "x86_64", "x86_64"])
            dist = self.build.dist
            self.assertEqual((dist / "SHA256SUMS").read_text(), release.manifest(dist, self.build.prefix))
            for name in self.build.files:
                expected = b"stapled" if name.endswith(".dmg") else b"ci"
                self.assertEqual((dist / name).read_bytes(), expected)
            (dist / "LICENSE").write_bytes(b"modified")
            (dist / "SHA256SUMS").write_text(release.manifest(dist, self.build.prefix))
            with self.assertRaisesRegex(ValueError, "Changed file"):
                self.execute("draft")
            command.assert_not_called()

    def test_draft_contains_only_reviewed_assets_and_changelog(self):
        with patch("distribute.gh", return_value={"login": "4ndrs"}), \
                patch.object(self.build, "inputs", self.inputs), patch.object(distribute.mac, "inspect"), \
                patch.object(distribute.mac, "sign", lambda src, path, *args: path.write_bytes(b"signed")), \
                patch.object(distribute.mac, "notarize", lambda path, *args: path.write_bytes(b"stapled")), \
                patch.object(self.build, "verify_tag", return_value="abc"), \
                patch.object(self.build, "verify_downloads") as check, \
                patch("distribute.existing_release_tags", return_value=[]) as tags, \
                patch("release.release_notes", return_value="Reviewed notes") as notes, \
                patch("subprocess.run") as command:
            self.execute("sign")
            self.execute("notarize")
            extra = self.build.dist / "Fit.webp"
            extra.write_bytes(b"unrelated")
            with self.assertRaisesRegex(ValueError, "Unexpected release files"):
                self.execute("draft")
            extra.unlink()
            tags.return_value = [self.build.tag]
            with self.assertRaisesRegex(ValueError, "already exists"):
                self.execute("draft")
            command.assert_not_called()
            tags.return_value = []
            self.execute("draft")
            notes.assert_called_with("abc", "1.2.3", "4ndrs/pureviewer")
            args = command.call_args.args[0]
            self.assertIn("--draft", args)
            self.assertIn("--verify-tag", args)
            self.assertIn("--notes-file", args)
            self.assertEqual(command.call_args.kwargs["input"], "Reviewed notes")
            self.assertEqual(set(args[-6:]), set(self.build.dist.iterdir()))
            check.assert_called_once_with(draft=True)

    def test_changed_draft_notes_block_publication(self):
        draft = dict(tag_name=self.build.tag, draft=True, body="Changed", assets=[])
        with patch("distribute.gh", side_effect=[{"databaseId": 1}, draft]), \
                patch.object(self.build, "verify_tag", return_value="abc"), \
                patch("release.release_notes", return_value="Approved"):
            with self.assertRaisesRegex(ValueError, "notes"):
                self.build.publish()

    def test_incorrect_draft_bytes_block_publication(self):
        names = self.build.files + ["SHA256SUMS"]
        self.build.dist.mkdir()
        for name in names:
            (self.build.dist / name).write_bytes(b"verified")
        draft = dict(tag_name=self.build.tag, draft=True, body="original",
                     assets=[dict(id=i, name=n) for i, n in enumerate(names)])

        def download(endpoint, path):
            path.write_bytes(b"mismatch")

        with patch("distribute.gh", side_effect=[{"databaseId": 1}, draft]) as github, \
                patch("distribute.download", download), patch.object(self.build, "notes", return_value="original"):
            with self.assertRaisesRegex(ValueError, "Download mismatch"):
                self.build.publish()
            self.assertEqual(github.call_count, 2)

    def test_gatekeeper_must_explicitly_accept_notarization(self):
        for result in ("assessments disabled", "source=Developer ID", ""):
            with patch.object(distribute.mac, "run", return_value=result), self.assertRaises(ValueError):
                distribute.mac.assess(self.root / "test.dmg", "open")


if __name__ == "__main__":
    unittest.main()
