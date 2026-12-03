//! The one screen of the prototype.

use std::sync::atomic::Ordering;

use eframe::egui;

use crate::platform::{self, Continued};
use crate::runner;
use crate::workload::{Engine, Job};

pub struct ProtoApp {
    engine: Engine,
    grid: usize,
    steps: u64,
    pause_on_resign: bool,
    message: String,
    continued: Continued,
    #[cfg(target_os = "macos")]
    activity: Option<platform::activity::Activity>,
}

impl ProtoApp {
    pub fn new(ctx: &egui::Context) -> ProtoApp {
        ctx.set_zoom_factor(1.4);
        // The model GPU comes up in the foreground, before any task.
        let _ = std::thread::Builder::new()
            .name("isotherm-bg-gpu".to_owned())
            .spawn(|| runner::gpu().is_some());
        ProtoApp {
            engine: Engine::Gpu,
            grid: 64,
            steps: 360,
            pause_on_resign: false,
            message: String::new(),
            continued: platform::continued(),
            #[cfg(target_os = "macos")]
            activity: None,
        }
    }

    fn job(&self) -> Job {
        Job {
            engine: self.engine,
            grid: self.grid,
            steps: self.steps,
        }
    }

    fn run_foreground(&mut self) {
        runner::STOP_FOREGROUND.store(false, Ordering::Release);
        let job = self.job();
        let spawned = std::thread::Builder::new()
            .name("isotherm-bg-foreground".to_owned())
            .spawn(move || {
                let run = runner::next_run();
                runner::execute(run, "foreground", job, &runner::STOP_FOREGROUND, |_| {});
            });
        self.message = match spawned {
            Ok(_) => "Started in the foreground.".to_owned(),
            Err(err) => err.to_string(),
        };
    }
}

impl eframe::App for ProtoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(40.0);
                ui.heading("Isotherm background prototype");
                ui.label(match &self.continued {
                    Continued::Missing => "Continued processing task: not in this OS".to_owned(),
                    Continued::Available { gpu } => {
                        format!("Continued processing task: yes. GPU offered: {gpu}")
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Engine");
                    ui.selectable_value(&mut self.engine, Engine::Gpu, "GPU");
                    ui.selectable_value(&mut self.engine, Engine::Cpu, "CPU");
                });
                ui.horizontal(|ui| {
                    ui.label("Grid");
                    for grid in [32, 64, 128] {
                        ui.selectable_value(&mut self.grid, grid, grid.to_string());
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Steps");
                    for (steps, name) in [
                        (36, "36"),
                        (360, "1 year"),
                        (3600, "10 years"),
                        (36_000, "100 years"),
                    ] {
                        ui.selectable_value(&mut self.steps, steps, name);
                    }
                });
                if ui
                    .checkbox(&mut self.pause_on_resign, "Stop foreground run on leaving")
                    .changed()
                {
                    runner::PAUSE_ON_RESIGN.store(self.pause_on_resign, Ordering::Release);
                }
                ui.add_space(12.0);
                let size = egui::vec2(320.0, 44.0);
                if ui
                    .add_sized(size, egui::Button::new("Run in foreground"))
                    .clicked()
                {
                    self.run_foreground();
                }
                if ui
                    .add_sized(size, egui::Button::new("Stop foreground run"))
                    .clicked()
                {
                    runner::STOP_FOREGROUND.store(true, Ordering::Release);
                }
                if ui
                    .add_sized(size, egui::Button::new("Run in background task with GPU"))
                    .clicked()
                {
                    self.message = match platform::submit_continued(self.job(), true) {
                        Ok(run) => format!("Submitted run {run}."),
                        Err(err) => err,
                    };
                }
                if ui
                    .add_sized(size, egui::Button::new("Run in background task, CPU only"))
                    .clicked()
                {
                    self.message = match platform::submit_continued(self.job(), false) {
                        Ok(run) => format!("Submitted run {run}."),
                        Err(err) => err,
                    };
                }
                if ui
                    .add_sized(size, egui::Button::new("Schedule run on power"))
                    .clicked()
                {
                    self.message = match platform::schedule_processing(self.job()) {
                        Ok(()) => "Scheduled.".to_owned(),
                        Err(err) => err,
                    };
                }
                if ui
                    .add_sized(size, egui::Button::new("Allow notifications"))
                    .clicked()
                {
                    platform::request_notifications();
                }
                if ui
                    .add_sized(size, egui::Button::new("Test notification"))
                    .clicked()
                {
                    platform::notify("Test", "A notification from the prototype.");
                }
                #[cfg(target_os = "macos")]
                {
                    let mut hold = self.activity.is_some();
                    if ui
                        .checkbox(&mut hold, "Hold activity (no App Nap)")
                        .changed()
                    {
                        self.activity = hold.then(platform::activity::Activity::begin);
                    }
                }
                ui.add_space(12.0);
                if !self.message.is_empty() {
                    ui.label(&self.message);
                }
                if let Ok(state) = runner::STATE.lock() {
                    ui.label(state.as_str());
                }
                ui.add_space(12.0);
                ui.label(format!("Log: {}", crate::log::path().display()));
                for line in crate::log::tail(16) {
                    ui.monospace(line);
                }
            });
        });
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
    }
}
