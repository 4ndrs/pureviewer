"""Local macOS steps. Never run these with a signing identity in CI."""
import json
import os
import plistlib
import re
import subprocess
import tempfile
from contextlib import contextmanager
from pathlib import Path

BUNDLE = "dev.4ndrs.pureviewer"
# Experimental video loads a user-supplied libmpv, often built from source.
ENTITLEMENTS = {"com.apple.security.cs.disable-library-validation": True}


def check_entitlements(actual):
    if actual != ENTITLEMENTS:
        raise ValueError("Unexpected application entitlements")


def run(*args):
    # Keep certificate details and notary responses on the signing Mac.
    result = subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    if result.returncode:
        raise ValueError(f"{args[0]} {args[1]} failed for {Path(args[-1]).name}")
    return result.stdout


@contextmanager
def mounted(image):
    run("hdiutil", "verify", image)
    with tempfile.TemporaryDirectory() as tmp:
        mount = Path(tmp) / "volume"
        run("hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", mount, image)
        try:
            yield mount / "PureViewer.app"
        finally:
            run("hdiutil", "detach", mount)


def signing_identity():
    identity = os.environ["PUREVIEWER_IDENTITY"]
    if not re.fullmatch("[a-fA-F0-9]{40}", identity):
        raise ValueError("Specify the Developer ID Application certificate fingerprint")
    return identity


def read_entitlements(path):
    with tempfile.TemporaryDirectory() as tmp:
        plist = Path(tmp) / "entitlements.plist"
        run("codesign", "--display", "--entitlements", plist, "--xml", path)
        return plistlib.loads(plist.read_bytes())


def verify_signature(path, identifier, adhoc=False):
    requirement = [] if adhoc else [
        f'-R=anchor apple generic and certificate leaf = H"{signing_identity()}"'
    ]
    run("codesign", "--verify", "--deep", "--strict", *requirement, path)
    info = run("codesign", "--display", "--verbose=4", path)
    if f"Identifier={identifier}" not in info.splitlines():
        raise ValueError(f"Unexpected identifier for {path.name}")
    if adhoc:
        if "Signature=adhoc" not in info.splitlines():
            raise ValueError("Expected an ad hoc CI input")
        return
    team = os.environ["PUREVIEWER_TEAM_ID"]
    if not (re.fullmatch("[A-Z0-9]{10}", team)
            and re.search(rf"^Authority=Developer ID Application: .* \({team}\)$", info, re.M)
            and re.search(r"^Timestamp=.+", info, re.M)):
        raise ValueError(f"Wrong team, signing authority or timestamp for {path.name}")
    if path.suffix == ".app":
        if not re.search(r"^CodeDirectory .*\bruntime\b", info, re.M):
            raise ValueError("Hardened runtime is missing")
        check_entitlements(read_entitlements(path))


def assess(path, kind, *options):
    verdict = run("spctl", "--assess", "--verbose=4", "--type", kind, *options, path)
    if "source=Notarized Developer ID" not in verdict.splitlines():
        raise ValueError(f"Missing Gatekeeper approval for {path.name}")


def inspect(image, arch, version, stage):
    if stage not in ("adhoc", "signed", "stapled"):
        raise ValueError("Unknown verification stage")
    if stage != "adhoc":
        verify_signature(image, BUNDLE + ".dmg")
    if stage == "stapled":
        run("xcrun", "stapler", "validate", image)
        assess(image, "open", "--context", "context:primary-signature")
    with mounted(image) as app:
        shortcut = app.parent / "Applications"
        if (app.is_symlink() or not shortcut.is_symlink()
                or os.readlink(shortcut) != "/Applications"):
            raise ValueError(f"Unexpected disk image layout in {image.name}")
        contents = app / "Contents"
        binary = contents / "MacOS/pureviewer"
        info = plistlib.loads((contents / "Info.plist").read_bytes())
        if (info["CFBundleIdentifier"] != BUNDLE or info["CFBundleExecutable"] != "pureviewer"
                or info["CFBundleIconFile"] != "PureViewer.icns"
                or not (contents / "Resources/PureViewer.icns").is_file()
                or info["CFBundleVersion"] != version or info["CFBundleShortVersionString"] != version
                or run("lipo", "-archs", binary).strip() != arch):
            raise ValueError(f"Unexpected app in {image.name}")
        verify_signature(app, BUNDLE, adhoc=stage == "adhoc")
        if stage == "stapled":
            assess(app, "execute")
    print(f"Verified {stage} {image.name}")


def sign(source, image, arch, version):
    identity = signing_identity()
    if not re.fullmatch("[A-Z0-9]{10}", os.environ["PUREVIEWER_TEAM_ID"]):
        raise ValueError("Specify the expected Apple team")
    with tempfile.TemporaryDirectory() as tmp:
        volume = Path(tmp)
        app = volume / "PureViewer.app"
        with mounted(source) as original:
            run("ditto", original, app)
        (volume / "Applications").symlink_to("/Applications")
        with tempfile.NamedTemporaryFile() as permissions:
            plistlib.dump(ENTITLEMENTS, permissions)
            permissions.flush()
            run("codesign", "--force", "--options", "runtime", "--timestamp",
                "--entitlements", permissions.name, "--sign", identity, app)
        verify_signature(app, BUNDLE)
        run("hdiutil", "create", "-volname", "PureViewer", "-srcfolder", volume, "-format", "UDZO", image)
    run("codesign", "--timestamp", "--identifier", BUNDLE + ".dmg", "--sign", identity, image)
    inspect(image, arch, version, "signed")


def notarize(image, arch, version):
    result = json.loads(run("xcrun", "notarytool", "submit", "--keychain-profile",
                            os.environ["PUREVIEWER_NOTARY_PROFILE"], "--wait",
                            "--output-format", "json", image))
    if result["status"] != "Accepted":
        raise ValueError(f"Notarization was not accepted for {image.name}")
    run("xcrun", "stapler", "staple", image)
    inspect(image, arch, version, "stapled")
