#!/usr/bin/env python3
"""Reads or increments the workspace version in Cargo.toml.

Usage:
  version.py show [--manifest Cargo.toml]
  version.py bump {major,minor,patch} [--manifest Cargo.toml]

`bump` writes the new version to the manifest and prints it. The caller
then runs `cargo update --workspace` to write it to Cargo.lock.
"""

import argparse
import re
import sys
from pathlib import Path

PARTS = ("major", "minor", "patch")
# The version line of the section [workspace.package].
LINE = re.compile(r'(^\[workspace\.package\][^\[]*?^version\s*=\s*")(\d+)\.(\d+)\.(\d+)(")', re.M | re.S)


def read(text):
    """Returns the workspace version of a manifest as a tuple of three integers."""
    found = LINE.search(text)
    if not found:
        sys.exit("Cargo.toml has no version X.Y.Z in [workspace.package].")
    return tuple(int(found.group(i)) for i in (2, 3, 4))


def bumped(version, part):
    major, minor, patch = version
    if part == "major":
        return (major + 1, 0, 0)
    if part == "minor":
        return (major, minor + 1, 0)
    return (major, minor, patch + 1)


def text_of(version):
    return ".".join(str(n) for n in version)


def bump(text, part):
    """Returns the manifest with the incremented version, and the new version."""
    new = text_of(bumped(read(text), part))
    return LINE.sub(lambda m: m.group(1) + new + m.group(5), text, count=1), new


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("command", choices=("show", "bump"))
    parser.add_argument("part", nargs="?", choices=PARTS)
    parser.add_argument("--manifest", default=str(Path(__file__).resolve().parents[2] / "Cargo.toml"))
    args = parser.parse_args()
    path = Path(args.manifest)
    text = path.read_text()
    if args.command == "show":
        print(text_of(read(text)))
        return
    if not args.part:
        parser.error("bump needs major, minor, or patch")
    text, new = bump(text, args.part)
    path.write_text(text)
    print(new)


if __name__ == "__main__":
    main()
