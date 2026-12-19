#!/usr/bin/env python3
"""Manages the TestFlight builds of CI and writes the release notes.

CI runs `next-build` before it makes the archive, and `comment` and `notes`
after `xcodebuild` uploads a build.

Usage:
  testflight.py next-build --bundle-id ID
  testflight.py comment --app APP --state STATE --version V --build B --sha SHA --pr N
  testflight.py notes --bundle-id ID --version V --build B --sha SHA [--pr N]
                      [--notes-file FILE] [--daily] [--external [--group NAME] [--exclude-group NAME]
                      [--hold-during-review]]
  testflight.py expire --bundle-id ID --version V
  testflight.py beta-state --bundle-id ID --version V [--group NAME] [--exclude-group NAME]
  testflight.py daily-group --bundle-id ID --group NAME
  testflight.py release-notes --tag vX.Y.Z [--testflight]

`comment` reads GITHUB_REPOSITORY, and `gh` reads GH_TOKEN. `next-build`,
`notes`, `expire`, `beta-state`, and `daily-group` read ASC_KEY_PATH, ASC_KEY_ID, and ASC_ISSUER_ID, which
describe an App Store Connect API key. For a PR, `notes` reads PR_TITLE and
PR_BODY. With `--daily`, the notes file holds the changes of the daily build.
`release-notes` reads the history of the git repository.
"""

import argparse
import base64
import json
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

MARKER = "<!-- vale-testflight -->"
API = "https://api.appstoreconnect.apple.com"
LOCALE = "en-US"
# The waits in seconds before each new try of a request that failed.
RETRY_WAITS = (5, 15, 30, 60)
# The waits in seconds before each new try to give a new build to a group or to
# Beta App Review. For some minutes after a build is VALID, App Store Connect
# can return status 404 for it.
NEW_BUILD_WAITS = (15, 30, 60, 60, 120, 120, 180, 300)
# The limit of the "What to Test" text.
NOTES_LIMIT = 4000
# The first build number when App Store Connect has no build of the app.
FIRST_BUILD = 2000
# The subject of the commit that sets the version of a release.
RELEASE_SUBJECT = re.compile(r"^Release v\d+\.\d+\.\d+$")
# The apps of the repository, in the order of the comment, with the name that the comment shows.
APPS = {"vale": "Vale"}
STATES = {
    "uploading": "CI uploads it to TestFlight now.",
    "processing": "The upload is complete. Apple processes the build now.",
    "ready": "It is ready in the TestFlight app on the iPad and the iPhone.",
    "slow": "The upload is complete, but Apple did not finish in time. "
    "The build will appear in the TestFlight app, with no \"What to Test\" text.",
    "failed": "The upload failed.",
}


def test_section(body):
    """Returns the iPad and iPhone test steps of a PR description, or an empty string.

    The steps are below a heading that starts with "iPad test" or "iPhone test",
    or in a paragraph that starts with "iPad test:" or "iPhone test:". Each
    section starts with its name.
    """
    lines = re.sub(r"<!--.*?-->", "", body or "", flags=re.S).splitlines()
    sections = []
    for i, line in enumerate(lines):
        heading = re.match(r"^(#{1,6})\s*(iPad|iPhone) test", line, re.I)
        if heading:
            out = []
            for rest in lines[i + 1 :]:
                other = re.match(r"^(#{1,6})\s", rest)
                if other and len(other.group(1)) <= len(heading.group(1)):
                    break
                out.append(rest)
            sections.append((heading.group(2), "\n".join(out).strip()))
        paragraph = re.match(r"^(iPad|iPhone) test:\s*(.*)", line, re.I)
        if paragraph:
            out = [paragraph.group(2)]
            for rest in lines[i + 1 :]:
                if not rest.strip():
                    break
                out.append(rest)
            sections.append((paragraph.group(1), "\n".join(out).strip()))
    if len(sections) == 1:
        return sections[0][1]
    return "\n\n".join(f"{device} test:\n{steps}" for device, steps in sections)


def what_to_test(pr, title, body, sha):
    """Makes the "What to Test" text of a build."""
    if not pr:
        return f"main at commit {sha[:7]}"
    steps = test_section(body) or "The PR description has no iPad or iPhone test section."
    return f"PR #{int(pr)}: {title}\n\n{steps}"[:NOTES_LIMIT]


def next_build(numbers):
    """Returns the build number after the highest of `numbers`.

    A build number has up to three parts, for example `2057.1`. The new
    number is the first part of the highest number plus one.
    """
    parsed = []
    for number in numbers:
        try:
            parsed.append(tuple(int(part) for part in number.split(".")))
        except ValueError:
            continue
    if not parsed:
        return str(FIRST_BUILD)
    return str(max(parsed)[0] + 1)


def release_notes(version, subjects, first=False):
    """Makes the release notes from the subjects of the commits of the release.

    Each subject of a squash merge ends with the PR number, for example
    "Add the frame break (#906)". The commits that set a version are not in
    the notes.
    """
    if first:
        return f"The first beta of Vale {version}.\n"
    items = [f"- {s.strip()}" for s in subjects if s.strip() and not RELEASE_SUBJECT.match(s.strip())]
    if not items:
        return f"Vale {version} has no changes.\n"
    return f"Changes in Vale {version}:\n\n" + "\n".join(items) + "\n"


def testflight_text(notes):
    """Makes the "What to Test" text from the release notes.

    The text has no PR numbers, and it stops at a line inside the limit.
    """
    text = re.sub(r" \(#\d+\)$", "", notes.strip(), flags=re.M)
    if len(text) <= NOTES_LIMIT:
        return text
    cut = text[: NOTES_LIMIT - 2].rsplit("\n", 1)[0]
    return cut + "\n…"


def app_line(app, state, version, build, sha, run_url=""):
    """Makes the line of one app in the comment. The line starts with a marker of the app."""
    line = f"<!-- app:{app} --> {APPS[app]}: TestFlight build {build} of commit {sha}, version {version}: {STATES[state]}"
    if state == "failed" and run_url:
        line += f" The log is in the [workflow run]({run_url})."
    return line


def comment_body(old, app, state, version, build, sha, run_url=""):
    """Puts the line of one app in the comment, and keeps the lines of the other apps.

    `old` is the current text of the comment, or an empty string.
    """
    lines = {}
    for line in (old or "").splitlines():
        found = re.match(r"^<!-- app:(\w+) -->", line)
        if found and found.group(1) in APPS:
            lines[found.group(1)] = line
    lines[app] = app_line(app, state, version, build, sha, run_url)
    # GitHub shows a single newline as a line break, so each app has its own paragraph.
    return "\n\n".join([MARKER] + [lines[name] for name in APPS if name in lines]) + "\n"


def der_to_raw(der):
    """Changes an ECDSA P-256 signature from DER to the 64 bytes that a JWT holds."""
    if der[0] != 0x30 or der[2] != 0x02:
        raise ValueError("not a DER signature")
    r_len = der[3]
    r = der[4 : 4 + r_len]
    if der[4 + r_len] != 0x02:
        raise ValueError("not a DER signature")
    s_len = der[5 + r_len]
    s = der[6 + r_len : 6 + r_len + s_len]
    return b"".join(int.from_bytes(n, "big").to_bytes(32, "big") for n in (r, s))


def b64url(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def token(key_path, key_id, issuer_id, now=None):
    """Makes a token for the App Store Connect API. `openssl` signs it."""
    now = int(now if now is not None else time.time())
    header = {"alg": "ES256", "kid": key_id, "typ": "JWT"}
    claims = {"iss": issuer_id, "iat": now, "exp": now + 600, "aud": "appstoreconnect-v1"}
    signed = ".".join(b64url(json.dumps(part, separators=(",", ":")).encode()) for part in (header, claims))
    der = subprocess.run(
        ["openssl", "dgst", "-sha256", "-sign", key_path], input=signed.encode(), capture_output=True, check=True
    ).stdout
    return f"{signed}.{b64url(der_to_raw(der))}"


class Connect:
    """Sends requests to the App Store Connect API."""

    def __init__(self):
        self.key = (os.environ["ASC_KEY_PATH"], os.environ["ASC_KEY_ID"], os.environ["ASC_ISSUER_ID"])

    def request(self, method, path, query=None, body=None, not_found_waits=()):
        """Sends a request. `path` is a path of the API or a full URL of a next page.

        A server error or a lost connection gets four more tries. Status 404
        gets one more try after each wait of `not_found_waits`.
        """
        url = (path if path.startswith("https://") else API + path) + (
            "?" + urllib.parse.urlencode(query) if query else ""
        )
        data = None if body is None else json.dumps(body).encode()
        server_waits, missing_waits = iter(RETRY_WAITS), iter(not_found_waits)
        while True:
            # Each try gets a new token, because the waits can be longer than the life of a token.
            request = urllib.request.Request(url, data=data, method=method)
            request.add_header("Authorization", "Bearer " + token(*self.key))
            if data:
                request.add_header("Content-Type", "application/json")
            try:
                with urllib.request.urlopen(request, timeout=60) as response:
                    text = response.read()
                return json.loads(text) if text else None
            except urllib.error.HTTPError as error:
                detail = error.read().decode(errors="replace")
                waits = missing_waits if error.code == 404 else server_waits if error.code >= 500 else iter(())
                wait = next(waits, None)
                if wait is None:
                    sys.exit(f"{method} {path} failed with status {error.code}:\n{detail}")
                print(f"{method} {path} failed with status {error.code}. The next try is in {wait} s.", flush=True)
            except urllib.error.URLError as error:
                wait = next(server_waits, None)
                if wait is None:
                    sys.exit(f"{method} {path} failed: {error.reason}")
                print(f"{method} {path} failed: {error.reason}. The next try is in {wait} s.", flush=True)
            time.sleep(wait)

    def all(self, path, query):
        """Returns the items of all pages of a list."""
        items = []
        page = self.request("GET", path, query)
        while True:
            items.extend(page["data"])
            following = (page.get("links") or {}).get("next")
            if not following:
                return items
            page = self.request("GET", following)


def app_id(connect, bundle_id):
    apps = connect.request("GET", "/v1/apps", {"filter[bundleId]": bundle_id, "limit": 1})["data"]
    if not apps:
        sys.exit(f"App Store Connect has no app with the bundle ID {bundle_id}.")
    return apps[0]["id"]


def find_build(connect, app, version, build):
    found = connect.request(
        "GET",
        "/v1/builds",
        {"filter[app]": app, "filter[version]": build, "filter[preReleaseVersion.version]": version, "limit": 1},
    )["data"]
    return found[0] if found else None


def set_notes(connect, build_id, text):
    for item in connect.request("GET", f"/v1/builds/{build_id}/betaBuildLocalizations")["data"]:
        if item["attributes"]["locale"] == LOCALE:
            body = {"data": {"type": "betaBuildLocalizations", "id": item["id"], "attributes": {"whatsNew": text}}}
            connect.request("PATCH", f"/v1/betaBuildLocalizations/{item['id']}", body=body)
            return
    body = {
        "data": {
            "type": "betaBuildLocalizations",
            "attributes": {"locale": LOCALE, "whatsNew": text},
            "relationships": {"build": {"data": {"type": "builds", "id": build_id}}},
        }
    }
    connect.request("POST", "/v1/betaBuildLocalizations", body=body)


def external_group(groups, name="", exclude=""):
    """Returns the external group with the name, or the only external group if `name` is empty.

    The group with the name `exclude` is not a choice. The names match with no
    regard to case.
    """
    external = [
        g
        for g in groups
        if not g["attributes"].get("isInternalGroup")
        and not (exclude and g["attributes"]["name"].casefold() == exclude.strip().casefold())
    ]
    if name:
        found = [g for g in external if g["attributes"]["name"].casefold() == name.strip().casefold()]
        if not found:
            sys.exit(f"The app has no external TestFlight group with the name {name}.")
        return found[0]
    if len(external) != 1:
        names = ", ".join(g["attributes"]["name"] for g in external) or "none"
        sys.exit(f"Give the name of the external group. The external groups of the app are: {names}.")
    return external[0]


def beta_state(states):
    """Returns `available` if testers of the external group can install a build.

    `states` holds the external build state of each build of the version in
    the group. If no build is available, the result is `rejected` if Apple
    rejected one, `waiting` if one waits for Apple, or `none`.
    """
    states = set(states)
    if states & {"BETA_APPROVED", "IN_BETA_TESTING"}:
        return "available"
    if "BETA_REJECTED" in states:
        return "rejected"
    return "waiting" if states else "none"


# The external build states of a build that waits for Beta App Review or is in review.
REVIEW_STATES = {"WAITING_FOR_BETA_REVIEW", "IN_BETA_REVIEW"}


def build_in_review(connect, app):
    """Returns the build number of a recent build of the app that waits for Beta App Review or is in review, or None."""
    query = {
        "filter[app]": app,
        "sort": "-uploadedDate",
        "include": "buildBetaDetail",
        "fields[builds]": "version,buildBetaDetail",
        "fields[buildBetaDetails]": "externalBuildState",
        "limit": 50,
    }
    page = connect.request("GET", "/v1/builds", query)
    return in_review(page)


def in_review(page):
    """Returns the build number of a build in the page that waits for Beta App Review or is in review, or None."""
    states = {i["id"]: i["attributes"].get("externalBuildState") for i in page.get("included", []) if i["type"] == "buildBetaDetails"}
    for build in page["data"]:
        detail = ((build.get("relationships") or {}).get("buildBetaDetail") or {}).get("data") or {}
        if states.get(detail.get("id")) in REVIEW_STATES:
            return build["attributes"]["version"]
    return None


def find_external_group(connect, app, name, exclude=""):
    query = {"filter[app]": app, "fields[betaGroups]": "name,isInternalGroup", "limit": 200}
    return external_group(connect.all("/v1/betaGroups", query), name, exclude)


# The start of the "What to Test" text of a daily build.
DAILY_PREFIX = "Daily build of main at commit "


def daily_text(commit, changes=""):
    """Makes the "What to Test" text of a daily build, with the changes since the last daily build."""
    text = (
        f"{DAILY_PREFIX}{commit}. It has the newest changes, and it can be unstable. "
        "A change can break a feature or a project file. Keep a copy of your projects."
    )
    return testflight_text(f"{text}\n\n{changes.strip()}" if changes.strip() else text)


def external_state(connect, build_id):
    """Returns the external build state of one build."""
    found = connect.request("GET", f"/v1/builds/{build_id}", {"include": "buildBetaDetail"})
    details = [i for i in found.get("included", []) if i["type"] == "buildBetaDetails"]
    return details[0]["attributes"]["externalBuildState"] if details else ""


def add_to_group(connect, app, build_id, name, exclude=""):
    """Adds a build to an external group, and submits it to Beta App Review."""
    group = find_external_group(connect, app, name, exclude)
    name = group["attributes"]["name"]
    body = {"data": [{"type": "builds", "id": build_id}]}
    start = time.monotonic()
    connect.request(
        "POST", f"/v1/betaGroups/{group['id']}/relationships/builds", body=body, not_found_waits=NEW_BUILD_WAITS
    )
    print(f"The build is in the group {name} after {time.monotonic() - start:.0f} s.", flush=True)
    submit(connect, build_id)
    print(f"The build waits for Beta App Review after {time.monotonic() - start:.0f} s.", flush=True)


def submit(connect, build_id):
    body = {
        "data": {
            "type": "betaAppReviewSubmissions",
            "relationships": {"build": {"data": {"type": "builds", "id": build_id}}},
        }
    }
    connect.request("POST", "/v1/betaAppReviewSubmissions", body=body, not_found_waits=NEW_BUILD_WAITS)


def daily_fix(page, group_id):
    """Returns what the newest daily build of the page needs: `add`, `submit`, or None.

    The result is a pair of the action and the build. A daily build is a build
    whose "What to Test" text is the daily text. `add` means that the build is
    VALID and not in the group. `submit` means that it is in the group and not
    submitted to Beta App Review.
    """
    included = {(i["type"], i["id"]): i["attributes"] for i in page.get("included", [])}

    def related(build, name):
        data = ((build.get("relationships") or {}).get(name) or {}).get("data")
        return data if isinstance(data, list) else [data] if data else []

    for build in page["data"]:
        if build["attributes"].get("expired"):
            continue
        texts = [included.get((r["type"], r["id"]), {}).get("whatsNew") or "" for r in related(build, "betaBuildLocalizations")]
        if not any(t.startswith(DAILY_PREFIX) for t in texts):
            continue
        if build["attributes"].get("processingState") != "VALID":
            return None, build
        if group_id not in {g["id"] for g in related(build, "betaGroups")}:
            return "add", build
        details = related(build, "buildBetaDetail")
        state = included.get((details[0]["type"], details[0]["id"]), {}).get("externalBuildState") if details else None
        return ("submit" if state == "READY_FOR_BETA_SUBMISSION" else None), build
    return None, None


def daily_group(args):
    """Adds the newest daily build to the daily group, and submits it, if the upload job did not.

    While another build waits for Beta App Review or is in review, the build
    waits, as the upload job holds it.
    """
    connect = Connect()
    app = app_id(connect, args.bundle_id)
    group = find_external_group(connect, app, args.group)
    query = {
        "filter[app]": app,
        "sort": "-uploadedDate",
        "include": "buildBetaDetail,betaBuildLocalizations,betaGroups",
        "fields[builds]": "version,expired,processingState,buildBetaDetail,betaBuildLocalizations,betaGroups",
        "fields[buildBetaDetails]": "externalBuildState",
        "fields[betaBuildLocalizations]": "whatsNew",
        "fields[betaGroups]": "name",
        "limit": 50,
    }
    action, build = daily_fix(connect.request("GET", "/v1/builds", query), group["id"])
    if not build:
        print("App Store Connect has no daily build.")
        return
    number = build["attributes"]["version"]
    if not action:
        print(f"The newest daily build {number} needs nothing.")
        return
    waiting = build_in_review(connect, app)
    if waiting:
        print(f"Build {waiting} is in Beta App Review, so the daily build {number} waits.")
        return
    if action == "add":
        print(f"::warning::The daily build {number} is not in the group {args.group}. It goes there now.")
        add_to_group(connect, app, build["id"], args.group)
    else:
        print(f"::warning::The daily build {number} is not submitted to Beta App Review. It goes there now.")
        submit(connect, build["id"])
        print(f"The daily build {number} waits for Beta App Review.")


def gh(*args, stdin=None):
    result = subprocess.run(["gh", *args], input=stdin, text=True, capture_output=True)
    if result.returncode != 0:
        sys.exit(f"gh {' '.join(args)} failed:\n{result.stderr}")
    return result.stdout


def comment(args):
    """Writes the line of one app in the comment of the PR.

    The jobs of two apps can write at the same time, so the function reads the
    comment again after each write, and writes again if its line is not there.
    """
    repo = os.environ["GITHUB_REPOSITORY"]
    number = int(args.pr)
    mine = app_line(args.app, args.state, args.version, args.build, args.sha, args.run_url)
    for wait in (*RETRY_WAITS, None):
        old = json.loads(
            gh(
                "api",
                "--paginate",
                "--slurp",
                f"repos/{repo}/issues/{number}/comments?per_page=100",
            )
        )
        old = [c for page in old for c in page if c["body"].startswith(MARKER)]
        text = old[0]["body"] if old else ""
        body = json.dumps(
            {"body": comment_body(text, args.app, args.state, args.version, args.build, args.sha, args.run_url)}
        )
        if old:
            gh("api", "--method", "PATCH", f"repos/{repo}/issues/comments/{old[0]['id']}", "--input", "-", stdin=body)
            written = json.loads(gh("api", f"repos/{repo}/issues/comments/{old[0]['id']}"))["body"]
        else:
            written = json.loads(
                gh("api", "--method", "POST", f"repos/{repo}/issues/{number}/comments", "--input", "-", stdin=body)
            )["body"]
        if mine in written.splitlines():
            return
        if wait is None:
            sys.exit("Another job changed the comment at the same time, and the line of this app is not in it.")
        time.sleep(wait)


def notes(args):
    """Waits for Apple to process the build, then sets the text.

    Writes `state=ready`, `state=slow`, or `state=held` to the file that
    GITHUB_OUTPUT names. With `--hold-during-review`, the build does not go to
    the external group while another build waits for Beta App Review or is in
    review, and the state is `held`.
    """
    connect = Connect()
    app = app_id(connect, args.bundle_id)
    given = ""
    if args.notes_file:
        with open(args.notes_file) as file:
            given = file.read()
    if args.daily:
        text = daily_text(args.sha[:7], given)
    elif args.notes_file:
        text = testflight_text(given)
    else:
        text = what_to_test(args.pr, os.environ.get("PR_TITLE", ""), os.environ.get("PR_BODY", ""), args.sha)

    state = "slow"
    deadline = time.monotonic() + args.timeout
    while True:
        build = find_build(connect, app, args.version, args.build)
        processing = build["attributes"]["processingState"] if build else "not listed"
        print(f"Build {args.build} of version {args.version}: {processing}", flush=True)
        if processing == "VALID":
            set_notes(connect, build["id"], text)
            waiting = build_in_review(connect, app) if args.external and args.hold_during_review else None
            if waiting:
                print(f"::notice::Build {waiting} is in Beta App Review, so build {args.build} does not go to the group.")
                state = "held"
                break
            if args.external:
                add_to_group(connect, app, build["id"], args.group, args.exclude_group)
            state = "ready"
            break
        if processing in ("FAILED", "INVALID"):
            sys.exit(f"Apple rejected the build. The state is {processing}.")
        if time.monotonic() >= deadline:
            if args.external:
                sys.exit("Apple did not finish in time. The build is not in the external group.")
            print("::warning::Apple did not finish in time. The build has no \"What to Test\" text.")
            break
        time.sleep(args.interval)

    write_output("state", state)


def write_output(name, value):
    output = os.environ.get("GITHUB_OUTPUT")
    if output:
        with open(output, "a") as file:
            file.write(f"{name}={value}\n")


def next_build_command(args):
    """Prints the next build number of the app, and writes it as `build` to GITHUB_OUTPUT."""
    connect = Connect()
    query = {"filter[app]": app_id(connect, args.bundle_id), "fields[builds]": "version", "limit": 200}
    builds = connect.all("/v1/builds", query)
    number = next_build(b["attributes"]["version"] for b in builds)
    print(number)
    write_output("build", number)


def expire(args):
    """Expires the builds of one version, for example the builds of a closed PR."""
    connect = Connect()
    query = {
        "filter[app]": app_id(connect, args.bundle_id),
        "filter[preReleaseVersion.version]": args.version,
        "filter[expired]": "false",
        "fields[builds]": "version",
        "limit": 200,
    }
    builds = connect.all("/v1/builds", query)
    for build in builds:
        body = {"data": {"type": "builds", "id": build["id"], "attributes": {"expired": True}}}
        connect.request("PATCH", f"/v1/builds/{build['id']}", body=body)
        print(f"Build {build['attributes']['version']} of version {args.version} expired.", flush=True)
    if not builds:
        print(f"Version {args.version} has no builds to expire.")


def beta_state_command(args):
    """Prints the state of the builds of a version in the external group, and writes it as `state` to GITHUB_OUTPUT."""
    connect = Connect()
    app = app_id(connect, args.bundle_id)
    group = find_external_group(connect, app, args.group, args.exclude_group)
    query = {
        "filter[app]": app,
        "filter[preReleaseVersion.version]": args.version,
        "filter[betaGroups]": group["id"],
        "include": "buildBetaDetail",
        "fields[buildBetaDetails]": "externalBuildState",
        "limit": 50,
    }
    found = connect.request("GET", "/v1/builds", query)
    details = [i for i in found.get("included", []) if i["type"] == "buildBetaDetails"]
    state = beta_state(d["attributes"]["externalBuildState"] for d in details)
    print(f"Version {args.version} in the group {group['attributes']['name']}: {state}")
    write_output("state", state)


def git(*args):
    result = subprocess.run(["git", *args], text=True, capture_output=True)
    return result.stdout if result.returncode == 0 else None


def release_notes_command(args):
    """Prints the release notes of a tag. The notes list the commits after the tag of the last release."""
    found = re.match(r"^v(\d+\.\d+\.\d+)$", args.tag)
    if not found:
        sys.exit(f"The tag {args.tag} is not vX.Y.Z.")
    if git("rev-parse", "--verify", "--quiet", f"{args.tag}^{{commit}}") is None:
        sys.exit(f"The repository has no tag {args.tag}.")
    previous = git("describe", "--tags", "--abbrev=0", "--match", "v[0-9]*.[0-9]*.[0-9]*", f"{args.tag}^")
    if previous is None:
        notes = release_notes(found.group(1), [], first=True)
    else:
        subjects = git("log", "--format=%s", f"{previous.strip()}..{args.tag}").splitlines()
        notes = release_notes(found.group(1), subjects)
    sys.stdout.write(testflight_text(notes) + "\n" if args.testflight else notes)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)

    p = commands.add_parser("comment")
    p.add_argument("--state", required=True, choices=sorted(STATES))
    p.add_argument("--pr", required=True)
    p.add_argument("--run-url", default="")
    p.add_argument("--app", default="vale", choices=sorted(APPS))
    p.set_defaults(run=comment)

    q = commands.add_parser("notes")
    q.add_argument("--bundle-id", required=True)
    q.add_argument("--pr", default="")
    q.add_argument("--timeout", type=int, default=1500)
    q.add_argument("--interval", type=int, default=30)
    q.add_argument("--notes-file", default="")
    q.add_argument("--daily", action="store_true")
    q.add_argument("--external", action="store_true")
    q.add_argument("--hold-during-review", action="store_true")
    q.add_argument("--group", default="")
    q.add_argument("--exclude-group", default="")
    q.set_defaults(run=notes)

    for command in (p, q):
        command.add_argument("--version", required=True)
        command.add_argument("--build", required=True)
        command.add_argument("--sha", required=True)

    n = commands.add_parser("next-build")
    n.add_argument("--bundle-id", required=True)
    n.set_defaults(run=next_build_command)

    e = commands.add_parser("expire")
    e.add_argument("--bundle-id", required=True)
    e.add_argument("--version", required=True)
    e.set_defaults(run=expire)

    b = commands.add_parser("beta-state")
    b.add_argument("--bundle-id", required=True)
    b.add_argument("--version", required=True)
    b.add_argument("--group", default="")
    b.add_argument("--exclude-group", default="")
    b.set_defaults(run=beta_state_command)

    g = commands.add_parser("daily-group")
    g.add_argument("--bundle-id", required=True)
    g.add_argument("--group", required=True)
    g.set_defaults(run=daily_group)

    r = commands.add_parser("release-notes")
    r.add_argument("--tag", required=True)
    r.add_argument("--testflight", action="store_true")
    r.set_defaults(run=release_notes_command)

    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
