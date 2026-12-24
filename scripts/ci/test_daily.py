import tempfile
import unittest
from pathlib import Path
from unittest import mock

import daily


class State(unittest.TestCase):
    def test_the_notes_keep_the_state(self):
        state = {"desktop": "abc1234def", "ios_build": "2301", "ios_posted": "fed4321cba", "ios_posted_build": "2290"}
        self.assertEqual(daily.read_state(daily.render(state, "https://testflight.apple.com/join/x")), state)

    def test_the_notes_warn_and_name_the_builds(self):
        state = {"desktop": "abc1234def", "ios_posted": "fed4321cba", "ios_posted_build": "2290"}
        notes = daily.render(state, "https://testflight.apple.com/join/x")
        self.assertTrue(notes.startswith(daily.WARNING))
        self.assertIn("Desktop: commit abc1234.", notes)
        self.assertIn("iPad and iPhone: TestFlight build 2290 of commit fed4321, at https://testflight.apple.com/join/x.", notes)

    def test_no_marker_is_no_state(self):
        self.assertEqual(daily.read_state(None), {})
        self.assertEqual(daily.read_state("Notes"), {})


class Record(unittest.TestCase):
    ARGS = mock.Mock(bundle_id="dev.vale.app", sha="abc1234def", version="0.2.0", build="2301")

    @mock.patch.dict("os.environ", {"ASC_KEY_PATH": "k", "ASC_KEY_ID": "i", "ASC_ISSUER_ID": "s"})
    def test_records_the_build_of_the_commit(self):
        with (
            mock.patch("daily.ensure_release", return_value=daily.render({"desktop": "abc1234def"})),
            mock.patch("daily.testflight.app_id", return_value="app"),
            mock.patch("daily.testflight.find_build", return_value={"id": "b1"}) as find,
            mock.patch("daily.save") as save,
        ):
            daily.ios_record(self.ARGS)
        find.assert_called_once_with(mock.ANY, "app", "0.2.0", "2301")
        state = save.call_args[0][0]
        self.assertEqual(state["ios_build"], "2301")
        self.assertEqual(state["ios_build_id"], "b1")
        self.assertEqual(state["ios_commit"], "abc1234def")
        self.assertEqual(state["desktop"], "abc1234def")

    def test_the_same_build_changes_nothing(self):
        notes = daily.render({"ios_build": "2301", "ios_build_id": "b1", "ios_commit": "abc1234def"})
        with mock.patch("daily.ensure_release", return_value=notes), mock.patch("daily.save") as save:
            daily.ios_record(self.ARGS)
        save.assert_not_called()


class IosNotes(unittest.TestCase):
    def test_lists_the_changes_since_the_last_posted_build(self):
        body = daily.render({"ios_posted": "old", "ios_posted_build": "2290"})
        with (
            mock.patch("daily.release_body", return_value=body),
            mock.patch("daily.subjects", return_value=["Add a brush (#2)"]) as subjects,
            mock.patch("sys.stdout") as out,
        ):
            daily.ios_notes(mock.Mock(sha="abc1234def"))
        subjects.assert_called_once_with("old", "abc1234def")
        out.write.assert_called_once_with("Changes since the last daily build:\n\n- Add a brush (#2)")


class Android(unittest.TestCase):
    @mock.patch.dict("os.environ", {"GH_REPO": "o/vale"})
    def test_puts_the_apk_in_the_dailies_and_posts_it(self):
        with tempfile.TemporaryDirectory() as folder:
            (Path(folder) / daily.ANDROID_FILE).write_bytes(b"apk")
            args = mock.Mock(sha="abc1234def", dir=folder)
            with (
                mock.patch("daily.ensure_release", return_value=daily.render({"desktop": "abc1234def"})),
                mock.patch("daily.release_body", return_value=daily.render({"desktop": "abc1234def"})),
                mock.patch("daily.dated_tag", return_value="daily-2026-12-23-abc1234"),
                mock.patch("daily.run") as run,
                mock.patch("daily.save") as save,
                mock.patch("daily.post") as post,
            ):
                daily.android(args)
        self.assertEqual(run.call_args[0][:3], ("gh", "release", "upload"))
        self.assertEqual(save.call_args[0][0]["android"], "abc1234def")
        self.assertEqual(post.call_args[0][0], "daily-android")
        self.assertTrue(post.call_args[0][3].endswith("/o/vale/releases/download/daily-2026-12-23-abc1234/Vale-android.apk"))

    def test_a_missing_apk_stops(self):
        with tempfile.TemporaryDirectory() as folder, self.assertRaises(SystemExit):
            daily.android(mock.Mock(sha="abc", dir=folder))

    def test_the_notes_name_the_android_build(self):
        notes = daily.render({"android": "abc1234def"})
        self.assertIn("Android: commit abc1234, in Vale-android.apk.", notes)


class Dated(unittest.TestCase):
    TAG = "daily-2026-12-23-abc1234"

    def _archive(self, state, exists):
        result = mock.Mock(returncode=0 if exists else 1)
        with (
            mock.patch("daily.dated_tag", return_value=self.TAG),
            mock.patch("daily.subjects", return_value=["Add a brush (#2)"]) as subjects,
            mock.patch("daily.run", return_value=result) as run,
        ):
            self.assertEqual(daily.archive(state, "abc1234def", ["a.dmg"]), self.TAG)
        self.assertEqual(state["archived"], "abc1234def")
        self.calls = [c.args for c in run.call_args_list]
        return run.call_args[0], subjects

    def test_the_tag_has_the_utc_date_of_the_commit(self):
        with mock.patch("daily.run", return_value=mock.Mock(stdout="1798070399\n")):
            self.assertEqual(daily.dated_tag("abc1234def"), "daily-2026-12-23-abc1234")

    def test_a_new_commit_makes_a_pre_release_with_its_changes(self):
        call, subjects = self._archive({"archived": "old", "desktop": "older"}, exists=False)
        self.assertEqual(call[:5], ("gh", "release", "create", self.TAG, "a.dmg"))
        self.assertIn("--prerelease", call)
        self.assertNotIn("--target", call)
        self.assertIn(f"ref=refs/tags/{self.TAG}", self.calls[-2])
        self.assertIn("sha=abc1234def", self.calls[-2])
        self.assertIn("Daily 2026-12-23 (abc1234)", call)
        self.assertIn("- Add a brush (#2)", call[-1])
        subjects.assert_called_once_with("old", "abc1234def")

    def test_the_second_job_adds_its_files(self):
        call, _ = self._archive({}, exists=True)
        self.assertEqual(call, ("gh", "release", "upload", self.TAG, "a.dmg", "--clobber"))

    @mock.patch.dict("os.environ", {"GH_REPO": "o/vale"})
    def test_the_desktop_post_links_to_the_dated_pre_release(self):
        with tempfile.TemporaryDirectory() as folder:
            for file in daily.FILES:
                (Path(folder) / file).write_bytes(b"x")
            with (
                mock.patch("daily.ensure_release", return_value=daily.render({})),
                mock.patch("daily.dated_tag", return_value=self.TAG),
                mock.patch("daily.run"),
                mock.patch("daily.save") as save,
                mock.patch("daily.post") as post,
            ):
                daily.desktop(mock.Mock(sha="abc1234def", dir=folder))
        self.assertTrue(post.call_args[0][3].endswith(f"/o/vale/releases/tag/{self.TAG}"))
        self.assertEqual(save.call_args[0][0]["archived"], "abc1234def")


class Outdated(unittest.TestCase):
    def test_a_new_commit_needs_both_parts(self):
        self.assertEqual(daily.outdated({}, "abc"), {"desktop": True, "ios": True, "android": True})

    def test_a_failed_ios_part_is_built_again(self):
        self.assertEqual(
            daily.outdated({"desktop": "abc", "android": "abc"}, "abc"), {"desktop": False, "ios": True, "android": False}
        )

    def test_a_recorded_android_build_is_up_to_date(self):
        self.assertFalse(daily.outdated({"android": "abc"}, "abc")["android"])

    def test_a_recorded_or_posted_ios_build_is_up_to_date(self):
        self.assertFalse(daily.outdated({"desktop": "abc", "ios_commit": "abc"}, "abc")["ios"])
        self.assertFalse(daily.outdated({"desktop": "abc", "ios_posted": "abc"}, "abc")["ios"])


class Changes(unittest.TestCase):
    def test_lists_the_subjects(self):
        self.assertEqual(daily.changes(["Add a brush (#2)", ""]), "Changes since the last daily build:\n\n- Add a brush (#2)")

    def test_no_subjects_is_empty(self):
        self.assertEqual(daily.changes([]), "")


def _build(number, state, uploaded, text="", expired=False):
    """Returns a build of a page of `GET /v1/builds`, and the items that the page includes for it."""
    build = {
        "id": f"b{number}",
        "attributes": {"version": number, "uploadedDate": uploaded, "expired": expired},
        "relationships": {
            "buildBetaDetail": {"data": {"type": "buildBetaDetails", "id": f"d{number}"}},
            "betaBuildLocalizations": {"data": [{"type": "betaBuildLocalizations", "id": f"l{number}"}]},
        },
    }
    included = [
        {"type": "buildBetaDetails", "id": f"d{number}", "attributes": {"externalBuildState": state}},
        {"type": "betaBuildLocalizations", "id": f"l{number}", "attributes": {"locale": "en-US", "whatsNew": text}},
    ]
    return build, included


def _page(*builds):
    return {"data": [b for b, _ in builds], "included": [i for _, items in builds for i in items]}


class Approved(unittest.TestCase):
    def test_lists_the_approved_builds_oldest_first(self):
        page = _page(
            _build("2252", "IN_BETA_TESTING", "2026-12-18T16:00:00Z", daily.testflight.daily_text("c299429")),
            _build("2233", "BETA_APPROVED", "2026-12-17T19:00:00Z", daily.testflight.daily_text("056ed48")),
        )
        self.assertEqual(daily.approved(page, set()), [("2233", "056ed48"), ("2252", "c299429")])

    def test_finds_the_commit_of_a_text_with_changes(self):
        text = daily.testflight.daily_text("c299429", "Changes since the last daily build:\n\n- Fix commit abcdef0 (#5)")
        page = _page(_build("2252", "BETA_APPROVED", "2026-12-18T16:00:00Z", text))
        self.assertEqual(daily.approved(page, set()), [("2252", "c299429")])

    def test_skips_a_posted_build(self):
        page = _page(_build("2233", "BETA_APPROVED", "2026-12-17T19:00:00Z", daily.testflight.daily_text("056ed48")))
        self.assertEqual(daily.approved(page, {"2233"}), [])

    def test_skips_a_build_that_is_not_approved_or_expired(self):
        page = _page(
            _build("2240", "WAITING_FOR_BETA_REVIEW", "2026-12-18T10:00:00Z", daily.testflight.daily_text("abc1234")),
            _build("2241", "BETA_REJECTED", "2026-12-18T11:00:00Z", daily.testflight.daily_text("abc1235")),
            _build("2242", "BETA_APPROVED", "2026-12-18T12:00:00Z", daily.testflight.daily_text("abc1236"), expired=True),
        )
        self.assertEqual(daily.approved(page, set()), [])

    def test_a_build_with_no_commit_has_an_empty_commit(self):
        page = _page(_build("2233", "BETA_APPROVED", "2026-12-17T19:00:00Z", "A build from Xcode."))
        self.assertEqual(daily.approved(page, set()), [("2233", "")])


@mock.patch.dict(
    "os.environ",
    {"ASC_KEY_PATH": "k", "ASC_KEY_ID": "i", "ASC_ISSUER_ID": "s", "DAILY_GROUP": "Dailies", "DAILY_LINK": "https://l"},
)
class Announce(unittest.TestCase):
    ARGS = mock.Mock(bundle_id="dev.vale.app")
    PAGE = _page(
        _build("2252", "IN_BETA_TESTING", "2026-12-18T16:00:00Z", daily.testflight.daily_text("c299429")),
        _build("2233", "BETA_APPROVED", "2026-12-17T19:00:00Z", daily.testflight.daily_text("056ed48")),
    )

    def _announce(self, notes, on_post=None):
        """Runs `ios-announce` with the notes of the dailies, and returns the posts and the saved states."""
        bodies = [notes]

        def save(state, _link=""):
            bodies.append(daily.render(state))

        connect = mock.Mock()
        connect.request.return_value = self.PAGE
        with (
            mock.patch("daily.release_body", side_effect=lambda: bodies[-1]),
            mock.patch("daily.save", side_effect=save),
            mock.patch("daily.post", side_effect=lambda *_: on_post and on_post(bodies)) as post,
            mock.patch("daily.subjects", return_value=[]),
            mock.patch("daily.full_commit", side_effect=lambda c: c),
            mock.patch("daily.testflight.Connect", return_value=connect),
            mock.patch("daily.testflight.app_id", return_value="app"),
            mock.patch("daily.testflight.find_external_group", return_value={"id": "g1"}) as group,
        ):
            daily.ios_announce(self.ARGS)
        group.assert_called_once_with(connect, "app", "Dailies")
        self.assertEqual(connect.request.call_args[0][2]["filter[betaGroups]"], "g1")
        return [c.args[1] for c in post.call_args_list], [daily.read_state(b) for b in bodies[1:]]

    def test_posts_each_approved_build_with_no_record(self):
        posts, states = self._announce(daily.render({"desktop": "c299429"}))
        self.assertEqual(posts, ["056ed48", "c299429"])
        self.assertEqual(states[-1]["ios_announced"], ["2233", "2252"])
        self.assertEqual(states[-1]["ios_posted_build"], "2252")

    def test_posts_each_build_one_time(self):
        posts, states = self._announce(daily.render({"ios_announced": ["2233", "2252"]}))
        self.assertEqual(posts, [])
        self.assertEqual(states, [])

    def test_keeps_the_desktop_state_of_another_run(self):
        def desktop_job(bodies):
            # The desktop job of "Dailies" saves a new commit while the post runs.
            bodies.append(daily.render({**daily.read_state(bodies[-1]), "desktop": "new"}))

        _, states = self._announce(daily.render({"desktop": "old"}), desktop_job)
        self.assertEqual(states[-1]["desktop"], "new")
        self.assertEqual(states[-1]["ios_posted_build"], "2252")

if __name__ == "__main__":
    unittest.main()
