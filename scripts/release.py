"""Assemble Rust CI artifacts or publish one explicitly selected, checked run."""
import hashlib
import json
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


def checksum(path):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size,
            f"Missing or empty asset: {path}")
    with path.open("rb") as stream:
        return f"{hashlib.file_digest(stream, 'sha256').hexdigest()}  {path.name}\n"


def manifest(directory, prefix):
    names = [f"{prefix}-{arch}.dmg" for arch in ("arm64", "x86_64")]
    names.extend([f"{prefix}-source.tar.gz", "LICENSE", "THIRD-PARTY-NOTICES.txt"])
    return "".join(checksum(directory / name) for name in names)


def prepare(directory):
    sha = os.environ["GITHUB_SHA"]
    require(output("git", "rev-parse", "HEAD") == sha, "Unexpected checkout")
    prefix = "PureViewer-" + version_at(sha)
    assets = directory / "assets"
    assets.mkdir()
    notices = []
    for arch in ("arm64", "x86_64"):
        image = directory / f"{prefix}-{arch}.dmg"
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


def publish(assets):
    sha = os.environ["RELEASE_SHA"]
    tag = os.environ["RELEASE_TAG"]
    run_id = os.environ["RUN_ID"]
    require(re.fullmatch(r"[a-f0-9]{40}", sha) and re.fullmatch(r"[1-9][0-9]*", run_id),
            "Expected full commit SHA and numeric run ID")
    repo = "4ndrs/pureviewer"
    api = f"repos/{repo}"
    run = json.loads(output("gh", "api", f"{api}/actions/runs/{run_id}"))
    require(run["path"] == ".github/workflows/rust-ci.yml"
            and run["conclusion"] == "success" and run["head_sha"] == sha
            and run["event"] in ("push", "workflow_dispatch")
            and run["actor"]["login"] == run["triggering_actor"]["login"] == "4ndrs",
            "Expected a successful owner Rust CI run for the checked commit")
    version = version_at(sha)
    require(tag == f"v{version}", "Tag does not match Cargo version")
    prefix = f"PureViewer-{version}"
    sums = manifest(assets, prefix)
    require((assets / "SHA256SUMS").read_text() == sums, "Invalid release checksums")
    require(len(list(assets.iterdir())) == 6, "Unexpected release files")
    notes = release_notes(sha, version, repo)
    existing = output("gh", "api", f"{api}/releases", "--paginate", "--jq", ".[].tag_name")
    require(tag not in existing.splitlines(), "Release already exists")
    commit = json.loads(output("gh", "api", f"{api}/commits/refs/tags/{tag}"))
    require(commit["sha"] == sha, "Tag no longer points at the checked commit")
    subprocess.run(["gh", "release", "create", tag, "--repo", repo, "--verify-tag",
                    "--notes-file", "-", "--title", f"PureViewer {version}",
                    *sorted(assets.iterdir())], input=notes, text=True, check=True)


if __name__ == "__main__":
    if sys.argv[1] == "prepare":
        prepare(Path(sys.argv[2]))
    elif sys.argv[1] == "publish":
        publish(Path(sys.argv[2]))
    else:
        raise SystemExit("Unknown action")
