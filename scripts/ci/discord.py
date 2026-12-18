#!/usr/bin/env python3
"""Posts a new release to a channel of the Discord server.

Usage:
  discord.py post --kind {ios,desktop} --tag vX.Y.Z --notes-file FILE --link URL
  discord.py post --kind {daily-ios,daily-android,daily-desktop} --commit SHA --notes-file FILE --link URL

`post` reads the URL of the webhook of the channel from DISCORD_WEBHOOK. For
`desktop` and `daily-desktop`, the link is the page of the GitHub Release.
For `ios` and `daily-ios`, it is the public link of the external TestFlight
group. For `daily-android`, it is the link of the APK in the pre-release
`dailies`.
"""

import argparse
import json
import os
import re
import sys
import urllib.error
import urllib.request

# The limit of the description of an embed.
DESCRIPTION_LIMIT = 4096
COLOR = 0x3A8A8F
TITLES = {
    "ios": "Vale {version} for iPad and iPhone",
    "desktop": "Vale {version} for macOS, Windows, and Linux",
    "daily-ios": "Daily build of Vale for iPad and iPhone, commit {version}",
    "daily-android": "Daily build of Vale for Android, commit {version}",
    "daily-desktop": "Daily build of Vale for macOS, Windows, and Linux, commit {version}",
}
WARNING = (
    "A daily build has the newest changes, and it can be unstable. "
    "A change can break a feature or a project file. Keep a copy of your projects."
)
# The files of a GitHub Release, as `release-files.sh` names them.
DESKTOP_FILES = (("macOS", "Vale-macos.dmg"), ("Windows", "Vale-windows.exe"), ("Linux", "Vale-linux.tar.gz"))


def message(kind, version, notes, link):
    """Makes the body of the webhook request. For a daily build, `version` is the commit."""
    notes = re.sub(r" \(#\d+\)$", "", notes.strip(), flags=re.M)
    if kind.startswith("daily-"):
        notes = f"{WARNING}\n\n{notes}".strip()
    if kind.endswith("ios"):
        links = f"Install it with TestFlight: {link}"
    elif kind.endswith("android"):
        links = f"[Android (Vale-android.apk)]({link})"
    else:
        download = link.replace("/releases/tag/", "/releases/download/")
        links = "\n".join(f"[{name}]({download}/{file})" for name, file in DESKTOP_FILES)
    room = DESCRIPTION_LIMIT - len(links) - 2
    if len(notes) > room:
        notes = notes[: room - 2].rsplit("\n", 1)[0] + "\n…"
    embed = {
        "title": TITLES[kind].format(version=version),
        "url": link,
        "description": f"{notes}\n\n{links}",
        "color": COLOR,
    }
    return {"username": "Vale", "embeds": [embed], "allowed_mentions": {"parse": []}}


def post(args):
    url = os.environ.get("DISCORD_WEBHOOK", "")
    if not url:
        sys.exit("DISCORD_WEBHOOK is not set.")
    if args.kind.startswith("daily-"):
        if not re.match(r"^[0-9a-f]{7,40}$", args.commit or ""):
            sys.exit("A daily build needs --commit.")
        version = args.commit[:7]
    else:
        found = re.match(r"^v(\d+\.\d+\.\d+)$", args.tag or "")
        if not found:
            sys.exit(f"The tag {args.tag} is not vX.Y.Z.")
        version = found.group(1)
    with open(args.notes_file) as file:
        body = message(args.kind, version, file.read(), args.link)
    request = urllib.request.Request(
        url,
        data=json.dumps(body).encode(),
        method="POST",
        headers={"Content-Type": "application/json", "User-Agent": "vale-ci (release post, 1.0)"},
    )
    try:
        with urllib.request.urlopen(request, timeout=30):
            pass
    except urllib.error.HTTPError as error:
        sys.exit(f"Discord refused the post with status {error.code}:\n{error.read().decode(errors='replace')}")
    print(f"Posted {version} to the {args.kind} channel.")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    p = commands.add_parser("post")
    p.add_argument("--kind", required=True, choices=sorted(TITLES))
    p.add_argument("--tag", default="")
    p.add_argument("--commit", default="")
    p.add_argument("--notes-file", required=True)
    p.add_argument("--link", required=True)
    p.set_defaults(run=post)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
