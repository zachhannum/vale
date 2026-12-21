//! The time of each step of the open of a project file.

use std::fmt;
use std::time::{Duration, Instant};

/// The time of each step of the open of a project file. The editor shows
/// after the read of the project, and the tiles of the raster layers come
/// after that. The read, the decode, and the reduction of the tiles overlap
/// on several threads, and each has the sum of its time on each thread.
/// The last steps have the time from the start of the open.
#[derive(Clone, Debug)]
pub struct OpenTimes {
    pub started: Instant,
    /// The open of the file and the read of the project records.
    pub file: Duration,
    /// The read of the rows of the tiles.
    pub read: Duration,
    /// The decode of the pixels of the tiles.
    pub decode: Duration,
    /// The build of the heightmaps of the pictures, with the reduced
    /// heightmaps.
    pub reduce: Duration,
    /// The time from the start to the end of the read of the tiles.
    pub tiles: Duration,
    /// The time on the UI thread that puts the tiles into the layers.
    pub apply: Duration,
    /// The time from the end of the read of the project to the frame that
    /// takes it.
    pub wait: Duration,
    /// The setup of the globe on the UI thread.
    pub globe: Duration,
    /// The editor shows the globe.
    pub shown: Option<Duration>,
    /// Each raster layer has its tiles.
    pub loaded: Option<Duration>,
    /// Each picture of a raster layer is on the GPU.
    pub uploaded: Option<Duration>,
    /// The rivers of each layer are ready.
    pub rivers: Option<Duration>,
}

impl OpenTimes {
    pub fn new() -> OpenTimes {
        let zero = Duration::ZERO;
        OpenTimes {
            started: Instant::now(),
            file: zero,
            read: zero,
            decode: zero,
            reduce: zero,
            tiles: zero,
            apply: zero,
            wait: zero,
            globe: zero,
            shown: None,
            loaded: None,
            uploaded: None,
            rivers: None,
        }
    }

    /// `true`: each step has its time.
    pub fn done(&self) -> bool {
        let last = [self.shown, self.loaded, self.uploaded, self.rivers];
        last.iter().all(Option::is_some)
    }
}

impl Default for OpenTimes {
    fn default() -> Self {
        OpenTimes::new()
    }
}

impl fmt::Display for OpenTimes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let since = |d: Option<Duration>| d.map_or("-".to_string(), |d| format!("{:.0}", ms(d)));
        write!(
            f,
            "open times in ms: file {:.0}, wait {:.0}, globe {:.0}, tiles {:.0} (read {:.0}, \
             decode {:.0}, reduce {:.0}, apply {:.0}); since the start: shown {}, loaded {}, \
             uploaded {}, rivers {}",
            ms(self.file),
            ms(self.wait),
            ms(self.globe),
            ms(self.tiles),
            ms(self.read),
            ms(self.decode),
            ms(self.reduce),
            ms(self.apply),
            since(self.shown),
            since(self.loaded),
            since(self.uploaded),
            since(self.rivers),
        )
    }
}
