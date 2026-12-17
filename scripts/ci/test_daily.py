import unittest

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


class Changes(unittest.TestCase):
    def test_lists_the_subjects(self):
        self.assertEqual(daily.changes(["Add a brush (#2)", ""]), "Changes since the last daily build:\n\n- Add a brush (#2)")

    def test_no_subjects_is_empty(self):
        self.assertEqual(daily.changes([]), "")


if __name__ == "__main__":
    unittest.main()
