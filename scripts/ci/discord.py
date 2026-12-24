#!/usr/bin/env python3
"""Posts a new release to a channel of the Discord server.

Usage:
  discord.py post --kind {ios,desktop} --tag vX.Y.Z --notes-file FILE --link URL
  discord.py post --kind {daily-ios,daily-android,daily-desktop} --commit SHA --notes-file FILE --link URL
  discord.py make-pins

`post` reads the URL of the webhook of the channel from DISCORD_WEBHOOK. For
`desktop` and `daily-desktop`, the link is the page of the GitHub Release.
For `ios` and `daily-ios`, it is the public link of the external TestFlight
group. For `daily-android`, it is the link of the APK in the dated
pre-release of the commit.

After the post of a daily build, `post` changes the pinned message of the
platform to show the same build. DISCORD_PINS holds the IDs of the pinned
messages, as a JSON object from the kind to the message ID. The webhook that
posted a message is the only one that can change it. `make-pins` posts one
message for each daily kind with DISCORD_WEBHOOK, and prints the JSON object.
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


PIN_PLACEHOLDER = "The latest daily build of Vale for {platform} goes here."
PIN_PLATFORMS = {"daily-desktop": "macOS, Windows, and Linux", "daily-ios": "iPad and iPhone", "daily-android": "Android"}
USER_AGENT = "vale-ci (release post, 1.0)"


def send(method, url, body):
    """Sends a request to a webhook, and returns the response body."""
    request = urllib.request.Request(
        url,
        data=json.dumps(body).encode(),
        method=method,
        headers={"Content-Type": "application/json", "User-Agent": USER_AGENT},
    )
    with urllib.request.urlopen(request, timeout=30) as response:
        return response.read()


def pinned(kind, pins):
    """Returns the ID of the pinned message of the kind from the JSON text of DISCORD_PINS, or None."""
    if not kind.startswith("daily-") or not pins.strip():
        return None
    try:
        value = json.loads(pins).get(kind)
    except (ValueError, AttributeError):
        print("::warning::DISCORD_PINS is not a JSON object.")
        return None
    return str(value) if value and re.match(r"^\d+$", str(value)) else None


def edit_pin(url, kind, body, post_id=None):
    """Changes the pinned message of the kind to the body. A failure is only a warning.

    POST_ID is the ID of the new post. If the pinned message does not exist, the
    warning names the post, so that you can pin it and put its ID in DISCORD_DAILY_PINS.
    """
    message_id = pinned(kind, os.environ.get("DISCORD_PINS", ""))
    if not message_id:
        return
    edit = {key: body[key] for key in ("embeds", "allowed_mentions")} | {"content": ""}
    try:
        send("PATCH", f"{url}/messages/{message_id}", edit)
    except (urllib.error.URLError, OSError) as error:
        detail = error.read().decode(errors="replace") if isinstance(error, urllib.error.HTTPError) else error
        print(f"::warning::Discord did not change the pinned message of {kind}: {detail}")
        if isinstance(error, urllib.error.HTTPError) and error.code == 404:
            print(
                f"::warning::The message {message_id} of {kind} in DISCORD_DAILY_PINS does not exist. "
                f"Pin the new post {post_id or ''} in #dailies, and put its ID in DISCORD_DAILY_PINS."
            )
        return
    print(f"Changed the pinned message of {kind}.")


def make_pins(args):
    url = os.environ.get("DISCORD_WEBHOOK", "")
    if not url:
        sys.exit("DISCORD_WEBHOOK is not set.")
    pins = {}
    for kind, platform in PIN_PLATFORMS.items():
        body = {"username": "Vale", "content": PIN_PLACEHOLDER.format(platform=platform), "allowed_mentions": {"parse": []}}
        pins[kind] = json.loads(send("POST", f"{url}?wait=true", body))["id"]
    print(json.dumps(pins))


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
    try:
        posted = send("POST", f"{url}?wait=true", body)
    except urllib.error.HTTPError as error:
        sys.exit(f"Discord refused the post with status {error.code}:\n{error.read().decode(errors='replace')}")
    try:
        post_id = json.loads(posted)["id"]
    except (ValueError, KeyError, TypeError):
        post_id = None
    print(f"Posted {version} to the {args.kind} channel as message {post_id}.")
    edit_pin(url, args.kind, body, post_id)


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
    commands.add_parser("make-pins").set_defaults(run=make_pins)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
