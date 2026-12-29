"""Offline checks for the local Mac release steps. No credentials or network."""
import os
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


if __name__ == "__main__":
    unittest.main()
