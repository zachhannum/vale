import unittest

import fixtures

FORMAT_1 = "crates/vale-store/tests/fixtures/format-1.gpkg"


class Fixtures(unittest.TestCase):
    def test_a_new_fixture_passes(self):
        self.assertEqual(fixtures.changed_fixtures([f"A\t{FORMAT_1}"]), [])

    def test_a_changed_fixture_fails(self):
        self.assertEqual(fixtures.changed_fixtures([f"M\t{FORMAT_1}"]), [FORMAT_1])

    def test_a_removed_fixture_fails(self):
        self.assertEqual(fixtures.changed_fixtures([f"D\t{FORMAT_1}"]), [FORMAT_1])

    def test_a_new_type_of_file_fails(self):
        self.assertEqual(fixtures.changed_fixtures([f"T\t{FORMAT_1}"]), [FORMAT_1])

    def test_another_file_passes(self):
        self.assertEqual(fixtures.changed_fixtures(["M\tcrates/vale-store/src/gpkg.rs"]), [])


if __name__ == "__main__":
    unittest.main()
