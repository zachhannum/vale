//! PNG and raw export of a raster layer.

use std::fmt;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// The bit depth of a grayscale PNG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PngDepth {
    /// Levels 0 to 255.
    Eight,
    /// Levels 0 to 65,535.
    Sixteen,
}

/// A level export failure.
#[derive(Debug)]
pub enum WriteError {
    Io {
        path: PathBuf,
        message: String,
    },
    Empty,
    /// The progress callback stopped the write.
    Stopped,
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WriteError::Io { path, message } => {
                write!(f, "cannot write {}: {message}", path.display())
            }
            WriteError::Empty => write!(f, "the image has no pixels"),
            WriteError::Stopped => write!(f, "the export stopped"),
        }
    }
}

impl std::error::Error for WriteError {}

/// Writes a grayscale PNG one row at a time.
///
/// `rows(j, out)` fills row j. Row 0 is the top. For [`PngDepth::Eight`], the
/// levels are 0 to 255. `progress(rows_done)` runs after each row. If it
/// returns false, the write stops with [`WriteError::Stopped`]. Makes the
/// parent folders, and removes the file if the write fails or stops.
pub fn write_png(
    path: &Path,
    width: usize,
    height: usize,
    depth: PngDepth,
    rows: &(dyn Fn(usize, &mut [u16]) + Sync),
    progress: &(dyn Fn(u32) -> bool + Sync),
) -> Result<(), WriteError> {
    with_file(path, width, height, |file| {
        let mut encoder = png::Encoder::new(file, width as u32, height as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(match depth {
            PngDepth::Eight => png::BitDepth::Eight,
            PngDepth::Sixteen => png::BitDepth::Sixteen,
        });
        let mut stream = encoder.write_header()?.into_stream_writer()?;
        let mut row = vec![0u16; width];
        let mut bytes = Vec::with_capacity(width * 2);
        for j in 0..height {
            rows(j, &mut row);
            bytes.clear();
            match depth {
                PngDepth::Eight => bytes.extend(row.iter().map(|&v| v as u8)),
                PngDepth::Sixteen => bytes.extend(row.iter().flat_map(|v| v.to_be_bytes())),
            }
            stream.write_all(&bytes)?;
            if !progress(j as u32 + 1) {
                return Err(Failure::Stopped);
            }
        }
        stream.finish()?;
        Ok(())
    })
}

/// Writes a PNG of 8-bit red, green, blue, and alpha. The colors are not
/// multiplied by the alpha. `next(j, out)` fills row j with the bytes of its
/// pixels. It gets each row one time, in order, and it returns false to stop
/// the write. See [`write_png`] for `progress` and the file.
pub fn write_rgba_png(
    path: &Path,
    width: usize,
    height: usize,
    next: &mut dyn FnMut(usize, &mut [u8]) -> bool,
    progress: &(dyn Fn(u32) -> bool + Sync),
) -> Result<(), WriteError> {
    with_file(path, width, height, |file| {
        let mut encoder = png::Encoder::new(file, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut stream = encoder.write_header()?.into_stream_writer()?;
        let mut row = vec![0u8; width * 4];
        for j in 0..height {
            if !next(j, &mut row) {
                return Err(Failure::Stopped);
            }
            stream.write_all(&row)?;
            if !progress(j as u32 + 1) {
                return Err(Failure::Stopped);
            }
        }
        stream.finish()?;
        Ok(())
    })
}

/// Writes the levels as raw little-endian 16-bit numbers, row by row, with no header.
///
/// See [`write_png`] for `rows`, `progress`, and the file.
pub fn write_r16(
    path: &Path,
    width: usize,
    height: usize,
    rows: &(dyn Fn(usize, &mut [u16]) + Sync),
    progress: &(dyn Fn(u32) -> bool + Sync),
) -> Result<(), WriteError> {
    with_file(path, width, height, |file| {
        let mut out = BufWriter::new(file);
        let mut row = vec![0u16; width];
        let mut bytes = Vec::with_capacity(width * 2);
        for j in 0..height {
            rows(j, &mut row);
            bytes.clear();
            bytes.extend(row.iter().flat_map(|v| v.to_le_bytes()));
            out.write_all(&bytes)?;
            if !progress(j as u32 + 1) {
                return Err(Failure::Stopped);
            }
        }
        out.flush()?;
        Ok(())
    })
}

/// A failure inside a write.
enum Failure {
    Message(String),
    Stopped,
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        Failure::Message(e.to_string())
    }
}

impl From<png::EncodingError> for Failure {
    fn from(e: png::EncodingError) -> Self {
        Failure::Message(e.to_string())
    }
}

/// Makes the file and runs `write` on it. Removes the file if `write` fails.
fn with_file(
    path: &Path,
    width: usize,
    height: usize,
    write: impl FnOnce(File) -> Result<(), Failure>,
) -> Result<(), WriteError> {
    if width == 0 || height == 0 {
        return Err(WriteError::Empty);
    }
    let io = |message: String| WriteError::Io {
        path: path.to_path_buf(),
        message,
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| io(e.to_string()))?;
    }
    let file = File::create(path).map_err(|e| io(e.to_string()))?;
    let result = write(file);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result.map_err(|f| match f {
        Failure::Message(message) => io(message),
        Failure::Stopped => WriteError::Stopped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::atomic::{AtomicU32, Ordering};

    fn level(i: usize, j: usize) -> u16 {
        (i * 7919 + j * 104729) as u16
    }

    fn pattern(j: usize, out: &mut [u16]) {
        for (i, v) in out.iter_mut().enumerate() {
            *v = level(i, j);
        }
    }

    fn bytes_pattern(j: usize, out: &mut [u16]) {
        for (i, v) in out.iter_mut().enumerate() {
            *v = level(i, j) & 0xff;
        }
    }

    /// Reads a grayscale PNG: its bit depth and its levels.
    fn read_png(path: &Path) -> (png::BitDepth, (u32, u32), Vec<u16>) {
        let decoder = png::Decoder::new(std::io::BufReader::new(File::open(path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!(info.color_type, png::ColorType::Grayscale);
        let levels = match info.bit_depth {
            png::BitDepth::Sixteen => buf[..info.buffer_size()]
                .chunks(2)
                .map(|b| u16::from_be_bytes([b[0], b[1]]))
                .collect(),
            _ => buf[..info.buffer_size()]
                .iter()
                .map(|&b| b as u16)
                .collect(),
        };
        (info.bit_depth, (info.width, info.height), levels)
    }

    fn expected(width: usize, height: usize, mask: u16) -> Vec<u16> {
        (0..height)
            .flat_map(|j| (0..width).map(move |i| level(i, j) & mask))
            .collect()
    }

    #[test]
    fn png_of_16_bits_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deep/folder/map.png");
        write_png(&path, 37, 23, PngDepth::Sixteen, &pattern, &|_| true).unwrap();
        let (depth, size, levels) = read_png(&path);
        assert_eq!(depth, png::BitDepth::Sixteen);
        assert_eq!(size, (37, 23));
        assert_eq!(levels, expected(37, 23, 0xffff));
    }

    #[test]
    fn png_of_8_bits_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("map.png");
        write_png(&path, 37, 23, PngDepth::Eight, &bytes_pattern, &|_| true).unwrap();
        let (depth, size, levels) = read_png(&path);
        assert_eq!(depth, png::BitDepth::Eight);
        assert_eq!(size, (37, 23));
        assert_eq!(levels, expected(37, 23, 0xff));
    }

    #[test]
    fn png_progress_counts_each_row() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("map.png");
        let last = AtomicU32::new(0);
        let progress = |rows: u32| {
            assert_eq!(rows, last.fetch_add(1, Ordering::Relaxed) + 1);
            true
        };
        write_png(&path, 5, 23, PngDepth::Sixteen, &pattern, &progress).unwrap();
        assert_eq!(last.load(Ordering::Relaxed), 23);
    }

    #[test]
    fn stopped_write_removes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["map.png", "map.r16"] {
            let path = dir.path().join(name);
            let progress = |rows: u32| rows < 3;
            let result = if name.ends_with("png") {
                write_png(&path, 5, 23, PngDepth::Sixteen, &pattern, &progress)
            } else {
                write_r16(&path, 5, 23, &pattern, &progress)
            };
            assert!(matches!(result, Err(WriteError::Stopped)), "{name}");
            assert!(!path.exists(), "{name}");
        }
    }

    #[test]
    fn empty_image_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("map.r16");
        let result = write_r16(&path, 5, 0, &pattern, &|_| true);
        assert!(matches!(result, Err(WriteError::Empty)));
        assert!(!path.exists());
    }

    #[test]
    fn r16_holds_little_endian_levels_and_no_header() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deep/map.r16");
        write_r16(&path, 37, 23, &pattern, &|_| true).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(bytes.len(), 37 * 23 * 2);
        let levels: Vec<u16> = bytes
            .chunks(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        assert_eq!(levels, expected(37, 23, 0xffff));
    }

    #[test]
    fn a_color_png_reads_back_with_the_same_pixels() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.png");
        let mut next = |j: usize, out: &mut [u8]| {
            for (k, v) in out.iter_mut().enumerate() {
                *v = (k * 5 + j * 50) as u8;
            }
            true
        };
        write_rgba_png(&path, 3, 2, &mut next, &|_| true).unwrap();
        let image = image::open(&path).unwrap().into_rgba8();
        let expected: Vec<u8> = (0..2)
            .flat_map(|j| (0..12).map(move |k| k * 5 + j * 50))
            .collect();
        assert_eq!(image.into_raw(), expected);

        let result = write_rgba_png(&path, 3, 2, &mut |j, _| j < 1, &|_| true);
        assert!(matches!(result, Err(WriteError::Stopped)));
        assert!(!path.exists());
    }
}
