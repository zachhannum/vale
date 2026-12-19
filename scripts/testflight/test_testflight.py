"""Tests for testflight.py. Run: python3 -m unittest discover scripts/testflight"""

import base64
import json
import shutil
import subprocess
import tempfile
import io
import unittest
import urllib.error
from pathlib import Path
from unittest import mock

import testflight


class WhatToTest(unittest.TestCase):
    def test_shows_the_pr_and_the_ipad_test(self):
        text = testflight.what_to_test("12", "Globe", "## iPad test\n\nDraw a line.\n\n## Notes\n\nNo.", "abc1234def")
        self.assertEqual(text, "PR #12: Globe\n\nDraw a line.")

    def test_reads_a_paragraph(self):
        body = "Closes #1\n\niPad test: Open the app.\nDraw a line.\n\nDesign reference: x"
        self.assertEqual(testflight.test_section(body), "Open the app.\nDraw a line.")

    def test_reads_an_iphone_paragraph(self):
        body = "Closes #1\n\niPhone test: Turn the globe.\n"
        self.assertEqual(testflight.test_section(body), "Turn the globe.")

    def test_reads_both_devices(self):
        body = "iPad test: Draw a line.\n\niPhone test: Turn the globe."
        self.assertEqual(
            testflight.test_section(body),
            "iPad test:\nDraw a line.\n\niPhone test:\nTurn the globe.",
        )

    def test_skips_template_comments(self):
        body = "### iPad test steps\n<!-- Write the steps. -->\n1. Pan.\n#### Detail\nMore.\n## Other"
        self.assertEqual(testflight.test_section(body), "1. Pan.\n#### Detail\nMore.")

    def test_no_section(self):
        self.assertIn("has no iPad or iPhone test section", testflight.what_to_test("12", "Globe", None, "abc1234"))

    def test_main_shows_the_commit(self):
        self.assertEqual(testflight.what_to_test("", "", "", "abc1234def"), "main at commit abc1234")

    def test_stays_inside_the_limit(self):
        text = testflight.what_to_test("12", "Globe", "iPad test: " + "x" * 5000, "abc1234")
        self.assertEqual(len(text), testflight.NOTES_LIMIT)


class Comment(unittest.TestCase):
    def test_shows_the_build_number_the_commit_and_the_state(self):
        for state, sentence in testflight.STATES.items():
            body = testflight.comment_body("", "vale", state, "0.1.12", "57.1", "abc1234def")
            self.assertTrue(body.startswith(testflight.MARKER))
            self.assertIn("Vale: TestFlight build 57.1 of commit abc1234def, version 0.1.12", body)
            self.assertIn(sentence, body)

    def test_a_failure_links_to_the_run(self):
        body = testflight.comment_body("", "vale", "failed", "0.1.12", "57.1", "abc1234", "https://example.org/run")
        self.assertIn("(https://example.org/run)", body)

    def test_replaces_the_line_of_the_same_app(self):
        first = testflight.comment_body("", "vale", "uploading", "0.1.12", "58.1", "abc1234")
        second = testflight.comment_body(first, "vale", "ready", "0.1.12", "58.1", "abc1234")
        self.assertEqual(second.count("Vale:"), 1)
        self.assertIn(testflight.STATES["ready"], second)


class NextBuild(unittest.TestCase):
    def test_follows_the_highest_number(self):
        self.assertEqual(testflight.next_build(["2057.1", "2101.2", "2099", "1"]), "2102")

    def test_compares_numbers_not_text(self):
        self.assertEqual(testflight.next_build(["999", "10000"]), "10001")

    def test_starts_at_the_first_number(self):
        self.assertEqual(testflight.next_build([]), str(testflight.FIRST_BUILD))

    @mock.patch("testflight.token", return_value="t")
    def test_reads_all_pages(self, _token):
        pages = [
            {"data": [{"attributes": {"version": "2100.1"}}], "links": {"next": "https://api.example/next"}},
            {"data": [{"attributes": {"version": "2140"}}], "links": {}},
        ]
        connect = _connect()
        with mock.patch.object(connect, "request", side_effect=pages) as request:
            builds = connect.all("/v1/builds", {"limit": 200})
        self.assertEqual(testflight.next_build(b["attributes"]["version"] for b in builds), "2141")
        self.assertEqual(request.call_args_list[1], mock.call("GET", "https://api.example/next"))


class Expire(unittest.TestCase):
    @mock.patch.dict("os.environ", {"ASC_KEY_PATH": "k", "ASC_KEY_ID": "i", "ASC_ISSUER_ID": "s"})
    def test_expires_each_build_of_the_version(self):
        calls = []

        def request(method, path, query=None, body=None):
            calls.append((method, path, query, body))
            if path == "/v1/apps":
                return {"data": [{"id": "app"}]}
            if path == "/v1/builds":
                return {"data": [{"id": "b1", "attributes": {"version": "2100"}}, {"id": "b2", "attributes": {"version": "2101"}}]}
            return None

        with mock.patch.object(testflight.Connect, "request", side_effect=request):
            testflight.expire(mock.Mock(bundle_id="dev.vale.app", version="0.1.12"))
        query = calls[1][2]
        self.assertEqual(query["filter[preReleaseVersion.version]"], "0.1.12")
        self.assertEqual(query["filter[expired]"], "false")
        patches = [c for c in calls if c[0] == "PATCH"]
        self.assertEqual([c[1] for c in patches], ["/v1/builds/b1", "/v1/builds/b2"])
        self.assertTrue(all(c[3]["data"]["attributes"] == {"expired": True} for c in patches))


class ExternalGroup(unittest.TestCase):
    GROUPS = [
        {"id": "1", "attributes": {"name": "Team", "isInternalGroup": True}},
        {"id": "2", "attributes": {"name": "Alpha test", "isInternalGroup": False}},
    ]

    def test_finds_the_only_external_group(self):
        self.assertEqual(testflight.external_group(self.GROUPS)["id"], "2")

    def test_matches_the_name_with_no_regard_to_case(self):
        self.assertEqual(testflight.external_group(self.GROUPS, "alpha TEST")["id"], "2")

    def test_never_picks_an_internal_group(self):
        with self.assertRaises(SystemExit):
            testflight.external_group(self.GROUPS, "Team")

    def test_two_external_groups_need_a_name(self):
        groups = self.GROUPS + [{"id": "3", "attributes": {"name": "Other", "isInternalGroup": False}}]
        with self.assertRaises(SystemExit):
            testflight.external_group(groups)


class TwoExternalGroups(unittest.TestCase):
    GROUPS = ExternalGroup.GROUPS + [{"id": "3", "attributes": {"name": "Dailies", "isInternalGroup": False}}]

    def test_the_release_group_is_the_one_that_is_not_the_daily_group(self):
        self.assertEqual(testflight.external_group(self.GROUPS, "", "dailies")["id"], "2")

    def test_the_daily_group_by_its_name(self):
        self.assertEqual(testflight.external_group(self.GROUPS, "Dailies")["id"], "3")


class DailyText(unittest.TestCase):
    def test_the_daily_text_names_the_commit_and_warns(self):
        text = testflight.daily_text("abc1234")
        self.assertTrue(text.startswith("Daily build of main at commit abc1234."))
        self.assertIn("can be unstable", text)

    def test_the_daily_text_lists_the_changes_with_no_pr_numbers(self):
        text = testflight.daily_text("abc1234", "Changes since the last daily build:\n\n- Add a brush (#2)\n")
        self.assertTrue(text.startswith("Daily build of main at commit abc1234."))
        self.assertTrue(text.endswith("Changes since the last daily build:\n\n- Add a brush"))

    def test_a_long_daily_text_stops_inside_the_limit(self):
        changes = "\n".join(f"- Change number {i} of many" for i in range(400))
        text = testflight.daily_text("abc1234", changes)
        self.assertLessEqual(len(text), testflight.NOTES_LIMIT)
        self.assertTrue(text.startswith("Daily build of main at commit abc1234."))
        self.assertTrue(text.endswith("\n…"))


class AddToGroup(unittest.TestCase):
    def test_adds_the_build_to_the_group_and_submits_it(self):
        connect = mock.Mock()
        connect.all.return_value = ExternalGroup.GROUPS
        testflight.add_to_group(connect, "app", "b1", "Alpha test")
        posts = [c for c in connect.request.call_args_list if c.args[0] == "POST"]
        self.assertEqual(posts[0].args[1], "/v1/betaGroups/2/relationships/builds")
        self.assertEqual(posts[0].kwargs["body"], {"data": [{"type": "builds", "id": "b1"}]})
        self.assertEqual(posts[1].args[1], "/v1/betaAppReviewSubmissions")
        self.assertEqual(posts[1].kwargs["body"]["data"]["relationships"]["build"]["data"]["id"], "b1")

    def test_both_requests_wait_for_a_new_build(self):
        connect = mock.Mock()
        connect.all.return_value = ExternalGroup.GROUPS
        testflight.add_to_group(connect, "app", "b1", "Alpha test")
        posts = [c for c in connect.request.call_args_list if c.args[0] == "POST"]
        self.assertEqual([c.kwargs["not_found_waits"] for c in posts], [testflight.NEW_BUILD_WAITS] * 2)


def _page(*states):
    data, included = [], []
    for n, state in enumerate(states):
        data.append({"id": f"b{n}", "attributes": {"version": str(2300 - n)}, "relationships": {"buildBetaDetail": {"data": {"id": f"d{n}"}}}})
        included.append({"type": "buildBetaDetails", "id": f"d{n}", "attributes": {"externalBuildState": state}})
    return {"data": data, "included": included}


class InReview(unittest.TestCase):
    def test_finds_a_build_that_waits_or_is_in_review(self):
        self.assertEqual(testflight.in_review(_page("READY_FOR_BETA_SUBMISSION", "WAITING_FOR_BETA_REVIEW")), "2299")
        self.assertEqual(testflight.in_review(_page("IN_BETA_REVIEW")), "2300")

    def test_no_build_in_review(self):
        self.assertIsNone(testflight.in_review(_page("IN_BETA_TESTING", "BETA_APPROVED", "BETA_REJECTED")))
        self.assertIsNone(testflight.in_review({"data": []}))


class HoldDuringReview(unittest.TestCase):
    def args(self, hold):
        return mock.Mock(bundle_id="id", notes_file="", daily=True, sha="abc1234def", pr="", version="0.2.0", build="2301",
                         external=True, group="Dailies", exclude_group="", hold_during_review=hold, timeout=1, interval=0)

    def run_notes(self, hold, review):
        with (
            mock.patch("testflight.Connect"),
            mock.patch("testflight.app_id", return_value="app"),
            mock.patch("testflight.find_build", return_value={"id": "b1", "attributes": {"processingState": "VALID"}}),
            mock.patch("testflight.set_notes"),
            mock.patch("testflight.build_in_review", return_value=review),
            mock.patch("testflight.add_to_group") as add,
            mock.patch("testflight.write_output") as output,
        ):
            testflight.notes(self.args(hold))
        return add, output

    def test_holds_the_build_while_another_is_in_review(self):
        add, output = self.run_notes(True, "2233")
        add.assert_not_called()
        output.assert_called_once_with("state", "held")

    def test_adds_the_build_when_no_build_is_in_review(self):
        add, output = self.run_notes(True, None)
        add.assert_called_once()
        output.assert_called_once_with("state", "ready")

    def test_a_release_build_is_not_held(self):
        add, output = self.run_notes(False, "2233")
        add.assert_called_once()
        output.assert_called_once_with("state", "ready")


class BetaState(unittest.TestCase):
    def test_an_approved_build_is_available(self):
        self.assertEqual(testflight.beta_state(["WAITING_FOR_BETA_REVIEW", "IN_BETA_TESTING"]), "available")
        self.assertEqual(testflight.beta_state(["BETA_APPROVED"]), "available")

    def test_other_states(self):
        self.assertEqual(testflight.beta_state(["BETA_REJECTED"]), "rejected")
        self.assertEqual(testflight.beta_state(["IN_BETA_REVIEW"]), "waiting")
        self.assertEqual(testflight.beta_state([]), "none")


class ReleaseNotes(unittest.TestCase):
    def test_lists_the_changes_and_skips_the_version_commits(self):
        notes = testflight.release_notes("0.3.0", ["Add the frame break (#906)", "Release v0.2.1", "Remove Isotherm (#909)"])
        self.assertEqual(notes, "Changes in Vale 0.3.0:\n\n- Add the frame break (#906)\n- Remove Isotherm (#909)\n")

    def test_the_first_release(self):
        self.assertEqual(testflight.release_notes("0.2.1", ["x"], first=True), "The first beta of Vale 0.2.1.\n")

    def test_testflight_text_has_no_pr_numbers(self):
        notes = testflight.release_notes("0.3.0", ["Add the frame break (#906)"])
        self.assertEqual(testflight.testflight_text(notes), "Changes in Vale 0.3.0:\n\n- Add the frame break")

    def test_testflight_text_stops_at_a_line_inside_the_limit(self):
        notes = testflight.release_notes("0.3.0", [f"Change number {i} of many (#{i})" for i in range(400)])
        text = testflight.testflight_text(notes)
        self.assertLessEqual(len(text), testflight.NOTES_LIMIT)
        self.assertTrue(text.endswith("of many\n…"))

    @unittest.skipUnless(shutil.which("git"), "needs git")
    def test_reads_the_commits_after_the_last_release(self):
        with tempfile.TemporaryDirectory() as tmp:
            def run(*args):
                subprocess.run(["git", "-C", tmp, *args], check=True, capture_output=True)

            run("init", "-q")
            run("config", "user.name", "Test")
            run("config", "user.email", "test@example.org")
            for subject, tag in [("Start (#1)", None), ("Release v0.2.0", "v0.2.0"), ("Add a brush (#2)", None), ("Release v0.2.1", "v0.2.1")]:
                run("commit", "-q", "--allow-empty", "-m", subject)
                if tag:
                    run("tag", tag)
            out = io.StringIO()
            with mock.patch("sys.stdout", out), mock.patch("testflight.git", side_effect=lambda *a: _git(tmp, *a)):
                testflight.release_notes_command(mock.Mock(tag="v0.2.1", testflight=False))
            self.assertEqual(out.getvalue(), "Changes in Vale 0.2.1:\n\n- Add a brush (#2)\n")
            out = io.StringIO()
            with mock.patch("sys.stdout", out), mock.patch("testflight.git", side_effect=lambda *a: _git(tmp, *a)):
                testflight.release_notes_command(mock.Mock(tag="v0.2.0", testflight=True))
            self.assertEqual(out.getvalue(), "The first beta of Vale 0.2.0.\n")


def _git(directory, *args):
    result = subprocess.run(["git", "-C", directory, *args], text=True, capture_output=True)
    return result.stdout if result.returncode == 0 else None


class Token(unittest.TestCase):
    def test_der_to_raw_pads_and_strips(self):
        r = bytes([0x00, 0x80]) + bytes(31)  # 33 bytes with a sign byte
        s = bytes([0x01]) * 31  # 31 bytes
        der = bytes([0x30, 4 + len(r) + len(s), 0x02, len(r)]) + r + bytes([0x02, len(s)]) + s
        raw = testflight.der_to_raw(der)
        self.assertEqual(len(raw), 64)
        self.assertEqual(raw[:32], r[1:])
        self.assertEqual(raw[32:], bytes(1) + s)

    @unittest.skipUnless(shutil.which("openssl"), "needs openssl")
    def test_token_has_the_claims_and_a_64_byte_signature(self):
        with tempfile.TemporaryDirectory() as tmp:
            key = Path(tmp) / "key.p8"
            subprocess.run(
                ["openssl", "genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256", "-out", str(key)],
                check=True,
                capture_output=True,
            )
            header, claims, signature = testflight.token(str(key), "KEY", "ISSUER", now=1000).split(".")

        def decode(part):
            return base64.urlsafe_b64decode(part + "=" * (-len(part) % 4))

        self.assertEqual(json.loads(decode(header)), {"alg": "ES256", "kid": "KEY", "typ": "JWT"})
        self.assertEqual(
            json.loads(decode(claims)), {"iss": "ISSUER", "iat": 1000, "exp": 1600, "aud": "appstoreconnect-v1"}
        )
        self.assertEqual(len(decode(signature)), 64)


def _connect():
    with mock.patch.dict("os.environ", {"ASC_KEY_PATH": "k", "ASC_KEY_ID": "i", "ASC_ISSUER_ID": "s"}):
        return testflight.Connect()


def _daily(number, processing="VALID", groups=(), state="READY_FOR_BETA_SUBMISSION", text=None, expired=False):
    """Returns a build of a page of `GET /v1/builds`, and the items that the page includes for it."""
    build = {
        "id": f"b{number}",
        "attributes": {"version": number, "processingState": processing, "expired": expired},
        "relationships": {
            "buildBetaDetail": {"data": {"type": "buildBetaDetails", "id": f"d{number}"}},
            "betaBuildLocalizations": {"data": [{"type": "betaBuildLocalizations", "id": f"l{number}"}]},
            "betaGroups": {"data": [{"type": "betaGroups", "id": g} for g in groups]},
        },
    }
    text = testflight.daily_text("abc1234") if text is None else text
    included = [
        {"type": "buildBetaDetails", "id": f"d{number}", "attributes": {"externalBuildState": state}},
        {"type": "betaBuildLocalizations", "id": f"l{number}", "attributes": {"whatsNew": text}},
    ]
    return build, included


def _builds(*builds):
    """Returns a page of builds, newest first."""
    return {"data": [b for b, _ in builds], "included": [i for _, items in builds for i in items]}


class DailyFix(unittest.TestCase):
    def action(self, *builds):
        action, build = testflight.daily_fix(_builds(*builds), "g")
        return action, build and build["attributes"]["version"]

    def test_a_valid_daily_build_out_of_the_group_is_added(self):
        self.assertEqual(self.action(_daily("2252")), ("add", "2252"))

    def test_a_daily_build_in_the_group_that_is_not_submitted_is_submitted(self):
        self.assertEqual(self.action(_daily("2252", groups=["g"])), ("submit", "2252"))

    def test_a_submitted_daily_build_needs_nothing(self):
        for state in ("WAITING_FOR_BETA_REVIEW", "IN_BETA_REVIEW", "BETA_APPROVED", "IN_BETA_TESTING"):
            self.assertEqual(self.action(_daily("2255", groups=["g"], state=state)), (None, "2255"))

    def test_only_the_newest_daily_build_counts(self):
        builds = (_daily("2255", groups=["g"], state="WAITING_FOR_BETA_REVIEW"), _daily("2252"))
        self.assertEqual(self.action(*builds), (None, "2255"))

    def test_a_daily_build_that_apple_processes_waits(self):
        self.assertEqual(self.action(_daily("2256", processing="PROCESSING"), _daily("2252")), (None, "2256"))

    def test_other_builds_and_expired_builds_do_not_count(self):
        builds = (_daily("2260", text="PR #12: Add a brush."), _daily("2259", expired=True), _daily("2252"))
        self.assertEqual(self.action(*builds), ("add", "2252"))

    def test_no_daily_build_is_no_action(self):
        self.assertEqual(self.action(_daily("2260", text="PR #12: Add a brush.")), (None, None))


@mock.patch.dict("os.environ", {"ASC_KEY_PATH": "k", "ASC_KEY_ID": "i", "ASC_ISSUER_ID": "s"})
class DailyGroup(unittest.TestCase):
    ARGS = mock.Mock(bundle_id="dev.vale.app", group="Dailies")

    def run_with(self, page, waiting=None):
        connect = mock.Mock()
        connect.request.return_value = page
        with (
            mock.patch("testflight.Connect", return_value=connect),
            mock.patch("testflight.app_id", return_value="app"),
            mock.patch("testflight.find_external_group", return_value={"id": "g"}),
            mock.patch("testflight.build_in_review", return_value=waiting),
            mock.patch("testflight.add_to_group") as add,
            mock.patch("testflight.submit") as submit,
        ):
            testflight.daily_group(self.ARGS)
        return add, submit

    def test_adds_and_submits_a_build_that_is_out_of_the_group(self):
        add, submit = self.run_with(_builds(_daily("2252")))
        add.assert_called_once_with(mock.ANY, "app", "b2252", "Dailies")
        submit.assert_not_called()

    def test_submits_a_build_in_the_group(self):
        add, submit = self.run_with(_builds(_daily("2252", groups=["g"])))
        add.assert_not_called()
        submit.assert_called_once_with(mock.ANY, "b2252")

    def test_holds_the_build_while_another_build_is_in_review(self):
        add, submit = self.run_with(_builds(_daily("2252")), waiting="2240")
        add.assert_not_called()
        submit.assert_not_called()


class Request(unittest.TestCase):
    def connect(self):
        return _connect()

    def error(self, code):
        return urllib.error.HTTPError("url", code, "error", {}, io.BytesIO(b"{}"))

    def ok(self):
        response = mock.MagicMock()
        response.__enter__.return_value.read.return_value = b'{"data": []}'
        return response

    @mock.patch("testflight.time.sleep")
    @mock.patch("testflight.token", return_value="t")
    def test_a_server_error_gets_another_try(self, _token, sleep):
        with mock.patch("urllib.request.urlopen", side_effect=[self.error(500), self.ok()]) as urlopen:
            self.assertEqual(self.connect().request("GET", "/v1/builds"), {"data": []})
        self.assertEqual(urlopen.call_count, 2)
        sleep.assert_called_once_with(testflight.RETRY_WAITS[0])

    @mock.patch("testflight.time.sleep")
    @mock.patch("testflight.token", return_value="t")
    def test_a_client_error_stops_at_once(self, _token, sleep):
        with mock.patch("urllib.request.urlopen", side_effect=[self.error(404)]):
            with self.assertRaises(SystemExit):
                self.connect().request("GET", "/v1/builds")
        sleep.assert_not_called()

    @mock.patch("testflight.time.sleep")
    @mock.patch("testflight.token", return_value="t")
    def test_a_missing_build_gets_a_try_after_each_wait(self, _token, sleep):
        with mock.patch("urllib.request.urlopen", side_effect=[self.error(404), self.error(404), self.ok()]) as urlopen:
            result = self.connect().request("POST", "/v1/betaGroups/g/relationships/builds", not_found_waits=(15, 30, 60))
        self.assertEqual(result, {"data": []})
        self.assertEqual(urlopen.call_count, 3)
        self.assertEqual([c.args[0] for c in sleep.call_args_list], [15, 30])

    @mock.patch("testflight.time.sleep")
    @mock.patch("testflight.token", return_value="t")
    def test_a_missing_build_stops_after_the_last_wait(self, _token, sleep):
        with mock.patch("urllib.request.urlopen", side_effect=[self.error(404)] * 3) as urlopen:
            with self.assertRaises(SystemExit):
                self.connect().request("POST", "/v1/betaGroups/g/relationships/builds", not_found_waits=(15, 30))
        self.assertEqual(urlopen.call_count, 3)
        self.assertEqual(sleep.call_count, 2)

    @mock.patch("testflight.time.sleep")
    @mock.patch("testflight.token", side_effect=["t1", "t2"])
    def test_each_try_has_a_new_token(self, _token, _sleep):
        with mock.patch("urllib.request.urlopen", side_effect=[self.error(404), self.ok()]) as urlopen:
            self.connect().request("GET", "/v1/builds/b1", not_found_waits=(15,))
        headers = [c.args[0].get_header("Authorization") for c in urlopen.call_args_list]
        self.assertEqual(headers, ["Bearer t1", "Bearer t2"])

    @mock.patch("testflight.time.sleep")
    @mock.patch("testflight.token", return_value="t")
    def test_server_errors_stop_after_the_last_try(self, _token, sleep):
        tries = len(testflight.RETRY_WAITS) + 1
        with mock.patch("urllib.request.urlopen", side_effect=[self.error(500)] * tries) as urlopen:
            with self.assertRaises(SystemExit):
                self.connect().request("GET", "/v1/builds")
        self.assertEqual(urlopen.call_count, tries)
        self.assertEqual(sleep.call_count, tries - 1)


if __name__ == "__main__":
    unittest.main()
