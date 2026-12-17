#!/usr/bin/env python3
"""Posts a new release to a channel of the Discord server.

Usage:
  discord.py post --kind {ios,desktop} --tag vX.Y.Z --notes-file FILE --link URL

`post` reads the URL of the webhook of the channel from DISCORD_WEBHOOK. For
`desktop`, the link is the page of the GitHub Release. For `ios`, it is the
public link of the external TestFlight group.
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
}
# The files of a GitHub Release, as `release-files.sh` names them.
DESKTOP_FILES = (("macOS", "Vale-macos.dmg"), ("Windows", "Vale-windows.exe"), ("Linux", "Vale-linux.tar.gz"))


def message(kind, version, notes, link):
    """Makes the body of the webhook request."""
    notes = re.sub(r" \(#\d+\)$", "", notes.strip(), flags=re.M)
    if kind == "ios":
        links = f"Install it with TestFlight: {link}"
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
    found = re.match(r"^v(\d+\.\d+\.\d+)$", args.tag)
    if not found:
        sys.exit(f"The tag {args.tag} is not vX.Y.Z.")
    with open(args.notes_file) as file:
        body = message(args.kind, found.group(1), file.read(), args.link)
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
    print(f"Posted {args.tag} to the {args.kind} channel.")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    p = commands.add_parser("post")
    p.add_argument("--kind", required=True, choices=sorted(TITLES))
    p.add_argument("--tag", required=True)
    p.add_argument("--notes-file", required=True)
    p.add_argument("--link", required=True)
    p.set_defaults(run=post)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
