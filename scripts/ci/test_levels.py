import unittest

import levels


class Levels(unittest.TestCase):
    def test_a_crate(self):
        self.assertEqual(levels.level(["crates/vale-labeler/src/lib.rs"]), "full")

    def test_the_workspace_files_are_a_smoke_test(self):
        self.assertEqual(levels.level(["Cargo.lock", "vendor/winit/src/lib.rs"]), "smoke")

    def test_full_wins_over_smoke(self):
        self.assertEqual(levels.level(["Cargo.lock", "crates/vale-app/src/main.rs"]), "full")

    def test_the_documents_run_nothing(self):
        files = ["README.md", "CLAUDE.md", "docs/DESIGN.md", "crates/vale-store/README.md", "scripts/app-ipad.sh"]
        self.assertEqual(levels.level(files), "none")

    def test_the_docs_site_runs_nothing(self):
        files = ["site/package.json", "site/src/pages/index.astro", "site/src/content/docs/start/install.mdx"]
        self.assertEqual(levels.level(files), "none")

    def test_a_document_that_a_test_reads(self):
        self.assertEqual(levels.level(["docs/EXPRESSIONS.md"]), "full")

    def test_ci_runs_all(self):
        for path in (".github/workflows/ci.yml", "scripts/ci/levels.py", "scripts/testflight/testflight.py"):
            self.assertEqual(levels.level([path]), "full", path)

    def test_another_file_is_part_of_vale(self):
        self.assertEqual(levels.level(["data/natural-earth/110m/ne_110m_land.geojson"]), "full")


if __name__ == "__main__":
    unittest.main()
