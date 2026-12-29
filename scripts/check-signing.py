"""Offline checks for the local Mac release steps. No credentials or network."""
import os
import plistlib
import tempfile
from contextlib import nullcontext
from pathlib import Path
import unittest
from unittest.mock import patch

import macos_release as mac


class Signing(unittest.TestCase):
    def test_external_video_requires_only_the_library_validation_exception(self):
        for entitlements in ({}, {"com.apple.security.get-task-allow": True},
                             {**mac.ENTITLEMENTS, "com.apple.security.get-task-allow": True}):
            with self.subTest(entitlements=entitlements), self.assertRaises(ValueError):
                mac.check_entitlements(entitlements)
        mac.check_entitlements({"com.apple.security.cs.disable-library-validation": True})


    def test_signed_build_requires_expected_identity_team_timestamp_and_runtime(self):
        info = ("Identifier=dev.4ndrs.pureviewer\nCodeDirectory v=20500 flags=0x10000(runtime)\n"
                "Authority=Developer ID Application: Example (TESTTEAM01)\nTimestamp=example")
        with patch.dict(os.environ, PUREVIEWER_TEAM_ID="TESTTEAM01", PUREVIEWER_IDENTITY="A"*40), \
                patch.object(mac, "run", return_value=info) as run, \
                patch.object(mac, "read_entitlements", return_value=mac.ENTITLEMENTS):
            app = Path("PureViewer.app")
            mac.verify_signature(app, mac.BUNDLE)
            self.assertTrue(any("A"*40 in str(arg) for arg in run.call_args_list[0].args))
            for field in ("TESTTEAM01", "Timestamp", "runtime", "Developer ID Application", mac.BUNDLE):
                run.return_value = info.replace(field, "other")
                with self.subTest(field=field), self.assertRaises(ValueError):
                    mac.verify_signature(app, mac.BUNDLE)


    def test_only_the_expected_bundle_can_be_signed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            app = root / "PureViewer.app"
            contents = app / "Contents"
            (contents / "Resources").mkdir(parents=True)
            (contents / "Resources/PureViewer.icns").write_bytes(b"icon")
            info = dict(CFBundleVersion="1", CFBundleShortVersionString="1",
                        CFBundleIconFile="PureViewer.icns", CFBundleIdentifier=mac.BUNDLE,
                        CFBundleExecutable="pureviewer")
            shortcut = root / "Applications"
            shortcut.symlink_to("/Applications")

            def inspect(stage="adhoc", arch="arm64", **override):
                (contents / "Info.plist").write_bytes(plistlib.dumps({**info, **override}))
                with patch.object(mac, "mounted", return_value=nullcontext(app)), \
                        patch.object(mac, "run", return_value="arm64"), \
                        patch.object(mac, "verify_signature"), patch.object(mac, "assess"):
                    mac.inspect(root / "test.dmg", arch, "1", stage)

            inspect()
            for field in info:
                with self.subTest(field=field), self.assertRaises(ValueError):
                    inspect(**{field: "other"})
            for bad in [dict(arch="x86_64"), dict(stage="unknown")]:
                with self.subTest(bad=bad), self.assertRaises(ValueError):
                    inspect(**bad)
            shortcut.unlink()
            shortcut.symlink_to("/elsewhere")
            with self.assertRaises(ValueError):
                inspect()


if __name__ == "__main__":
    unittest.main()
