//! The shell crate is shared by Vale and Isotherm, so it depends on neither app.

/// The shared crates that the shell can use.
const SHARED: [&str; 1] = ["vale-gpu-time"];

#[test]
fn the_crate_depends_on_no_app() {
    let manifest = include_str!("../Cargo.toml");
    for line in manifest.lines().map(str::trim_start) {
        let shared = SHARED
            .iter()
            .any(|name| line.starts_with(&format!("{name}.")));
        assert!(shared || !line.starts_with("vale-"), "{line}");
        assert!(!line.starts_with("isotherm-"), "{line}");
    }
}
