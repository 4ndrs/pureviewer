"""Report whether the PR merge tree changes macOS packaging or build inputs."""
import subprocess
import sys

INPUTS = (
    "packaging/", "scripts/", ".github/workflows/", ".github/actions/",
    "Cargo.toml", "Cargo.lock", "build.rs", ".cargo/", "rust-toolchain*",
    "LICENSE", "pureviewer.png", "src/*.m", "src/*.c", "src/*.h",
)

base, merged = sys.argv[1:]
# Check both names of a rename. A comparison error must fail the check.
changed = subprocess.check_output(
    ["git", "diff", "--no-renames", "--name-only", "-z", base, merged, "--", *INPUTS]
)
print("true" if changed else "false")
