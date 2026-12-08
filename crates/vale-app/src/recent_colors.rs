//! The colors that the user picked last, for the picker page. They are a
//! text file in the folder of the state, with the hex code of one color on
//! each line, from the newest color.

use std::path::{Path, PathBuf};

use crate::ui::pad::widgets::{hex_text, parse_hex};

/// The file in the folder of the state that holds the colors.
const COLORS_FILE: &str = "colors.txt";

/// The most colors in the list.
pub const MAX_RECENT: usize = 16;

/// The recent colors, from the newest color.
#[derive(Default)]
pub struct RecentColors {
    /// The folder of the file. With no folder, the colors are only in the
    /// memory.
    dir: Option<PathBuf>,
    list: Vec<[u8; 4]>,
}

impl RecentColors {
    /// Reads the colors of a folder, if it is not the folder of the list.
    pub fn open(&mut self, dir: Option<&Path>) {
        if self.dir.as_deref() == dir {
            return;
        }
        self.dir = dir.map(Path::to_path_buf);
        let text = dir.and_then(|d| std::fs::read_to_string(d.join(COLORS_FILE)).ok());
        self.list = text.map_or_else(Vec::new, |t| {
            t.lines()
                .filter_map(|line| parse_hex(line, true))
                .take(MAX_RECENT)
                .collect()
        });
    }

    /// The colors, from the newest color.
    pub fn list(&self) -> &[[u8; 4]] {
        &self.list
    }

    /// Puts a color at the front of the list, and saves the list. The color
    /// moves to the front if the list has it. The oldest color goes when
    /// the list is full.
    pub fn add(&mut self, color: [u8; 4]) -> std::io::Result<()> {
        self.list.retain(|&c| c != color);
        self.list.insert(0, color);
        self.list.truncate(MAX_RECENT);
        self.write()
    }

    fn write(&self) -> std::io::Result<()> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        std::fs::create_dir_all(dir)?;
        let text: String = self.list.iter().map(|&c| hex_text(c) + "\n").collect();
        let partial = dir.join(format!("{COLORS_FILE}.partial"));
        std::fs::write(&partial, text)?;
        std::fs::rename(partial, dir.join(COLORS_FILE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recent_colors_stay_in_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut colors = RecentColors::default();
        colors.open(Some(dir.path()));
        assert!(colors.list().is_empty());
        colors.add([10, 20, 30, 255]).unwrap();
        colors.add([1, 2, 3, 128]).unwrap();

        let mut again = RecentColors::default();
        again.open(Some(dir.path()));
        assert_eq!(again.list(), [[1, 2, 3, 128], [10, 20, 30, 255]]);
    }

    #[test]
    fn a_color_in_the_list_moves_to_the_front() {
        let mut colors = RecentColors::default();
        for c in [[1, 0, 0, 255], [2, 0, 0, 255], [3, 0, 0, 255]] {
            colors.add(c).unwrap();
        }
        colors.add([1, 0, 0, 255]).unwrap();
        assert_eq!(
            colors.list(),
            [[1, 0, 0, 255], [3, 0, 0, 255], [2, 0, 0, 255]]
        );
    }

    #[test]
    fn the_list_keeps_the_newest_colors() {
        let dir = tempfile::tempdir().unwrap();
        let mut colors = RecentColors::default();
        colors.open(Some(dir.path()));
        for i in 0..20u8 {
            colors.add([i, 0, 0, 255]).unwrap();
        }
        assert_eq!(colors.list().len(), MAX_RECENT);
        assert_eq!(colors.list()[0], [19, 0, 0, 255]);
        assert_eq!(colors.list()[MAX_RECENT - 1], [4, 0, 0, 255]);

        let mut again = RecentColors::default();
        again.open(Some(dir.path()));
        assert_eq!(again.list(), colors.list());
    }
}
