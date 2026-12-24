#!/usr/bin/env python3
"""Gives the daily builds of `main` to the testers, and posts them to Discord.

Usage:
  daily.py changed --sha SHA
  daily.py desktop --sha SHA --dir DIR
  daily.py ios-record --bundle-id ID --sha SHA --version V --build B
  daily.py ios-notes --sha SHA
  daily.py ios-announce --bundle-id ID
  daily.py android --sha SHA --dir DIR

`changed` writes `desktop=true` to GITHUB_OUTPUT if the desktop dailies are
not from commit SHA, `ios=true` if the iOS daily is not from it, and
`android=true` if the Android daily is not from it.
`desktop` puts the files in DIR, the desktop builds of commit SHA, in the
pre-release `dailies`, and moves its tag to the commit. `ios-record` records
the TestFlight build of commit SHA that `ios-app.yml` gave to the daily
TestFlight group. `ios-notes` prints the changes from the last daily build
that the testers have to commit SHA, for the "What to Test" text. `ios-announce` asks App Store Connect for the builds of the
daily group, and it posts each build that Apple approved and that is not posted.
`android` puts the file in DIR, the APK of commit SHA, in the pre-release
`dailies`.

`desktop` and `android` also put their files in a dated pre-release of the
commit, for example `daily-2026-12-23-ff111cc`. Its notes list the changes since
the dated pre-release before it. The posts link to it, so the links in an old
post still give the build of that post.

The notes of the pre-release `dailies` hold the state of the daily builds in a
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
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "testflight"))
import testflight  # noqa: E402

TAG = "dailies"
FILES = ("Vale-macos.dmg", "Vale-windows.exe", "Vale-linux.tar.gz")
ANDROID_FILE = "Vale-android.apk"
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
    """Makes the notes of the pre-release `dailies` from its state."""
    lines = [WARNING, ""]
    if state.get("desktop"):
        lines.append(f"Desktop: commit {state['desktop'][:7]}.")
    if state.get("ios_posted"):
        line = f"iPad and iPhone: TestFlight build {state['ios_posted_build']} of commit {state['ios_posted'][:7]}"
        lines.append(line + (f", at {link}." if link else "."))
    if state.get("android"):
        lines.append(f"Android: commit {state['android'][:7]}, in {ANDROID_FILE}.")
    lines += ["", f"<!-- daily-state {json.dumps(state, sort_keys=True)} -->"]
    return "\n".join(lines) + "\n"


def outdated(state, sha):
    """Returns the parts of the dailies that are not from the commit."""
    return {
        "desktop": state.get("desktop") != sha,
        "ios": sha not in (state.get("ios_commit"), state.get("ios_posted")),
        "android": state.get("android") != sha,
    }


def changed(args):
    parts = outdated(read_state(release_body()), args.sha)
    output = os.environ.get("GITHUB_OUTPUT")
    for part, value in parts.items():
        print(f"{part}: {'build' if value else f'is at commit {args.sha[:7]} already'}")
        if output:
            with open(output, "a") as file:
                file.write(f"{part}={'true' if value else 'false'}\n")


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
    """Returns the notes of the pre-release `dailies`, or None if it does not exist."""
    result = run("gh", "release", "view", TAG, "--json", "body", "--jq", ".body", check=False)
    return result.stdout if result.returncode == 0 else None


def ensure_release(sha):
    """Makes the pre-release `dailies` at the commit if it does not exist, and returns its notes."""
    body = release_body()
    if body is None:
        run("gh", "release", "create", TAG, "--prerelease", "--target", sha, "--title", "Dailies", "--notes", WARNING)
        body = WARNING
    return body


def dated_tag(sha):
    """Returns the tag of the dated pre-release of the commit.

    The date is the UTC date of the commit, so each job gets the same tag.
    """
    time = int(run("git", "show", "-s", "--format=%ct", sha).stdout)
    return f"daily-{datetime.fromtimestamp(time, timezone.utc):%Y-%m-%d}-{sha[:7]}"


def archive(state, sha, files):
    """Puts the files in the dated pre-release of the commit, and returns its tag."""
    tag = dated_tag(sha)
    if run("gh", "release", "view", tag, check=False).returncode == 0:
        run("gh", "release", "upload", tag, *files, "--clobber")
    else:
        old = state.get("archived") or state.get("desktop") or state.get("android")
        notes = f"{WARNING}\n\n{changes(subjects(old, sha))}".strip()
        title = f"Daily {tag[len('daily-'):-len(sha[:7]) - 1]} ({sha[:7]})"
        # GitHub refuses a release with a target commit whose workflow files differ
        # from `main`. A release of an existing tag needs no target.
        if run("gh", "api", f"repos/{{owner}}/{{repo}}/git/ref/tags/{tag}", check=False).returncode != 0:
            run("gh", "api", "repos/{owner}/{repo}/git/refs", "-f", f"ref=refs/tags/{tag}", "-f", f"sha={sha}")
        run("gh", "release", "create", tag, *files, "--verify-tag", "--prerelease", "--title", title, "--notes", notes)
    state["archived"] = sha
    return tag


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


def desktop(args):
    repo = os.environ["GH_REPO"]
    sha = args.sha
    missing = [f for f in FILES if not (Path(args.dir) / f).is_file()]
    if missing:
        sys.exit(f"The folder {args.dir} has no {', '.join(missing)}.")
    state = read_state(ensure_release(sha))
    files = [str(Path(args.dir) / f) for f in FILES]
    tag = archive(state, sha, files)
    # The tag moves after the upload, so it names the commit of a complete set of files.
    run("gh", "release", "upload", TAG, *files, "--clobber")
    run("gh", "api", "--method", "PATCH", f"repos/{repo}/git/refs/tags/{TAG}", "-f", f"sha={sha}", "-F", "force=true")
    notes = changes(subjects(state.get("desktop"), sha))
    state["desktop"] = sha
    save(state, os.environ.get("DAILY_LINK", ""))
    post("daily-desktop", sha, notes, f"{os.environ.get('GITHUB_SERVER_URL', 'https://github.com')}/{repo}/releases/tag/{tag}")


def ios_record(args):
    state = read_state(ensure_release(args.sha))
    if args.build in (state.get("ios_build"), state.get("ios_posted_build")):
        print(f"Build {args.build} is the daily build already.")
        return
    connect = testflight.Connect()
    build = testflight.find_build(connect, testflight.app_id(connect, args.bundle_id), args.version, args.build)
    if not build:
        sys.exit(f"App Store Connect has no build {args.build} of version {args.version}.")
    state.update({"ios_build": args.build, "ios_build_id": build["id"], "ios_commit": args.sha})
    save(state, os.environ.get("DAILY_LINK", ""))
    print(f"Build {args.build} of commit {args.sha[:7]} waits for Beta App Review.")


def ios_notes(args):
    sys.stdout.write(changes(subjects(read_state(release_body()).get("ios_posted"), args.sha)))


# The external build states of a build that the testers can install.
APPROVED = {"BETA_APPROVED", "IN_BETA_TESTING"}
# The commit in the "What to Test" text of a daily build.
COMMIT = re.compile(r"\bcommit ([0-9a-f]{7,40})\b")
# The number of posted builds that the state keeps.
ANNOUNCED_LIMIT = 50


def approved(page, announced):
    """Returns the approved builds of the page that are not in `announced`, oldest first.

    Each item is a pair of the build number and the commit of the build, or an
    empty commit if the "What to Test" text names no commit.
    """
    included = {(i["type"], i["id"]): i["attributes"] for i in page.get("included", [])}
    found = []
    for build in page["data"]:
        attributes = build["attributes"]
        relations = build.get("relationships") or {}
        detail = ((relations.get("buildBetaDetail") or {}).get("data")) or {}
        state = included.get(("buildBetaDetails", detail.get("id")), {}).get("externalBuildState")
        if attributes.get("expired") or state not in APPROVED or attributes["version"] in announced:
            continue
        commit = ""
        for item in (relations.get("betaBuildLocalizations") or {}).get("data") or []:
            text = included.get(("betaBuildLocalizations", item["id"]), {}).get("whatsNew") or ""
            match = COMMIT.search(text)
            if match:
                commit = match.group(1)
                break
        found.append((attributes.get("uploadedDate") or "", attributes["version"], commit))
    return [(number, commit) for _, number, commit in sorted(found)]


def full_commit(commit):
    """Returns the full hash of a short commit hash, or the short hash if git does not know it."""
    result = run("git", "rev-parse", "--verify", "--quiet", f"{commit}^{{commit}}", check=False)
    return result.stdout.strip() or commit


def update(changes, link=""):
    """Reads the state again, changes it, and saves it, so a change of another workflow stays."""
    state = read_state(release_body())
    state.update(changes)
    save(state, link)
    return state


def ios_announce(args):
    """Posts each approved build of the daily group that is not on Discord, oldest first."""
    if release_body() is None:
        print("The pre-release dailies does not exist yet.")
        return
    connect = testflight.Connect()
    app = testflight.app_id(connect, args.bundle_id)
    group = testflight.find_external_group(connect, app, os.environ["DAILY_GROUP"])
    query = {
        "filter[app]": app,
        "filter[betaGroups]": group["id"],
        "filter[expired]": "false",
        "sort": "-uploadedDate",
        "include": "buildBetaDetail,betaBuildLocalizations",
        "fields[builds]": "version,uploadedDate,expired,buildBetaDetail,betaBuildLocalizations",
        "fields[buildBetaDetails]": "externalBuildState",
        "fields[betaBuildLocalizations]": "locale,whatsNew",
        "limit": 50,
    }
    page = connect.request("GET", "/v1/builds", query)
    state = read_state(release_body())
    builds = approved(page, set(state.get("ios_announced", [])) | {state.get("ios_posted_build")})
    if not builds:
        print("No approved daily build waits for a post.")
        return
    link = os.environ["DAILY_LINK"]
    for number, commit in builds:
        announced = (state.get("ios_announced", []) + [number])[-ANNOUNCED_LIMIT:]
        if not commit:
            print(f"::warning::The \"What to Test\" text of the daily build {number} names no commit, so it is not on Discord.")
            state = update({"ios_announced": announced}, link)
            continue
        commit = full_commit(commit)
        notes = changes(subjects(state.get("ios_posted"), commit))
        post("daily-ios", commit, notes, link)
        state = update({"ios_announced": announced, "ios_posted": commit, "ios_posted_build": number}, link)
        print(f"Build {number} of commit {commit} is on Discord.")


def android(args):
    apk = Path(args.dir) / ANDROID_FILE
    if not apk.is_file():
        sys.exit(f"The folder {args.dir} has no {ANDROID_FILE}.")
    repo = os.environ["GH_REPO"]
    state = read_state(ensure_release(args.sha))
    tag = archive(state, args.sha, [str(apk)])
    run("gh", "release", "upload", TAG, str(apk), "--clobber")
    notes = changes(subjects(state.get("android"), args.sha))
    update({"android": args.sha, "archived": args.sha}, os.environ.get("DAILY_LINK", ""))
    server = os.environ.get("GITHUB_SERVER_URL", "https://github.com")
    post("daily-android", args.sha, notes, f"{server}/{repo}/releases/download/{tag}/{ANDROID_FILE}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    c = commands.add_parser("changed")
    c.add_argument("--sha", required=True)
    c.set_defaults(run=changed)
    d = commands.add_parser("desktop")
    d.add_argument("--sha", required=True)
    d.add_argument("--dir", required=True)
    d.set_defaults(run=desktop)
    r = commands.add_parser("ios-record")
    r.add_argument("--bundle-id", required=True)
    r.add_argument("--sha", required=True)
    r.add_argument("--version", required=True)
    r.add_argument("--build", required=True)
    r.set_defaults(run=ios_record)
    i = commands.add_parser("ios-notes")
    i.add_argument("--sha", required=True)
    i.set_defaults(run=ios_notes)
    a = commands.add_parser("ios-announce")
    a.add_argument("--bundle-id", required=True)
    a.set_defaults(run=ios_announce)
    n = commands.add_parser("android")
    n.add_argument("--sha", required=True)
    n.add_argument("--dir", required=True)
    n.set_defaults(run=android)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
