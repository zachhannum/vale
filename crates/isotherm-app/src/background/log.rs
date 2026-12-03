//! The log of a background run: one CSV row for each model month and each
//! event, with the state of the app and of the device. Only iOS writes it.

use std::time::{SystemTime, UNIX_EPOCH};

pub const HEADER: &str = "unix_s,kind,step,ms_per_step,app,battery,battery_level,thermal,low_power,memory_mb,engine,grid,task,event";

/// One row of the log.
pub struct Row<'a> {
    /// "month" or "event".
    pub kind: &'a str,
    pub step: u64,
    pub ms_per_step: f64,
    pub engine: &'a str,
    pub grid: usize,
    /// Whether a task runs: "yes" or "no".
    pub task: &'a str,
    pub event: &'a str,
}

/// The state of the app and of the device.
pub struct Status {
    /// "active", "inactive", "background", or "locked".
    pub app: &'static str,
    /// "unplugged", "charging", "full", or "unknown".
    pub battery: &'static str,
    /// From 0 to 1, or -1 if unknown.
    pub battery_level: f32,
    /// "nominal", "fair", "serious", "critical", or "unknown".
    pub thermal: &'static str,
    pub low_power: bool,
    /// The memory that the system still gives the app, in MB.
    pub memory_mb: Option<u64>,
}

/// The text of `row` at the time `unix_s`, with no line end.
pub fn row_text(unix_s: f64, row: &Row, status: &Status) -> String {
    format!(
        "{unix_s:.3},{},{},{:.2},{},{},{:.2},{},{},{},{},{},{},{}",
        row.kind,
        row.step,
        row.ms_per_step,
        status.app,
        status.battery,
        status.battery_level,
        status.thermal,
        status.low_power,
        status.memory_mb.map_or_else(String::new, |m| m.to_string()),
        row.engine,
        row.grid,
        row.task,
        row.event.replace([',', '\n'], ";"),
    )
}

/// The seconds since 1970.
pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// Adds `row` to the log.
#[cfg(target_os = "ios")]
pub fn write(row: Row) {
    use std::io::Write;
    use std::sync::Mutex;
    static FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);
    let line = row_text(now(), &row, &super::ios::status());
    let Ok(mut file) = FILE.lock() else {
        return;
    };
    if file.is_none() {
        let path = super::ios::documents().join("isotherm-background.csv");
        let new = !path.exists();
        *file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
        if let (true, Some(f)) = (new, file.as_mut()) {
            let _ = writeln!(f, "{HEADER}");
        }
    }
    if let Some(f) = file.as_mut() {
        let _ = writeln!(f, "{line}");
    }
}

/// Adds `row` to the log. Only iOS has the log.
#[cfg(not(target_os = "ios"))]
pub fn write(_row: Row) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_has_a_value_for_each_column() {
        let row = Row {
            kind: "event",
            step: 30,
            ms_per_step: 81.25,
            engine: "gpu",
            grid: 64,
            task: "yes",
            event: "expired, run paused",
        };
        let status = Status {
            app: "background",
            battery: "unplugged",
            battery_level: 0.5,
            thermal: "fair",
            low_power: false,
            memory_mb: Some(2048),
        };
        let text = row_text(1.5, &row, &status);
        assert_eq!(
            text,
            "1.500,event,30,81.25,background,unplugged,0.50,fair,false,2048,gpu,64,yes,expired; run paused"
        );
        assert_eq!(text.split(',').count(), HEADER.split(',').count());
    }
}
