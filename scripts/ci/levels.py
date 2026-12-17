#!/usr/bin/env python3
"""Gives the CI level of Vale for a change, from the changed files.

Usage:
  levels.py BASE HEAD

The level is one of these:
  full   The app changed. CI runs all the jobs of the app.
  smoke  Only a file of the workspace changed. CI builds the app and builds
         it for the iPad simulator.
  none   The change does not touch the app.

The script prints a line for GITHUB_OUTPUT.
"""

import fnmatch
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LEVELS = ("none", "smoke", "full")

# The rules for the changed files, in order. The first rule that matches a
# file gives its level.
RULES = (
    # A test of `vale-style` reads this document.
    ("docs/EXPRESSIONS.md", "full"),
    # A change to CI runs all of CI.
    (".github/**", "full"),
    ("scripts/ci/**", "full"),
    ("scripts/testflight/**", "full"),
    ("*.md", "none"),
    ("docs/**", "none"),
    # The docs site has its own workflow.
    ("site/**", "none"),
    ("LICENSE-*", "none"),
    (".gitignore", "none"),
    # CI does not run the other scripts.
    ("scripts/**", "none"),
    ("Cargo.lock", "smoke"),
    ("Cargo.toml", "smoke"),
    ("vendor/**", "smoke"),
    ("assets/**", "smoke"),
    # Any other file is part of the app.
    ("*", "full"),
)


def matches(path, pattern):
    # `fnmatch` lets `*` match `/`, so "*.md" matches each Markdown file.
    if pattern.endswith("/**"):
        return path.startswith(pattern[:-2])
    return fnmatch.fnmatch(path, pattern)


def level(files):
    """Returns the highest level of the changed files."""
    out = "none"
    for path in files:
        for pattern, new in RULES:
            if matches(path, pattern):
                if LEVELS.index(new) > LEVELS.index(out):
                    out = new
                break
    return out


def changed_files(base, head):
    out = subprocess.run(
        ["git", "diff", "--name-only", f"{base}...{head}"],
        cwd=ROOT, check=True, capture_output=True, text=True,
    ).stdout
    return [line for line in out.splitlines() if line]


def main(argv):
    if len(argv) != 3:
        sys.exit(__doc__)
    files = changed_files(argv[1], argv[2])
    print("\n".join(files), file=sys.stderr)
    print(f"vale={level(files)}")


if __name__ == "__main__":
    main(sys.argv)
