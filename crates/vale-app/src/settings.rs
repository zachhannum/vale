//! The settings of the app on this computer. They are a text file in the
//! folder of the state, with one key and its value on each line. The app
//! reads them before it opens the window.
//!
//! A graphics backend that the user chose can stop the app at the start.
//! Before the app starts the GPU with such a backend, it writes a marker
//! file, and it removes the file after the first frame. If the file is there
//! at a start, the app goes back to the automatic backend.

use std::io::Write;
use std::path::{Path, PathBuf};

use eframe::egui_wgpu::wgpu::Backends;
use vale_shell::resume::Lines;

use crate::globe::preview::RockLook;

const SETTINGS_FILE: &str = "settings.txt";
/// The marker file. It holds the key of the backend.
const MARKER_FILE: &str = "gpu-start.txt";
const BACKEND_KEY: &str = "graphics-backend";
const ROCK_OPACITY_KEY: &str = "rock-overlay-opacity";
const ROCK_PLAIN_KEY: &str = "rock-overlay-plain";
/// The value of a feature that is on.
const ON: &str = "on";

/// The graphics backend that the user chose.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum GraphicsBackend {
    /// DirectX 12, or OpenGL if the computer has no DirectX 12 adapter.
    #[default]
    Automatic,
    Dx12,
    Vulkan,
    OpenGl,
}

impl GraphicsBackend {
    pub const ALL: [GraphicsBackend; 4] = [
        GraphicsBackend::Automatic,
        GraphicsBackend::Dx12,
        GraphicsBackend::Vulkan,
        GraphicsBackend::OpenGl,
    ];

    pub fn name(self) -> &'static str {
        match self {
            GraphicsBackend::Automatic => "Automatic",
            GraphicsBackend::Dx12 => "DirectX 12",
            GraphicsBackend::Vulkan => "Vulkan",
            GraphicsBackend::OpenGl => "OpenGL",
        }
    }

    /// The backends of wgpu on Windows.
    pub fn backends(self) -> Backends {
        match self {
            GraphicsBackend::Automatic => Backends::DX12 | Backends::GL,
            GraphicsBackend::Dx12 => Backends::DX12,
            GraphicsBackend::Vulkan => Backends::VULKAN,
            GraphicsBackend::OpenGl => Backends::GL,
        }
    }

    /// The value in the files.
    fn key(self) -> &'static str {
        match self {
            GraphicsBackend::Automatic => "automatic",
            GraphicsBackend::Dx12 => "dx12",
            GraphicsBackend::Vulkan => "vulkan",
            GraphicsBackend::OpenGl => "opengl",
        }
    }

    fn from_key(key: &str) -> Option<GraphicsBackend> {
        let mut all = GraphicsBackend::ALL.into_iter();
        all.find(|b| b.key() == key.trim())
    }
}

/// A feature that is not complete. It is off until the user turns it on, and
/// it hides only controls. A project keeps the data of a feature that is off.
#[derive(Copy, Clone, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Feature {
    /// The rock layers under the ground.
    RockLayers,
}

impl Feature {
    pub const ALL: [Feature; 1] = [Feature::RockLayers];

    pub fn name(self) -> &'static str {
        match self {
            Feature::RockLayers => "Rock layers",
        }
    }

    /// The key in the settings file.
    fn key(self) -> &'static str {
        match self {
            Feature::RockLayers => "feature-rock-layers",
        }
    }
}

/// The settings, and the state of the start with them.
#[derive(Debug, Default)]
pub struct Settings {
    /// The folder of the files. With no folder, the settings are only in
    /// the memory.
    dir: Option<PathBuf>,
    backend: GraphicsBackend,
    /// The features that the user turned on.
    features: Vec<Feature>,
    /// The look of the rock overlay. `save_rock_look` saves it.
    pub rock_look: RockLook,
    /// The look of the rock overlay in the file.
    saved_look: RockLook,
    /// The features of `--feature`. They are on in this run only.
    pub forced: Vec<Feature>,
    /// The backend of this run.
    started: GraphicsBackend,
    /// The backend that stopped the last start.
    failed: Option<GraphicsBackend>,
    /// The marker file is there until the first frame is complete.
    marker: bool,
    /// The number of the first frame.
    first_frame: Option<u64>,
    /// True: the computer has more than one backend to choose from.
    pub has_choice: bool,
    /// True: `WGPU_BACKEND` names the backend.
    pub overridden: bool,
}

impl Settings {
    /// Reads the settings of a folder. A file that is absent or damaged
    /// gives the default settings.
    pub fn open(dir: Option<PathBuf>) -> Settings {
        let text = dir.as_ref().and_then(|d| read(d, SETTINGS_FILE));
        let value = |key: &str| Lines::new(text.as_ref()?).value(key).map(str::to_owned);
        let backend = value(BACKEND_KEY).and_then(|key| GraphicsBackend::from_key(&key));
        let backend = backend.unwrap_or_default();
        let on = |f: &Feature| value(f.key()).is_some_and(|v| v.trim() == ON);
        let mut look = RockLook::default();
        let opacity = value(ROCK_OPACITY_KEY).and_then(|v| v.trim().parse::<f32>().ok());
        if let Some(opacity) = opacity.filter(|v| v.is_finite()) {
            look.opacity = opacity.clamp(RockLook::LEAST, 1.0);
        }
        look.plain = value(ROCK_PLAIN_KEY).is_some_and(|v| v.trim() == ON);
        Settings {
            dir,
            rock_look: look,
            saved_look: look,
            backend,
            features: Feature::ALL.into_iter().filter(on).collect(),
            started: backend,
            ..Settings::default()
        }
    }

    /// Reads the settings, and gets them ready for the start of the GPU.
    /// `has_choice`: the user can choose the backend on this platform.
    /// `overridden`: `WGPU_BACKEND` names the backend.
    pub fn start(dir: Option<PathBuf>, has_choice: bool, overridden: bool) -> Settings {
        let mut settings = Settings::open(dir);
        settings.has_choice = has_choice;
        settings.overridden = overridden;
        // Such a start does not use the chosen backend, so it gives no
        // result for the marker.
        if !has_choice || overridden {
            return settings;
        }
        let marker = settings.dir.as_ref().map(|d| d.join(MARKER_FILE));
        let Some(marker) = marker else {
            return settings;
        };
        if marker.exists() {
            settings.marker = true;
            let failed = std::fs::read_to_string(&marker).ok();
            let failed = failed.and_then(|key| GraphicsBackend::from_key(&key));
            let failed = failed.unwrap_or(settings.backend);
            settings.failed = Some(failed).filter(|b| *b != GraphicsBackend::Automatic);
            settings.backend = GraphicsBackend::Automatic;
            settings.started = GraphicsBackend::Automatic;
            crate::log_file::write(&format!(
                "graphics: the start with {} did not reach the first frame",
                failed.name()
            ));
            note_error(settings.save());
        } else if settings.backend != GraphicsBackend::Automatic {
            let written = write_marker(&marker, settings.backend);
            settings.marker = written.is_ok();
            note_error(written);
        }
        settings
    }

    /// The backend of the next start.
    pub fn backend(&self) -> GraphicsBackend {
        self.backend
    }

    /// The backend of this run.
    pub fn started(&self) -> GraphicsBackend {
        self.started
    }

    /// The backend that stopped the last start. This run uses the automatic
    /// backend in its place.
    pub fn failed(&self) -> Option<GraphicsBackend> {
        self.failed
    }

    /// True: the backend changes at the next start of the app.
    pub fn needs_restart(&self) -> bool {
        self.backend != self.started && !self.overridden
    }

    /// Chooses the backend of the next start, and saves the settings.
    pub fn set_backend(&mut self, backend: GraphicsBackend) -> std::io::Result<()> {
        self.backend = backend;
        self.failed = None;
        self.save()
    }

    /// True: the app shows the controls of the feature.
    pub fn feature(&self, feature: Feature) -> bool {
        self.features.contains(&feature) || self.forced.contains(&feature)
    }

    /// Turns a feature on or off, and saves the settings.
    pub fn set_feature(&mut self, feature: Feature, on: bool) -> std::io::Result<()> {
        self.features.retain(|f| *f != feature);
        self.forced.retain(|f| *f != feature);
        if on {
            self.features.push(feature);
        }
        self.save()
    }

    /// Saves the settings if the look of the rock overlay changed.
    pub fn save_rock_look(&mut self) {
        if self.rock_look != self.saved_look {
            self.saved_look = self.rock_look;
            note_error(self.save());
        }
    }

    /// Call this in each frame, with the number of the frame. The second
    /// frame removes the marker, because the first frame is then complete.
    /// Returns true if the marker waits for one more frame.
    pub fn frame(&mut self, number: u64) -> bool {
        if !self.marker {
            return false;
        }
        if number <= *self.first_frame.get_or_insert(number) {
            return true;
        }
        self.marker = false;
        if let Some(dir) = &self.dir {
            note_error(std::fs::remove_file(dir.join(MARKER_FILE)));
        }
        false
    }

    fn save(&self) -> std::io::Result<()> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        std::fs::create_dir_all(dir)?;
        let partial = dir.join(format!("{SETTINGS_FILE}.partial"));
        let mut text = format!("{BACKEND_KEY} {}\n", self.backend.key());
        for feature in &self.features {
            text += &format!("{} {ON}\n", feature.key());
        }
        if self.saved_look != RockLook::default() {
            text += &format!("{ROCK_OPACITY_KEY} {}\n", self.saved_look.opacity);
            if self.saved_look.plain {
                text += &format!("{ROCK_PLAIN_KEY} {ON}\n");
            }
        }
        std::fs::write(&partial, text)?;
        std::fs::rename(partial, dir.join(SETTINGS_FILE))
    }
}

fn read(dir: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(name)).ok()
}

/// Writes the marker to the disk, so that it stays after a stop of the
/// system.
fn write_marker(path: &Path, backend: GraphicsBackend) -> std::io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    file.write_all(backend.key().as_bytes())?;
    file.sync_all()
}

fn note_error(result: std::io::Result<()>) {
    if let Err(e) = result {
        crate::log_file::write(&format!("settings: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(dir: &Path) -> Settings {
        Settings::start(Some(dir.to_path_buf()), true, false)
    }

    /// A folder whose settings have the backend Vulkan.
    fn vulkan() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = start(dir.path());
        settings.set_backend(GraphicsBackend::Vulkan).unwrap();
        dir
    }

    #[test]
    fn the_settings_stay_in_the_folder() {
        for backend in GraphicsBackend::ALL {
            let dir = tempfile::tempdir().unwrap();
            let mut settings = start(dir.path());
            settings.set_backend(backend).unwrap();
            assert_eq!(settings.started(), GraphicsBackend::Automatic);
            let restart = backend != GraphicsBackend::Automatic;
            assert_eq!(settings.needs_restart(), restart);

            let again = start(dir.path());
            assert_eq!((again.backend(), again.started()), (backend, backend));
            assert!(!again.needs_restart());
        }
    }

    #[test]
    fn a_feature_is_off_until_the_user_turns_it_on() {
        let dir = tempfile::tempdir().unwrap();
        let rock = Feature::RockLayers;
        let mut settings = start(dir.path());
        assert!(!settings.feature(rock));
        settings.set_feature(rock, true).unwrap();
        settings.set_backend(GraphicsBackend::OpenGl).unwrap();
        let mut again = start(dir.path());
        assert!(again.feature(rock));
        assert_eq!(again.backend(), GraphicsBackend::OpenGl);
        again.set_feature(rock, false).unwrap();
        assert!(!start(dir.path()).feature(rock));
    }

    #[test]
    fn the_look_of_the_rock_overlay_stays_in_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = start(dir.path());
        assert_eq!(settings.rock_look, RockLook::default());
        let look = RockLook {
            opacity: 1.0,
            plain: true,
        };
        settings.rock_look = look;
        settings.save_rock_look();
        settings.set_backend(GraphicsBackend::OpenGl).unwrap();
        assert_eq!(start(dir.path()).rock_look, look);
        for (text, opacity) in [
            ("9", 1.0),
            ("-1", RockLook::LEAST),
            ("NaN", RockLook::OPACITY),
        ] {
            let text = format!("{ROCK_OPACITY_KEY} {text}\n");
            std::fs::write(dir.path().join(SETTINGS_FILE), text).unwrap();
            assert_eq!(start(dir.path()).rock_look.opacity, opacity);
        }
    }

    #[test]
    fn a_feature_of_the_command_line_does_not_go_to_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let rock = Feature::RockLayers;
        let mut settings = start(dir.path());
        settings.forced = vec![rock];
        assert!(settings.feature(rock));
        settings.set_backend(GraphicsBackend::OpenGl).unwrap();
        assert!(!start(dir.path()).feature(rock));
    }

    #[test]
    fn a_missing_or_damaged_file_gives_the_default_settings() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(start(dir.path()).backend(), GraphicsBackend::Automatic);
        let damaged: [&[u8]; 4] = [
            b"",
            b"graphics-backend",
            b"graphics-backend x",
            b"\xff\xfe\0",
        ];
        for bytes in damaged {
            std::fs::write(dir.path().join(SETTINGS_FILE), bytes).unwrap();
            assert_eq!(start(dir.path()).backend(), GraphicsBackend::Automatic);
        }
    }

    #[test]
    fn a_start_that_reaches_the_first_frame_keeps_the_backend() {
        let dir = vulkan();
        for _ in 0..2 {
            let mut settings = start(dir.path());
            assert_eq!(settings.started(), GraphicsBackend::Vulkan);
            assert_eq!(settings.failed(), None);
            // One frame can have more than one pass.
            assert!(settings.frame(0) && settings.frame(0));
            assert!(dir.path().join(MARKER_FILE).exists());
            assert!(!settings.frame(1));
            assert!(!dir.path().join(MARKER_FILE).exists());
        }
    }

    #[test]
    fn a_start_that_stops_before_the_first_frame_goes_back_to_automatic() {
        let dir = vulkan();
        drop(start(dir.path()));
        // The marker stays until a start shows its first frame.
        for _ in 0..2 {
            let settings = start(dir.path());
            assert_eq!(settings.started(), GraphicsBackend::Automatic);
            assert_eq!(settings.backend(), GraphicsBackend::Automatic);
            assert_eq!(settings.failed(), Some(GraphicsBackend::Vulkan));
        }
        let mut settings = start(dir.path());
        settings.frame(0);
        settings.frame(1);
        let settings = start(dir.path());
        assert_eq!(settings.failed(), None);
        assert_eq!(settings.started(), GraphicsBackend::Automatic);
    }

    #[test]
    fn a_start_that_does_not_use_the_setting_leaves_the_marker() {
        let dir = vulkan();
        for (has_choice, overridden) in [(true, true), (false, false)] {
            let path = Some(dir.path().to_path_buf());
            let mut settings = Settings::start(path, has_choice, overridden);
            assert!(!settings.frame(0));
            assert!(!dir.path().join(MARKER_FILE).exists());
        }
        drop(start(dir.path()));
        let path = Some(dir.path().to_path_buf());
        let mut settings = Settings::start(path, true, true);
        assert_eq!(settings.failed(), None);
        settings.frame(0);
        settings.frame(1);
        assert!(dir.path().join(MARKER_FILE).exists());
        assert_eq!(settings.backend(), GraphicsBackend::Vulkan);
    }
}
