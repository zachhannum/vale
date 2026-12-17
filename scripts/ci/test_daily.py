import unittest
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


class Outdated(unittest.TestCase):
    def test_a_new_commit_needs_both_parts(self):
        self.assertEqual(daily.outdated({}, "abc"), {"desktop": True, "ios": True})

    def test_a_failed_ios_part_is_built_again(self):
        self.assertEqual(daily.outdated({"desktop": "abc"}, "abc"), {"desktop": False, "ios": True})

    def test_a_recorded_or_posted_ios_build_is_up_to_date(self):
        self.assertFalse(daily.outdated({"desktop": "abc", "ios_commit": "abc"}, "abc")["ios"])
        self.assertFalse(daily.outdated({"desktop": "abc", "ios_posted": "abc"}, "abc")["ios"])


class Changes(unittest.TestCase):
    def test_lists_the_subjects(self):
        self.assertEqual(daily.changes(["Add a brush (#2)", ""]), "Changes since the last daily build:\n\n- Add a brush (#2)")

    def test_no_subjects_is_empty(self):
        self.assertEqual(daily.changes([]), "")


if __name__ == "__main__":
    unittest.main()
