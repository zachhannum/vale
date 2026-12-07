import unittest

import levels

GRAPH = {
    "vale-app": {"vale-globe", "vale-store", "eframe"},
    "vale-globe": {"vale-store", "vale-sphere"},
    "vale-store": set(),
    "vale-sphere": set(),
    "vale-labeler": set(),
    "isotherm-app": {"vale-globe", "isotherm-world"},
    "isotherm-world": {"vale-sphere"},
}


def run(*files):
    return levels.levels(files, GRAPH)


class Levels(unittest.TestCase):
    def test_a_vale_crate_that_isotherm_does_not_use(self):
        level, _ = run("crates/vale-labeler/src/lib.rs")
        self.assertEqual(level, {"vale": "full", "isotherm": "none"})

    def test_a_shared_crate_is_a_smoke_test_of_isotherm(self):
        level, tests = run("crates/vale-sphere/src/lib.rs")
        self.assertEqual(level, {"vale": "full", "isotherm": "smoke"})
        self.assertEqual(tests["isotherm"], ["isotherm-world"])

    def test_isotherm_uses_a_crate_through_other_crates(self):
        level, tests = run("crates/vale-store/src/lib.rs")
        self.assertEqual(level, {"vale": "full", "isotherm": "smoke"})
        self.assertEqual(tests["isotherm"], [])

    def test_an_isotherm_crate(self):
        level, _ = run("crates/isotherm-world/src/lib.rs")
        self.assertEqual(level, {"vale": "none", "isotherm": "full"})

    def test_the_workspace_files_are_a_smoke_test_of_both(self):
        level, tests = run("Cargo.lock", "vendor/winit/src/lib.rs")
        self.assertEqual(level, {"vale": "smoke", "isotherm": "smoke"})
        self.assertEqual(tests, {"vale": [], "isotherm": []})

    def test_full_wins_over_smoke(self):
        level, _ = run("Cargo.lock", "crates/isotherm-app/src/main.rs")
        self.assertEqual(level, {"vale": "smoke", "isotherm": "full"})

    def test_the_documents_run_nothing(self):
        level, _ = run("README.md", "CLAUDE.md", "docs/DESIGN.md", "docs/isotherm/SCIENCE.md",
                       "crates/vale-store/README.md", "scripts/isotherm-ipad.sh")
        self.assertEqual(level, {"vale": "none", "isotherm": "none"})

    def test_a_document_that_a_test_reads(self):
        level, _ = run("docs/EXPRESSIONS.md")
        self.assertEqual(level, {"vale": "full", "isotherm": "none"})

    def test_ci_runs_all(self):
        for path in (".github/workflows/ci.yml", "scripts/ci/levels.py", "scripts/testflight/testflight.py"):
            level, _ = run(path)
            self.assertEqual(level, {"vale": "full", "isotherm": "full"}, path)

    def test_another_file_is_part_of_vale(self):
        level, _ = run("data/natural-earth/110m/ne_110m_land.geojson")
        self.assertEqual(level, {"vale": "full", "isotherm": "none"})

    def test_reads_the_targets_of_a_manifest(self):
        manifest = {"dependencies": {"a": "1"}, "target": {"cfg(ios)": {"dependencies": {"b": "1"}}}}
        self.assertEqual(levels.dependencies(manifest), {"a", "b"})

    def test_reads_the_crates_of_the_workspace(self):
        graph = levels.crates()
        self.assertIn("vale-terrain", graph["isotherm-sim"])


if __name__ == "__main__":
    unittest.main()
