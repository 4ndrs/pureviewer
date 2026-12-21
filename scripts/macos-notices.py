"""Collect notices from the locked Cargo graph for the requested macOS target."""

import json
from pathlib import Path
import subprocess
import sys

target, output = sys.argv[1:]
metadata = json.loads(subprocess.check_output([
    "cargo", "metadata", "--locked", "--format-version", "1",
    "--filter-platform", target,
]))
sections = [
    "PureViewer | GPL-3.0-or-later | https://github.com/4ndrs/pureviewer\n"
    "See LICENSE. The following inventory includes build tools and optional components.",
    "MozJPEG (vendored by mozjpeg-sys)\n"
    "This software is based in part on the work of the Independent JPEG Group.",
]

# Keep attributions when several crates ship identical license texts.
texts = {}
for package in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
    if package["id"] == metadata["resolve"]["root"]:
        continue
    label = f'{package["name"]} {package["version"]}'
    root = Path(package["manifest_path"]).parent
    files = {path for path in root.iterdir() if path.is_file() and
             path.name.lower().startswith(("license", "licence", "notice", "copying", "copyright"))}
    if package["license_file"]:
        files.add(root / package["license_file"])
    if package["name"] == "epaint_default_fonts":
        files.update((root / "fonts").glob("*.txt"))
    if not package["license"] and not files:
        raise SystemExit(f"Review missing license for {label}")
    info = [label, package["license"], ", ".join(package["authors"]), package["repository"]]
    sections.append(" | ".join(item for item in info if item))
    for path in sorted(files):
        text = path.read_text(encoding="utf-8").strip()
        texts.setdefault(text, []).append(f"{label} / {path.name}")

for text, sources in texts.items():
    sections.append("\n".join(sources) + "\n\n" + text)
Path(output).write_text("\n\n".join(sections) + "\n", encoding="utf-8")
