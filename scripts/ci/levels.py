#!/usr/bin/env python3
"""Gives the CI level of each app for a change, from the changed files.

Usage:
  levels.py BASE HEAD

The level of an app is one of these:
  full   The app changed. CI runs all the jobs of the app.
  smoke  Only a shared crate or a file of the workspace changed. CI builds the
         app, runs the unit tests of the crates that use a changed crate
         directly, and builds the app for the iPad simulator.
  none   The change does not touch the app.

The script prints lines for GITHUB_OUTPUT: the level of each app, and the
`-p` flags of the crates that the smoke job of each app tests.
"""

import fnmatch
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
APPS = ("vale", "isotherm")
LEVELS = ("none", "smoke", "full")
SECTIONS = ("dependencies", "dev-dependencies", "build-dependencies")

# The rules for the files outside the crates, in order. The first rule that
# matches a file gives its level for each app.
RULES = (
    # A test of `vale-style` reads this document.
    ("docs/EXPRESSIONS.md", {"vale": "full"}),
    # A change to CI runs all of CI.
    (".github/**", {"vale": "full", "isotherm": "full"}),
    ("scripts/ci/**", {"vale": "full", "isotherm": "full"}),
    ("scripts/testflight/**", {"vale": "full", "isotherm": "full"}),
    ("*.md", {}),
    ("docs/**", {}),
    ("LICENSE-*", {}),
    (".gitignore", {}),
    # CI does not run the other scripts.
    ("scripts/**", {}),
    ("Cargo.lock", {"vale": "smoke", "isotherm": "smoke"}),
    ("Cargo.toml", {"vale": "smoke", "isotherm": "smoke"}),
    ("vendor/**", {"vale": "smoke", "isotherm": "smoke"}),
    ("assets/**", {"vale": "smoke", "isotherm": "smoke"}),
    # Any other file is part of Vale.
    ("*", {"vale": "full"}),
)


def dependencies(manifest):
    """Returns the names of all the dependencies of a crate, for each target."""
    names = set()
    for table in [manifest] + list(manifest.get("target", {}).values()):
        for section in SECTIONS:
            names.update(table.get(section, {}))
    return names


def crates(root=ROOT):
    """Returns the dependencies of each crate of the workspace, by the name of its folder."""
    out = {}
    for path in sorted((root / "crates").glob("*/Cargo.toml")):
        with open(path, "rb") as file:
            out[path.parent.name] = dependencies(tomllib.load(file))
    return out


def app_of(name):
    return "isotherm" if name.startswith("isotherm-") else "vale"


def users(graph, changed):
    """Returns the crates that use a crate of `changed`, directly or through other crates."""
    found = set()
    todo = list(changed)
    while todo:
        name = todo.pop()
        for user, deps in graph.items():
            if name in deps and user not in found:
                found.add(user)
                todo.append(user)
    return found


def matches(path, pattern):
    # `fnmatch` lets `*` match `/`, so "*.md" matches each Markdown file.
    if pattern.endswith("/**"):
        return path.startswith(pattern[:-2])
    return fnmatch.fnmatch(path, pattern)


def levels(files, graph):
    """Returns the level of each app and the crates of each smoke job."""
    level = dict.fromkeys(APPS, "none")
    changed = set()

    def raise_to(app, new):
        if LEVELS.index(new) > LEVELS.index(level[app]):
            level[app] = new

    for path in files:
        parts = path.split("/")
        if parts[0] == "crates" and len(parts) > 2 and parts[1] in graph and not path.endswith(".md"):
            raise_to(app_of(parts[1]), "full")
            changed.add(parts[1])
            continue
        for pattern, apps in RULES:
            if matches(path, pattern):
                for app, new in apps.items():
                    raise_to(app, new)
                break

    # A change to a crate is a smoke test for each other app that uses it.
    used = users(graph, changed)
    for name in used:
        raise_to(app_of(name), "smoke")
    direct = {name for name, deps in graph.items() if deps & changed}
    tests = {app: sorted(n for n in direct if app_of(n) == app) for app in APPS}
    return level, tests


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
    level, tests = levels(files, crates())
    for app in APPS:
        print(f"{app}={level[app]}")
        print(f"{app}_tests={' '.join(f'-p {name}' for name in tests[app])}")


if __name__ == "__main__":
    main(sys.argv)
