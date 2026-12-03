//! The log of the measurements, one CSV row for each step or event. On iOS
//! the file is in the Documents folder, so the Files app shows it.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::platform;

const HEADER: &str =
    "unix_s,run,kind,engine,grid,step,step_ms,app,battery,battery_level,thermal,low_power,event\n";

static FILE: Mutex<Option<File>> = Mutex::new(None);

/// The path of the log.
pub fn path() -> PathBuf {
    platform::documents().join("bg-proto.csv")
}

/// One row of the log.
pub struct Row<'a> {
    pub run: u64,
    /// "foreground", "continued", or "processing".
    pub kind: &'a str,
    pub engine: &'a str,
    pub grid: usize,
    pub step: u64,
    pub step_ms: f64,
    pub event: &'a str,
}

/// Adds `row` to the log, with the time and the state of the device.
pub fn write(row: Row) {
    let status = platform::status();
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let line = format!(
        "{unix:.3},{},{},{},{},{},{:.2},{},{},{:.2},{},{},{}\n",
        row.run,
        row.kind,
        row.engine,
        row.grid,
        row.step,
        row.step_ms,
        status.app,
        status.battery,
        status.battery_level,
        status.thermal,
        status.low_power,
        row.event.replace([',', '\n'], ";"),
    );
    let Ok(mut file) = FILE.lock() else {
        return;
    };
    if file.is_none() {
        let path = path();
        let new = !path.exists();
        *file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
        if let (true, Some(f)) = (new, file.as_mut()) {
            let _ = f.write_all(HEADER.as_bytes());
        }
    }
    if let Some(f) = file.as_mut() {
        let _ = f.write_all(line.as_bytes());
        let _ = f.flush();
    }
}

/// The last `count` lines of the log.
pub fn tail(count: usize) -> Vec<String> {
    let text = std::fs::read_to_string(path()).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let from = lines.len().saturating_sub(count);
    lines[from..].iter().map(|l| (*l).to_owned()).collect()
}
