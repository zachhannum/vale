import unittest
from pathlib import Path

import version

MANIFEST = """[workspace]
members = ["crates/*"]

[workspace.package]
edition = "2024"
version = "0.2.3"
license = "MIT OR Apache-2.0"

[workspace.dependencies]
serde = { version = "1.0.0" }
"""


class Version(unittest.TestCase):
    def test_reads_the_workspace_version(self):
        self.assertEqual(version.read(MANIFEST), (0, 2, 3))

    def test_bumps_each_part(self):
        self.assertEqual(version.bump(MANIFEST, "patch")[1], "0.2.4")
        self.assertEqual(version.bump(MANIFEST, "minor")[1], "0.3.0")
        self.assertEqual(version.bump(MANIFEST, "major")[1], "1.0.0")

    def test_changes_only_the_workspace_version(self):
        text, _ = version.bump(MANIFEST, "minor")
        self.assertEqual(text, MANIFEST.replace('version = "0.2.3"', 'version = "0.3.0"'))

    def test_a_manifest_with_no_version_stops(self):
        with self.assertRaises(SystemExit):
            version.read("[workspace.dependencies]\nversion = \"1.0.0\"\n")

    def test_the_workspace_has_a_version(self):
        root = Path(__file__).resolve().parents[2]
        self.assertGreaterEqual(version.read((root / "Cargo.toml").read_text()), (0, 2, 0))


if __name__ == "__main__":
    unittest.main()
