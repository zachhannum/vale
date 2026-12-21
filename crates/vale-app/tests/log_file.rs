//! The log file of the app gets the log, the panics, and the exit.
//!
//! The logger, the panic hook, and the exit handler are global, so the test
//! runs them in a child process: this test binary again, with `CHILD` set.

use std::path::Path;
use std::process::Command;

use vale_app::log_file;

const CHILD: &str = "VALE_LOG_FILE_CHILD";

fn child(path: &Path) {
    log_file::install(path).unwrap();
    assert_eq!(log_file::path().as_deref(), Some(path));
    log::warn!("a warning");
    log::info!("an info");
    let _ = std::panic::catch_unwind(|| panic!("a panic"));
    log_file::write("last line");
}

#[test]
fn the_log_gets_the_warnings_the_panics_and_the_exit() {
    if let Some(path) = std::env::var_os(CHILD) {
        child(Path::new(&path));
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(log_file::FILE_NAME);
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "the_log_gets_the_warnings_the_panics_and_the_exit",
        ])
        .env(CHILD, &path)
        .status()
        .unwrap();
    assert!(status.success());

    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let info = vale_app::build_info::BuildInfo::current();
    let start = format!(
        "start, {}, {}, {}",
        info.line(),
        vale_app::build_info::platform(),
        vale_app::build_info::device()
    );
    assert!(lines[0].ends_with(&start), "{text}");
    assert!(text.contains("WARN log_file: a warning"), "{text}");
    assert!(!text.contains("an info"), "{text}");
    let panic = lines
        .iter()
        .find(|l| l.contains("panic in thread"))
        .unwrap();
    assert!(panic.contains("a panic"), "{panic}");
    assert!(panic.contains("tests/log_file.rs:"), "{panic}");
    let last = lines.iter().position(|l| l.ends_with("last line")).unwrap();
    assert!(
        lines[last + 1..].iter().any(|l| l.ends_with(" exit")),
        "{text}"
    );
}

const DESKTOP_CHILD: &str = "VALE_LOG_FILE_DESKTOP_CHILD";

#[test]
fn the_desktop_log_is_in_the_folder_of_the_projects() {
    if std::env::var_os(DESKTOP_CHILD).is_some() {
        let path = log_file::install_desktop().unwrap();
        log_file::write("desktop line");
        println!("path={}", path.display());
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "the_desktop_log_is_in_the_folder_of_the_projects",
            "--nocapture",
        ])
        .env(DESKTOP_CHILD, "1")
        .env("HOME", dir.path())
        .env("XDG_DATA_HOME", dir.path())
        .env("APPDATA", dir.path())
        .output()
        .unwrap();
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).unwrap();
    let path = stdout
        .lines()
        .find_map(|l| l.strip_prefix("path="))
        .unwrap();
    let path = Path::new(path);
    assert!(path.starts_with(dir.path()), "{}", path.display());
    assert_eq!(path.file_name().unwrap(), log_file::FILE_NAME);
    let text = std::fs::read_to_string(path).unwrap();
    assert!(
        text.lines().next().unwrap().contains("start, Vale "),
        "{text}"
    );
    assert!(text.contains("desktop line"), "{text}");
}
