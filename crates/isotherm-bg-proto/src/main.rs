use std::sync::atomic::AtomicBool;

use isotherm_bg_proto::runner;
use isotherm_bg_proto::workload::{Engine, Job};

const USAGE: &str = "\
isotherm-bg-proto [--engine gpu|cpu] [--grid N] [--steps N]

  With no options, it opens the window. With an option, it runs the steps
  with no window, logs them to target/bg-proto/bg-proto.csv, and prints the
  mean time of a step.";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_none() {
        isotherm_bg_proto::run()?;
        return Ok(());
    }
    let mut job = Job {
        engine: Engine::Gpu,
        grid: 64,
        steps: 36,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value\n\n{USAGE}"));
        match arg.as_str() {
            "--engine" => {
                job.engine = match value()?.as_str() {
                    "cpu" => Engine::Cpu,
                    _ => Engine::Gpu,
                }
            }
            "--grid" => job.grid = value()?.parse()?,
            "--steps" => job.steps = value()?.parse()?,
            _ => return Err(USAGE.into()),
        }
    }
    let mut total = 0.0;
    let mut start = None;
    let run = runner::next_run();
    let outcome = runner::execute(run, "foreground", job, &AtomicBool::new(false), |_| {
        let now = std::time::Instant::now();
        // The first step warms the caches, so the mean starts after it.
        if let Some(start) = start {
            total = now.duration_since(start).as_secs_f64();
        } else {
            start = Some(now);
        }
    });
    let timed = job.steps.saturating_sub(1).max(1) as f64;
    println!("{outcome:?}: {:.1} ms per step", total * 1000.0 / timed);
    Ok(())
}
