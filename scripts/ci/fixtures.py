#!/usr/bin/env python3
"""Fails if a change edits or removes a fixture project of the store.

Usage:
  fixtures.py BASE HEAD

A fixture of a format version is fixed after the format is on `main`. A
change can add the fixture of a new format version.
"""

import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = "crates/vale-store/tests/fixtures/"


def changed_fixtures(lines):
    """Returns the fixtures that the change edits or removes, from the lines
    of `git diff --name-status --no-renames`."""
    out = []
    for line in lines:
        status, _, path = line.partition("\t")
        if path.startswith(FIXTURES) and status != "A":
            out.append(path)
    return out


def diff(base, head):
    out = subprocess.run(
        ["git", "diff", "--name-status", "--no-renames", f"{base}...{head}", "--", FIXTURES],
        cwd=ROOT, check=True, capture_output=True, text=True,
    ).stdout
    return [line for line in out.splitlines() if line]


def main(argv):
    if len(argv) != 3:
        sys.exit(__doc__)
    changed = changed_fixtures(diff(argv[1], argv[2]))
    for path in changed:
        print(f"A fixture of a format on main changed: {path}", file=sys.stderr)
    if changed:
        sys.exit("Add a fixture for a new format version, and keep the old fixtures.")


if __name__ == "__main__":
    main(sys.argv)
