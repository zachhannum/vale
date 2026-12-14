//! The export of the heightmap to an equirectangular GeoTIFF or PNG file, on
//! a worker thread.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;

use vale_import::geotiff::{self, GeoTiff};
use vale_store::{Raster, World};
use vale_terrain::{EquirectGrid, Heightmap};

use super::import::file_name;

/// What an export wrote. The size is that of the image.
#[derive(Clone, Debug, PartialEq)]
pub struct Exported {
    /// The file name with its extension.
    pub name: String,
    pub path: PathBuf,
    pub width: usize,
    pub height: usize,
}

impl Exported {
    /// The text that tells the user what the export did.
    pub fn message(&self) -> String {
        let Exported {
            name,
            width,
            height,
            ..
        } = self;
        format!("Exported {name} ({width} × {height})")
    }
}

/// The result of an export. The error is a text for the user.
pub type ExportResult = Result<Exported, String>;

/// The largest width and height of an exported image.
pub const MAX_SIDE: usize = 65_536;

/// The size and the value range of an exported image.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RasterExport {
    /// The width and the height of the image. `None`: 4 times the face size
    /// by 2 times the face size.
    pub size: Option<(usize, usize)>,
    /// The values of level 0 and of level 65,535. A value outside the range
    /// gets the nearest end. `None`: the range of the layer.
    pub range: Option<(f64, f64)>,
}

impl RasterExport {
    /// The size of the image of a heightmap with `face_size` texels along
    /// one side of a face.
    pub fn size_for(&self, face_size: usize) -> (usize, usize) {
        self.size.unwrap_or((4 * face_size, 2 * face_size))
    }

    /// The error text if the options cannot make an image.
    pub fn check(&self) -> Result<(), String> {
        if let Some((width, height)) = self.size {
            let side = 1..=MAX_SIDE;
            if !side.contains(&width) || !side.contains(&height) {
                return Err(format!(
                    "the width and the height must be from 1 to {MAX_SIDE}"
                ));
            }
        }
        if let Some((min, max)) = self.range
            && !(min.is_finite() && max.is_finite() && min < max)
        {
            return Err("the lowest value must be below the highest value".to_string());
        }
        Ok(())
    }
}

/// The source cells that cover each of `to` target cells, with the part of
/// the target cell that each one covers. The `from` source cells and the
/// target cells span the same length.
fn spans(from: usize, to: usize) -> Vec<Vec<(usize, f64)>> {
    let scale = from as f64 / to as f64;
    (0..to)
        .map(|i| {
            let (start, end) = (i as f64 * scale, (i + 1) as f64 * scale);
            let last = (end.ceil() as usize).min(from);
            (start.floor() as usize..last)
                .map(|k| {
                    let cover = end.min(k as f64 + 1.0) - start.max(k as f64);
                    (k, cover / scale)
                })
                .filter(|&(_, weight)| weight > 0.0)
                .collect()
        })
        .collect()
}

/// Makes the rows of the image of `map` at the size of `options`. An image
/// that is not larger than the full image in either direction gets the mean
/// of the pixels of the full image that each pixel covers. A larger image
/// samples the heightmap at each pixel center. `from` and `to` are the
/// value ranges of the levels of the map and of the image.
fn image_rows(
    map: &Heightmap,
    (width, height): (usize, usize),
    from: (f64, f64),
    to: (f64, f64),
) -> impl Fn(usize, &mut [u16]) + Sync + '_ {
    let full = EquirectGrid::for_face_size(map.face_size());
    let reduce = width <= full.width() && height <= full.height();
    let grid = if reduce {
        full
    } else {
        EquirectGrid::new(width, height)
    };
    let (columns, lines) = if reduce {
        (spans(grid.width(), width), spans(grid.height(), height))
    } else {
        (Vec::new(), Vec::new())
    };
    // A level of the map to a level of the image.
    let same = from == to;
    let scale = (from.1 - from.0) / (to.1 - to.0);
    let offset = (from.0 - to.0) / (to.1 - to.0) * 65535.0;
    let level = move |level: f64| -> u16 {
        if same {
            return level.round() as u16;
        }
        (level * scale + offset).round().clamp(0.0, 65535.0) as u16
    };
    move |row: usize, out: &mut [u16]| {
        if !reduce {
            map.equirect_row(&grid, row, out);
            out.iter_mut().for_each(|l| *l = level(f64::from(*l)));
            return;
        }
        let mut source = vec![0u16; grid.width()];
        let mut sums = vec![0.0f64; grid.width()];
        for &(line, weight) in &lines[row] {
            map.equirect_row(&grid, line, &mut source);
            for (sum, &l) in sums.iter_mut().zip(&source) {
                *sum += weight * f64::from(l);
            }
        }
        for (out, cells) in out.iter_mut().zip(&columns) {
            let mean: f64 = cells.iter().map(|&(k, w)| w * sums[k]).sum();
            *out = level(mean);
        }
    }
}

/// Writes the heightmap to a GeoTIFF file, or to a 16-bit grayscale PNG file
/// if the path ends in `.png`. The PNG has no georeference. The image has
/// the size and the value range of `options`. The call returns after the
/// file is complete. `progress` gets the count of the rows that are done.
///
/// With no raster record, the levels are in the default elevation range.
pub fn write_heightmap(
    map: &Heightmap,
    world: &World,
    raster: Option<&Raster>,
    options: &RasterExport,
    path: &Path,
    progress: &(dyn Fn(u32) + Sync),
) -> ExportResult {
    let name = file_name(path);
    options
        .check()
        .map_err(|why| format!("Cannot export {name}: {why}"))?;
    let (width, height) = options.size_for(map.face_size());
    let mut tags = GeoTiff::new(world, raster, width as u32, height as u32);
    let from = (tags.value_min, tags.value_max);
    let to = options.range.unwrap_or(from);
    (tags.value_min, tags.value_max) = to;
    let rows = image_rows(map, (width, height), from, to);
    if is_png(path) {
        write_png(path, width, height, &rows, progress)?;
    } else {
        geotiff::write_file(path, &tags, &rows, progress).map_err(|e| e.to_string())?;
    }
    Ok(Exported {
        name,
        path: path.to_path_buf(),
        width,
        height,
    })
}

/// True if the path names a PNG file.
pub fn is_png(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
}

/// Writes 16-bit grayscale PNG rows. Makes the parent folders, and removes
/// the file if the write fails.
fn write_png(
    path: &Path,
    width: usize,
    height: usize,
    rows: &(dyn Fn(usize, &mut [u16]) + Sync),
    progress: &(dyn Fn(u32) + Sync),
) -> Result<(), String> {
    let mut levels = vec![0u16; width * height];
    for (row, out) in levels.chunks_mut(width).enumerate() {
        rows(row, out);
        progress(row as u32 + 1);
    }
    let image =
        image::ImageBuffer::<image::Luma<u16>, _>::from_raw(width as u32, height as u32, levels)
            .ok_or("bad image size")?;
    let io = |e: &dyn std::fmt::Display| format!("Cannot write {}: {e}", path.display());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io(&e))?;
    }
    image
        .save_with_format(path, image::ImageFormat::Png)
        .map_err(|e| {
            let _ = std::fs::remove_file(path);
            io(&e)
        })
}

/// An export that runs on a worker thread. A dropped job writes its file to
/// the end.
pub(super) struct Job {
    pub name: String,
    rx: mpsc::Receiver<ExportResult>,
    /// The count of the rows that the file holds.
    rows: Arc<AtomicU32>,
    /// The count of the rows of the image.
    height: u32,
}

impl Job {
    /// Starts the worker. `map` is a snapshot, so a later edit of the
    /// heightmap does not change the file.
    pub fn start(
        map: Heightmap,
        world: World,
        raster: Option<Raster>,
        options: RasterExport,
        path: PathBuf,
    ) -> Job {
        let name = file_name(&path);
        let height = options.size_for(map.face_size()).1 as u32;
        let rows = Arc::new(AtomicU32::new(0));
        let (tx, rx) = mpsc::sync_channel(1);
        let done = rows.clone();
        let run = move || {
            let progress = |rows: u32| done.store(rows, Ordering::Relaxed);
            let result = write_heightmap(&map, &world, raster.as_ref(), &options, &path, &progress);
            let _ = tx.send(result);
        };
        let spawned = std::thread::Builder::new()
            .name("vale-export".to_string())
            .spawn(run);
        // With no thread, the channel has no sender, and the job fails.
        drop(spawned);
        Job {
            name,
            rx,
            rows,
            height,
        }
    }

    /// The text that tells the user how far the export is.
    pub fn progress(&self) -> String {
        let rows = u64::from(self.rows.load(Ordering::Relaxed));
        let percent = (rows * 100 / u64::from(self.height.max(1))).min(100);
        format!("Exporting {}: {percent}%", self.name)
    }

    /// The result of the worker, or `None` while the worker runs. `block`:
    /// waits for the result.
    pub fn result(&mut self, block: bool) -> Option<ExportResult> {
        let stopped = || Err(format!("Cannot export {}: export stopped", self.name));
        if block {
            return Some(self.rx.recv().unwrap_or_else(|_| stopped()));
        }
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(stopped()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spans_of_a_reduction_cover_each_source_cell_once() {
        for (from, to) in [(8, 4), (10, 3), (7, 7), (256, 100)] {
            let spans = spans(from, to);
            assert_eq!(spans.len(), to);
            let mut cover = vec![0.0; from];
            for cells in &spans {
                let sum: f64 = cells.iter().map(|&(_, w)| w).sum();
                assert!((sum - 1.0).abs() < 1e-9, "{from} to {to}: {sum}");
                for &(k, w) in cells {
                    cover[k] += w * from as f64 / to as f64;
                }
            }
            assert!(cover.iter().all(|c| (c - 1.0).abs() < 1e-9), "{cover:?}");
        }
    }

    #[test]
    fn a_reduced_image_has_the_mean_of_the_full_image() {
        let map = Heightmap::new(8, 1000);
        let rows = image_rows(&map, (5, 3), (0.0, 1.0), (0.0, 1.0));
        let mut out = [0u16; 5];
        for row in 0..3 {
            rows(row, &mut out);
            assert_eq!(out, [1000; 5]);
        }
    }

    #[test]
    fn a_range_maps_each_value_to_its_level_and_clamps_the_rest() {
        let map = Heightmap::new(4, 0);
        // Level 0 of the map is -6000 m: below the range of the image.
        let rows = image_rows(&map, (16, 8), (-6000.0, 6000.0), (-10.0, 8000.0));
        let mut out = [1u16; 16];
        rows(0, &mut out);
        assert_eq!(out, [0; 16]);

        // 32768 is just above 0 m in -6000 to 6000.
        let map = Heightmap::new(4, 32768);
        let rows = image_rows(&map, (16, 8), (-6000.0, 6000.0), (-10.0, 8000.0));
        rows(3, &mut out);
        let value: f64 = -6000.0 + 32768.0 / 65535.0 * 12000.0;
        let level = ((value + 10.0_f64) / 8010.0 * 65535.0).round() as u16;
        assert_eq!(out, [level; 16]);

        // Level 65,535 of the map is 6000 m: above the range of the image.
        let map = Heightmap::new(4, 65535);
        let rows = image_rows(&map, (16, 8), (-6000.0, 6000.0), (-10.0, 5000.0));
        rows(7, &mut out);
        assert_eq!(out, [65535; 16]);
    }

    #[test]
    fn options_outside_the_limits_give_an_error() {
        let size = |size| RasterExport {
            size: Some(size),
            range: None,
        };
        assert!(size((2000, 1000)).check().is_ok());
        assert!(size((0, 1000)).check().is_err());
        assert!(size((MAX_SIDE + 1, 10)).check().is_err());
        let range = |range| RasterExport {
            size: None,
            range: Some(range),
        };
        assert!(range((-10.0, 8000.0)).check().is_ok());
        assert!(range((8000.0, -10.0)).check().is_err());
        assert!(range((5.0, 5.0)).check().is_err());
        assert!(range((f64::NAN, 5.0)).check().is_err());
    }
}
