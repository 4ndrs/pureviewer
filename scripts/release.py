"""Assemble ad hoc Rust CI artifacts and read the reviewed release notes."""
import hashlib
import os
import re
from pathlib import Path
import subprocess
import sys
import tomllib


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def version_at(sha):
    manifest = output("git", "show", f"{sha}:Cargo.toml")
    return tomllib.loads(manifest)["package"]["version"]


def changelog_headings(lines):
    fence = None
    for index, line in enumerate(lines):
        if fence:
            if re.fullmatch(rf" {{0,3}}{fence}{fence[0]}*[ \t]*", line):
                fence = None
        elif opening := re.match(r" {0,3}(`{3,}|~{3,})", line):
            fence = opening[1]
        elif heading := re.fullmatch(r" {0,3}##(?:[ \t]+(.*))?", line):
            yield index, (heading[1] or "").strip()
    require(not fence, "Unclosed code fence in CHANGELOG.md")


def release_notes(sha, version, repo):
    changelog = subprocess.check_output(["git", "show", f"{sha}:CHANGELOG.md"], text=True)
    lines = changelog.split("\n")
    headings = list(changelog_headings(lines))
    headings.append((len(lines), ""))
    heading = re.compile(rf"\[{re.escape(version)}\](?: - \d{{4}}-\d{{2}}-\d{{2}})?")
    entries = []
    for (start, title), (end, _) in zip(headings, headings[1:]):
        if heading.fullmatch(title):
            entries.append("\n".join(lines[start + 1:end]).strip("\n"))
    require(len(entries) == 1 and entries[0].strip(),
            f"Expected exactly one nonempty [{version}] section in CHANGELOG.md")
    return f"{entries[0]}\n\n[Full history](https://github.com/{repo}/commits/v{version})\n"


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def checksum(path):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size,
            f"Missing or empty asset: {path}")
    return f"{sha(path)}  {path.name}\n"


def images(prefix):
    return {arch: f"{prefix}-{arch}.dmg" for arch in ("arm64", "x86_64")}


def files(prefix):
    return [*images(prefix).values(), f"{prefix}-source.tar.gz", "LICENSE",
            "THIRD-PARTY-NOTICES.txt"]


def manifest(directory, prefix):
    return "".join(checksum(directory / name) for name in files(prefix))


def prepare(directory):
    sha = os.environ["GITHUB_SHA"]
    require(output("git", "rev-parse", "HEAD") == sha, "Unexpected checkout")
    prefix = "PureViewer-" + version_at(sha)
    assets = directory / "assets"
    assets.mkdir()
    notices = []
    for arch, name in images(prefix).items():
        image = directory / name
        require(checksum(image) == image.with_suffix(".dmg.sha256").read_text(),
                f"Checksum mismatch: {image}")
        image.rename(assets / image.name)
        text = (directory / f"{arch}.txt").read_text().strip()
        require(text, f"Missing notices for {arch}")
        notices.append(f"macOS {arch}\n\n{text}\n")
    (assets / "THIRD-PARTY-NOTICES.txt").write_text("\n".join(notices))
    (assets / "LICENSE").write_bytes(subprocess.check_output(["git", "show", f"{sha}:LICENSE"]))
    subprocess.run(["git", "archive", "--format=tar.gz", f"--prefix={prefix}/",
                    "-o", assets / f"{prefix}-source.tar.gz", sha], check=True)
    (assets / "SHA256SUMS").write_text(manifest(assets, prefix))
    subprocess.run(["shasum", "-a", "256", "-c", "SHA256SUMS"], cwd=assets, check=True)


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] != "prepare":
        raise SystemExit("Usage: release.py prepare DIRECTORY")
    prepare(Path(sys.argv[2]))
