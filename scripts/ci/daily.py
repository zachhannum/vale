#!/usr/bin/env python3
"""Gives the daily builds of `main` to the testers, and posts them to Discord.

Usage:
  daily.py desktop
  daily.py ios-submit --bundle-id ID
  daily.py ios-announce --bundle-id ID

`desktop` copies the files of the pre-release `latest-main` to the
pre-release `daily`, if `main` changed. `ios-submit` adds the newest TestFlight
build of `main` to the daily TestFlight group, and submits it to Beta App
Review. `ios-announce` posts that build after Apple approves it.

The notes of the pre-release `daily` hold the state of the daily builds in a
hidden marker, so each command does its work one time for each build.

The commands read GH_REPO and GH_TOKEN for `gh`, and DISCORD_WEBHOOK for the
posts. The iOS commands read DAILY_GROUP and DAILY_LINK, the name and the
public link of the daily group, and the variables of an App Store Connect
API key that `testflight.py` describes. The posts list the commits, so the
commands run in a clone with the full history.
"""

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "testflight"))
import testflight  # noqa: E402

TAG = "daily"
SOURCE = "latest-main"
FILES = ("Vale-macos.dmg", "Vale-windows.exe", "Vale-linux.tar.gz")
MARKER = re.compile(r"<!-- daily-state (\{.*?\}) -->")
WARNING = (
    "The daily builds of `main`. They have the newest changes, and they can be unstable. "
    "A change can break a feature or a project file. Keep a copy of your projects. "
    "For a tested build, use the latest release."
)
DISCORD = Path(__file__).resolve().parent / "discord.py"


def read_state(body):
    found = MARKER.search(body or "")
    return json.loads(found.group(1)) if found else {}


def render(state, link=""):
    """Makes the notes of the pre-release `daily` from its state."""
    lines = [WARNING, ""]
    if state.get("desktop"):
        lines.append(f"Desktop: commit {state['desktop'][:7]}.")
    if state.get("ios_posted"):
        line = f"iPad and iPhone: TestFlight build {state['ios_posted_build']} of commit {state['ios_posted'][:7]}"
        lines.append(line + (f", at {link}." if link else "."))
    lines += ["", f"<!-- daily-state {json.dumps(state, sort_keys=True)} -->"]
    return "\n".join(lines) + "\n"


def changes(subjects):
    """Makes the list of the changes since the last daily build."""
    items = [f"- {s.strip()}" for s in subjects if s.strip()]
    return "Changes since the last daily build:\n\n" + "\n".join(items) if items else ""


def run(*args, check=True):
    result = subprocess.run(args, text=True, capture_output=True)
    if check and result.returncode != 0:
        sys.exit(f"{' '.join(args)} failed:\n{result.stderr}")
    return result


def subjects(old, new):
    if not old:
        return []
    result = run("git", "log", "--format=%s", f"{old}..{new}", check=False)
    return result.stdout.splitlines() if result.returncode == 0 else []


def release_body():
    """Returns the notes of the pre-release `daily`, or None if it does not exist."""
    result = run("gh", "release", "view", TAG, "--json", "body", "--jq", ".body", check=False)
    return result.stdout if result.returncode == 0 else None


def save(state, link=""):
    with tempfile.NamedTemporaryFile("w", suffix=".md", delete=False) as file:
        file.write(render(state, link))
    run("gh", "release", "edit", TAG, "--notes-file", file.name)


def post(kind, commit, notes, link):
    if not os.environ.get("DISCORD_WEBHOOK"):
        print(f"::notice::DISCORD_WEBHOOK is not set, so the {kind} build is not on Discord.")
        return
    with tempfile.NamedTemporaryFile("w", suffix=".md", delete=False) as file:
        file.write(notes)
    result = run(str(DISCORD), "post", "--kind", kind, "--commit", commit, "--notes-file", file.name, "--link", link)
    print(result.stdout, end="")


def desktop(_args):
    repo = os.environ["GH_REPO"]
    sha = run("gh", "api", f"repos/{repo}/git/ref/tags/{SOURCE}", "--jq", ".object.sha").stdout.strip()
    body = release_body()
    state = read_state(body)
    if state.get("desktop") == sha:
        print(f"The daily desktop builds are at commit {sha[:7]} already.")
        return
    with tempfile.TemporaryDirectory() as tmp:
        run("gh", "release", "download", SOURCE, "--dir", tmp, *sum((["--pattern", f] for f in FILES), []))
        missing = [f for f in FILES if not (Path(tmp) / f).is_file()]
        if missing:
            sys.exit(f"The pre-release {SOURCE} has no {', '.join(missing)}.")
        if body is None:
            run("gh", "release", "create", TAG, "--prerelease", "--target", sha, "--title", "Daily", "--notes", WARNING)
        run("gh", "release", "upload", TAG, *(str(Path(tmp) / f) for f in FILES), "--clobber")
    run("gh", "api", "--method", "PATCH", f"repos/{repo}/git/refs/tags/{TAG}", "-f", f"sha={sha}", "-F", "force=true")
    notes = changes(subjects(state.get("desktop"), sha))
    state["desktop"] = sha
    save(state, os.environ.get("DAILY_LINK", ""))
    post("daily-desktop", sha, notes, f"{os.environ.get('GITHUB_SERVER_URL', 'https://github.com')}/{repo}/releases/tag/{TAG}")


def ios_submit(args):
    body = release_body()
    if body is None:
        sys.exit(f"The pre-release {TAG} does not exist. The command `desktop` makes it.")
    state = read_state(body)
    connect = testflight.Connect()
    app = testflight.app_id(connect, args.bundle_id)
    query = {
        "filter[app]": app,
        "filter[processingState]": "VALID",
        "filter[expired]": "false",
        "sort": "-uploadedDate",
        "include": "preReleaseVersion",
        "fields[builds]": "version,preReleaseVersion",
        "fields[preReleaseVersions]": "version",
        "limit": 30,
    }
    for build_id, number, version in testflight.newest_main_builds(connect.request("GET", "/v1/builds", query)):
        notes = connect.request("GET", f"/v1/builds/{build_id}/betaBuildLocalizations")["data"]
        texts = [n["attributes"].get("whatsNew") for n in notes if n["attributes"]["locale"] == testflight.LOCALE]
        commit = testflight.main_commit(texts[0] if texts else "")
        if commit:
            break
    else:
        print("App Store Connect has no processed build of main.")
        return
    if number in (state.get("ios_build"), state.get("ios_posted_build")):
        print(f"Build {number} of commit {commit} is the daily build already.")
        return
    testflight.set_notes(connect, build_id, testflight.daily_text(commit))
    testflight.add_to_group(connect, app, build_id, os.environ["DAILY_GROUP"])
    state.update({"ios_build": number, "ios_build_id": build_id, "ios_commit": commit, "ios_version": version})
    save(state, os.environ.get("DAILY_LINK", ""))


def ios_announce(_args):
    state = read_state(release_body())
    if not state.get("ios_build") or state.get("ios_build") == state.get("ios_posted_build"):
        print("No daily build waits for Apple.")
        return
    connect = testflight.Connect()
    current = testflight.external_state(connect, state["ios_build_id"])
    result = testflight.beta_state([current] if current else [])
    print(f"Build {state['ios_build']}: {current or 'no state'}")
    if result == "rejected":
        print(f"::warning::Apple rejected the daily build {state['ios_build']} in Beta App Review.")
    if result != "available":
        return
    link = os.environ["DAILY_LINK"]
    full = run("git", "rev-parse", "--verify", "--quiet", f"{state['ios_commit']}^{{commit}}", check=False).stdout.strip()
    notes = changes(subjects(state.get("ios_posted"), full or state["ios_commit"]))
    post("daily-ios", full or state["ios_commit"], notes, link)
    state.update({"ios_posted": full or state["ios_commit"], "ios_posted_build": state["ios_build"]})
    save(state, link)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("desktop").set_defaults(run=desktop)
    for name, function in (("ios-submit", ios_submit), ("ios-announce", ios_announce)):
        p = commands.add_parser(name)
        p.add_argument("--bundle-id", required=True)
        p.set_defaults(run=function)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
