"""Verify one signed tag and Actions run at every step of a local release."""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

import macos_release as mac
import release
from release import sha

REPO = "4ndrs/pureviewer"
API = f"repos/{REPO}"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def gh(*args):
    return json.loads(subprocess.check_output(["gh", *args]))


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def download(endpoint, path):
    # Only the release asset endpoint requires the binary Accept header.
    headers = ["-H", "Accept: application/octet-stream"] if "/releases/assets/" in endpoint else []
    with path.open("xb") as f:
        subprocess.run(["gh", "api", *headers, endpoint], stdout=f, check=True)


def unpack(archive, expected, names, dest):
    require("sha256:" + sha(archive) == expected, f"Bad digest for {archive.name}")
    with zipfile.ZipFile(archive) as z:
        require(sorted(z.namelist()) == sorted(names), f"Wrong contents in {archive.name}")
        for name in names:
            with z.open(name) as src, (dest / name).open("xb") as out:
                shutil.copyfileobj(src, out)
            require((dest / name).stat().st_size, f"Empty artifact {name}")


class Build:
    def __init__(self, tag, run, root):
        require(re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag) and run > 0,
                "Expected vMAJOR.MINOR.PATCH and a positive workflow run ID")
        self.tag, self.run, self.root = tag, run, root
        self.version = tag[1:]
        prefix = f"PureViewer-{self.version}"
        self.images = {"arm64": f"{prefix}-arm64.dmg", "x86_64": f"{prefix}-x86_64.dmg"}
        self.prefix = prefix
        self.files = [*self.images.values(), f"{prefix}-source.tar.gz", "LICENSE",
                      "THIRD-PARTY-NOTICES.txt"]
        self.dist = root / "dist"

    def verify_tag(self):
        ref = f"refs/tags/{self.tag}"
        signer = os.environ["PUREVIEWER_TAG_SIGNER"].upper()
        require(re.fullmatch("[0-9A-F]{40}", signer), "Use the trusted GPG primary fingerprint")
        status = subprocess.run(["git", "verify-tag", "--raw", ref], capture_output=True,
                                text=True, check=True).stderr
        signatures = [line.split()[-1] for line in status.splitlines()
                      if line.startswith("[GNUPG:] VALIDSIG ")]
        require(signatures == [signer], "Unexpected release tag signer")
        remote = gh("api", f"{API}/git/ref/tags/{self.tag}")["object"]
        require(remote["type"] == "tag" and remote["sha"] == git("rev-parse", ref),
                "Remote tag differs from the verified tag")
        header = git("cat-file", "tag", ref).split("\n\n", 1)[0].splitlines()
        require(f"tag {self.tag}" in header and "type commit" in header, "Unexpected tag target")
        commit = git("rev-parse", ref + "^{commit}")
        require(release.version_at(commit) == self.version, "Version mismatch")
        return commit

    def check_run(self, run, commit):
        require(run["path"] == ".github/workflows/rust-ci.yml" and run["id"] == self.run
                and run["head_repository"]["full_name"] == REPO
                and run["actor"]["login"] == run["triggering_actor"]["login"] == "4ndrs"
                and (run["event"], run["head_branch"]) in
                {("push", self.tag), ("workflow_dispatch", "main"), ("workflow_dispatch", self.tag)}
                and run["head_sha"] == commit and run["status"] == "completed"
                and run["conclusion"] == "success", "Expected successful owner CI for the signed tag")

    def fetch(self, commit, dest):
        endpoint = f"{API}/actions/runs/{self.run}"
        self.check_run(gh("api", endpoint), commit)
        name = f"release-{commit}"
        items = gh("api", endpoint + "/artifacts")["artifacts"]
        matches = [a for a in items if a["name"] == name]
        require(len(matches) == 1, "Missing or duplicate release artifact")
        item = matches[0]
        source = item["workflow_run"]
        require(not item["expired"] and source["id"] == self.run
                and source["head_sha"] == commit, "Expired or unrelated build artifact")
        archive = self.root / (name + ".zip")
        new = not archive.exists()
        path = dest / archive.name if new else archive
        if new:
            download(f"{API}/actions/artifacts/{item['id']}/zip", path)
        unpack(path, item["digest"], self.files + ["SHA256SUMS"], dest)
        if new:
            path.rename(archive)

    def inputs(self, dest):
        commit = self.verify_tag()
        self.fetch(commit, dest)
        original = release.manifest(dest, self.prefix)
        require((dest / "SHA256SUMS").read_text() == original, "Invalid release checksums")
        print(f"Verified {self.tag} at {commit}, run {self.run}")
        return original

    def notes(self):
        return release.release_notes(self.verify_tag(), self.version, REPO)

    def verify_downloads(self, draft):
        info = gh("release", "view", self.tag, "--repo", REPO, "--json", "databaseId")
        endpoint = f"{API}/releases/{info['databaseId']}"
        metadata = gh("api", endpoint)
        require(metadata["tag_name"] == self.tag and metadata["draft"] == draft,
                "Unexpected release tag or draft state")
        require((metadata["body"] or "").replace("\r\n", "\n").strip() == self.notes().strip(),
                "Unexpected release notes")
        assets = metadata["assets"]
        require(sorted(a["name"] for a in assets) == sorted(self.files + ["SHA256SUMS"]),
                "Unexpected release asset set")
        with tempfile.TemporaryDirectory(dir=self.root) as tmp:
            for asset in assets:
                name = asset["name"]
                path = Path(tmp) / name
                download(f"{API}/releases/assets/{asset['id']}", path)
                require(sha(path) == sha(self.dist / name), f"Download mismatch for {name}")
        print("Verified draft downloads" if draft else "Verified public downloads")
        return endpoint

    def publish(self):
        endpoint = self.verify_downloads(draft=True)
        self.verify_tag()
        gh("api", "-X", "PATCH", endpoint, "-F", "draft=false")
        self.verify_downloads(draft=False)

    def sign(self, tmp, original):
        signed = self.root / "signed"
        require(not signed.exists(), "Already signed this build")
        stage = tmp / "signed"
        stage.mkdir()
        for arch, name in self.images.items():
            mac.sign(tmp / name, stage / name, arch, self.version)
            (stage / (name + ".sha256")).write_text(sha(stage / name))
        (stage / "original").write_text(original)
        stage.rename(signed)

    def notarize(self, tmp):
        require(not self.dist.exists(), "Final files already exist")
        signed = self.root / "signed"
        for arch, name in self.images.items():
            require(sha(signed / name) == (signed / (name + ".sha256")).read_text(),
                    f"Signed image changed: {name}")
            mac.inspect(signed / name, arch, self.version, "signed")

        # Keep each successful submission if the other architecture needs a retry.
        for arch, name in self.images.items():
            ticketed = self.root / name
            receipt = self.root / (name + ".sha256")
            if ticketed.exists():
                require(sha(ticketed) == receipt.read_text(), "Stapled image changed")
                mac.inspect(ticketed, arch, self.version, "stapled")
            else:
                shutil.copyfile(signed / name, tmp / name)
                mac.notarize(tmp / name, arch, self.version)
                receipt.write_text(sha(tmp / name))
                (tmp / name).rename(ticketed)
            shutil.copyfile(ticketed, tmp / name)

        stage = tmp / "dist"
        stage.mkdir()
        for name in self.files:
            (tmp / name).rename(stage / name)
        (stage / "SHA256SUMS").write_text(release.manifest(stage, self.prefix))
        stage.rename(self.dist)

    def execute(self, step, tmp):
        original = self.inputs(tmp)
        if step in ("verify", "sign"):
            for arch, name in self.images.items():
                mac.inspect(tmp / name, arch, self.version, "adhoc")
            if step == "sign":
                self.sign(tmp, original)
            return

        require((self.root / "signed/original").read_text() == original, "Build inputs changed")
        if step == "notarize":
            self.notarize(tmp)
            return

        sums = self.dist / "SHA256SUMS"
        require(not sums.is_symlink() and sorted(p.name for p in self.dist.iterdir())
                == sorted(self.files + ["SHA256SUMS"]), "Unexpected release files")
        require(sums.read_text() == release.manifest(self.dist, self.prefix), "Release bytes changed")
        for name in self.files:
            digest = ((self.root / (name + ".sha256")).read_text()
                      if name in self.images.values() else sha(tmp / name))
            require(digest == sha(self.dist / name), f"Changed file {name}")
        for arch, name in self.images.items():
            mac.inspect(self.dist / name, arch, self.version, "stapled")
        if step == "draft":
            notes = self.notes()
            existing = existing_release_tags()
            require(self.tag not in existing, "Release or draft already exists")
            subprocess.run(["gh", "release", "create", self.tag, "--repo", REPO, "--draft",
                            "--verify-tag", "--notes-file", "-", "--title", f"PureViewer {self.version}",
                            *(self.dist / name for name in self.files), sums], input=notes, text=True, check=True)
            self.verify_downloads(draft=True)
        elif step == "publish":
            self.publish()
        elif step == "verify-public":
            self.verify_downloads(draft=False)


def existing_release_tags():
    return subprocess.check_output(
        ["gh", "api", f"{API}/releases", "--paginate", "--jq", ".[].tag_name"],
        text=True).splitlines()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("step", choices=["verify", "sign", "notarize", "draft", "publish", "verify-public"])
    parser.add_argument("tag")
    parser.add_argument("run", type=int)
    args = parser.parse_args()
    require(sys.platform == "darwin" and not os.getenv("GITHUB_ACTIONS"),
            "Release steps require a local Mac")
    os.umask(0o077)
    os.chdir(Path(__file__).resolve().parents[1])
    root = Path("target") / f"release-{args.tag}-{args.run}"
    build = Build(args.tag, args.run, root)
    root.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        build.execute(args.step, Path(tmp))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError, zipfile.BadZipFile) as e:
        sys.exit(f"Release stopped: {e}")
