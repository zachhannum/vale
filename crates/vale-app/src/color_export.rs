//! The export of a raster layer in its colors. The GPU draws the image in
//! tiles as it draws a map frame, and a worker thread writes the file.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use kurbo::{Affine, BezPath, Point};
use vale_render::{DisplayList, FillRule, Item};
use vale_sphere::Projection;
use vale_store::{BlendMode, RasterId, World};
use vale_style::Color;

use crate::atlas_export::{CaptureJob, CaptureReceiver, MAX_LOST, next_draw_id, strip};
use crate::document::Document;
use crate::globe::export::{ExportError, ExportResult, RasterExport, write_colors};
use crate::globe::flat::FlatMesh;
use crate::globe::gpu::Captured;
use crate::globe::{FrameDraw, FrameItem, FramePlace};
use crate::raster_style;

/// The most bytes of a band of rows. The export holds a few bands.
const BAND_BYTES: usize = 32 << 20;
/// The fewest rows of a band that splits.
const MIN_ROWS: u32 = 64;
/// The time between two looks of the worker for a cancel.
const CANCEL_POLL: Duration = Duration::from_millis(50);

/// Rows of premultiplied pixels, or the text of an error.
pub type Band = Result<Vec<u8>, String>;

/// Where the pixels go.
enum Output {
    File(mpsc::SyncSender<Band>),
    /// The whole image, in memory.
    Image(Vec<u8>),
}

/// The next action of an export in colors.
pub enum ColorStep {
    /// The next step comes in a later UI frame.
    More,
    /// Draw this tile on the GPU.
    Capture(FrameDraw),
    /// The GPU drew all the tiles. An image in memory has its premultiplied
    /// pixels.
    Done(Option<Vec<u8>>),
    Failed(String),
}

/// An export that draws one tile at a time.
pub struct ColorExport {
    id: RasterId,
    whole: FrameDraw,
    /// The edge of the projection in pixels of the image. `None`: the image
    /// has no pixels off the map.
    edge: Option<BezPath>,
    size: [u32; 2],
    max_side: u32,
    /// The rows of a band, and the first row of the band that the GPU draws.
    rows: u32,
    row: u32,
    /// The first column of the tile that the GPU draws.
    col: u32,
    draw: FrameDraw,
    receiver: Option<CaptureReceiver>,
    /// The captures of the tile that egui dropped.
    lost: u32,
    band: Vec<u8>,
    /// A whole band that waits for the worker.
    waiting: Option<Vec<u8>>,
    output: Output,
    /// The number of the texels of the layer at the start.
    pub edits: Option<u64>,
}

impl ColorExport {
    /// An export to a file. The bands go to the receiver, for
    /// `write_bands`.
    pub fn to_file(
        doc: &Document,
        id: RasterId,
        options: &RasterExport,
        size: (usize, usize),
        max_side: u32,
    ) -> Result<(Self, mpsc::Receiver<Band>), String> {
        let (tx, rx) = mpsc::sync_channel(1);
        let output = Output::File(tx);
        let job = Self::new(doc, id, options, size, 1.0, max_side, output)?;
        Ok((job, rx))
    }

    /// A picture of the export of `size` pixels, `shrink` times smaller.
    pub fn picture(
        doc: &Document,
        id: RasterId,
        options: &RasterExport,
        size: (usize, usize),
        shrink: f64,
        max_side: u32,
    ) -> Result<Self, String> {
        let output = Output::Image(Vec::new());
        Self::new(doc, id, options, size, shrink, max_side, output)
    }

    fn new(
        doc: &Document,
        id: RasterId,
        options: &RasterExport,
        size: (usize, usize),
        shrink: f64,
        max_side: u32,
        output: Output,
    ) -> Result<Self, String> {
        options.check()?;
        let plane = options.plane()?.with_square_pixels(size);
        let mut look = raster_style::record_look(doc, id).ok_or("the layer is not there")?;
        (look.look.opacity, look.look.blend) = (1.0, BlendMode::Normal);
        let projection = Projection::new(plane.spec, 1.0).map_err(|e| e.to_string())?;
        let (width, height) = (size.0 as f64, size.1 as f64);
        let scale = width / plane.extent.width();
        let ratio = f64::from(options.dpi) / 72.0 / shrink;
        let middle = plane.extent.center();
        let edge = (!plane.plain).then(|| {
            let corner = Point::new(plane.extent.x0, plane.extent.y1);
            let at = |p: Point| Point::new((p.x - corner.x) * scale, (corner.y - p.y) * scale);
            let mut path = BezPath::new();
            for (i, p) in projection.outline().into_iter().enumerate() {
                match i {
                    0 => path.move_to(at(p)),
                    _ => path.line_to(at(p)),
                }
            }
            path.close_path();
            path
        });
        let size = [size.0 as u32, size.1 as u32];
        let whole = FrameDraw {
            id: next_draw_id(),
            place: FramePlace {
                center: [(width / 2.0) as f32, (height / 2.0) as f32],
                map_center: [middle.x as f32, middle.y as f32],
                units_to_pixels: scale as f32,
                rotation: 0.0,
                points_per_radian: scale / ratio,
                pixels_per_page_point: ratio as f32,
            },
            rect: [0, 0, size[0], size[1]],
            mesh: Arc::new(FlatMesh::new(&projection)),
            mask: None,
            layers: vec![FrameItem::Raster(id, look)],
            mask_looks: Vec::new(),
        };
        let max_side = max_side.max(MIN_ROWS);
        let fit = (BAND_BYTES / (size[0] as usize * 4)) as u32;
        let rows = fit.clamp(MIN_ROWS, max_side);
        Ok(ColorExport {
            id,
            draw: strip(&whole, (0, 0), [max_side, rows]),
            whole,
            edge,
            size,
            max_side,
            rows,
            row: 0,
            col: 0,
            receiver: None,
            lost: 0,
            band: Vec::new(),
            waiting: None,
            output,
            edits: None,
        })
    }

    pub fn id(&self) -> RasterId {
        self.id
    }

    /// Stops the worker with an error.
    pub fn fail(&mut self, error: String) {
        if let Output::File(tx) = &self.output {
            // The worker reads the bands that are there first.
            let _ = tx.try_send(Err(error));
        }
    }

    /// Moves on to the next capture. A band waits here until the worker
    /// has room for it, so the memory holds a few bands only.
    pub fn step(&mut self) -> ColorStep {
        if let Some(band) = self.waiting.take() {
            match &mut self.output {
                Output::Image(image) => image.extend(band),
                Output::File(tx) => match tx.try_send(Ok(band)) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Full(band)) => {
                        self.waiting = band.ok();
                        return ColorStep::More;
                    }
                    // The worker stopped, and it has the reason.
                    Err(mpsc::TrySendError::Disconnected(_)) => return ColorStep::Done(None),
                },
            }
        }
        if self.row >= self.size[1] {
            return ColorStep::Done(match &mut self.output {
                Output::Image(image) => Some(std::mem::take(image)),
                Output::File(_) => None,
            });
        }
        let Some(receiver) = &self.receiver else {
            return ColorStep::Capture(self.draw.clone());
        };
        match receiver.try_recv() {
            Ok(Ok(tile)) => match self.take_tile(tile) {
                Ok(()) => ColorStep::More,
                Err(error) => ColorStep::Failed(error),
            },
            Ok(Err(error)) => ColorStep::Failed(error),
            Err(mpsc::TryRecvError::Empty) => ColorStep::More,
            // A capture that egui dropped goes to the GPU again.
            Err(mpsc::TryRecvError::Disconnected) => {
                self.receiver = None;
                self.lost += 1;
                match self.lost <= MAX_LOST {
                    true => ColorStep::Capture(self.draw.clone()),
                    false => ColorStep::Failed("the raster capture stopped".to_string()),
                }
            }
        }
    }

    /// Puts a tile into its band, and goes to the next tile.
    fn take_tile(&mut self, mut tile: Captured) -> Result<(), String> {
        let [.., cols, rows] = self.draw.rect;
        if tile.size != [cols, rows] || tile.rgba.len() != (cols * rows * 4) as usize {
            return Err("the raster capture has the wrong size".to_string());
        }
        self.cut(&mut tile)?;
        let width = self.size[0];
        self.band.resize((width * rows * 4) as usize, 0);
        let line = (cols * 4) as usize;
        for (r, source) in tile.rgba.chunks_exact(line).enumerate() {
            let start = ((r as u32 * width + self.col) * 4) as usize;
            self.band[start..start + line].copy_from_slice(source);
        }
        (self.receiver, self.lost) = (None, 0);
        self.col += cols;
        if self.col >= width {
            self.waiting = Some(std::mem::take(&mut self.band));
            self.col = 0;
            self.row += rows;
        }
        if self.row < self.size[1] {
            self.aim();
        }
        Ok(())
    }

    fn aim(&mut self) {
        let size = [self.max_side, self.rows];
        self.draw = strip(&self.whole, (self.col, self.row), size);
    }

    /// Cuts a tile to the edge of the projection. The GPU draws a pixel if
    /// its center is on the map, so a pixel on the edge can have no color,
    /// and it gets the color of a neighbor.
    fn cut(&self, tile: &mut Captured) -> Result<(), String> {
        let Some(edge) = &self.edge else {
            return Ok(());
        };
        let [cols, rows] = tile.size.map(|v| v as usize);
        let mut list = DisplayList::new(cols as f64, rows as f64);
        let shift = Affine::translate((-f64::from(self.col), -f64::from(self.row)));
        list.push(Item::Fill {
            path: shift * edge.clone(),
            color: Color::rgb(0, 0, 0),
            rule: FillRule::NonZero,
        });
        let cover = vale_render::render_rgba(&list, 1.0).map_err(|e| e.to_string())?;
        let pixels = tile.rgba.as_chunks_mut::<4>().0;
        let mut fills = Vec::new();
        for (at, a) in cover
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[3])
            .enumerate()
        {
            if a == 0 || pixels[at][3] != 0 {
                continue;
            }
            let (x, y) = (at % cols, at / cols);
            let near = (y.saturating_sub(1)..(y + 2).min(rows))
                .flat_map(|y| (x.saturating_sub(1)..(x + 2).min(cols)).map(move |x| (x, y)));
            let colors = near.map(|(x, y)| pixels[y * cols + x]);
            if let Some(color) = colors.max_by_key(|p| p[3]) {
                fills.push((at, color));
            }
        }
        for (at, color) in fills {
            pixels[at] = color;
        }
        for (pixel, cover) in pixels.iter_mut().zip(cover.data.as_chunks::<4>().0) {
            for c in pixel {
                *c = ((u16::from(*c) * u16::from(cover[3]) + 127) / 255) as u8;
            }
        }
        Ok(())
    }
}

impl CaptureJob for ColorExport {
    fn pixel_ratio(&self) -> f64 {
        f64::from(self.whole.place.pixels_per_page_point)
    }

    /// Draws the band again in bands of half its rows.
    fn split_capture(&mut self) -> bool {
        let half = self.rows.div_ceil(2).max(MIN_ROWS);
        if self.receiver.is_some() || half >= self.draw.rect[3] {
            return false;
        }
        (self.rows, self.col) = (half, 0);
        self.band.clear();
        self.aim();
        true
    }

    fn set_capture_receiver(
        &mut self,
        runs: Vec<Option<CaptureReceiver>>,
        _masks: Vec<Option<CaptureReceiver>>,
    ) {
        // With no receiver, the capture goes to the GPU again.
        self.receiver = runs.into_iter().next().flatten();
    }
}

/// Writes the bands of a `ColorExport` to a file, on a worker thread.
pub fn write_bands(
    world: &World,
    options: &RasterExport,
    size: (usize, usize),
    path: &std::path::Path,
    bands: &mpsc::Receiver<Band>,
    progress: &(dyn Fn(u32) -> bool + Sync),
) -> ExportResult {
    let (mut band, mut at) = (Vec::new(), 0);
    let mut error = None;
    let mut next = |j: usize, out: &mut [u8]| {
        while at >= band.len() {
            match bands.recv_timeout(CANCEL_POLL) {
                Ok(Ok(rows)) => (band, at) = (rows, 0),
                Ok(Err(text)) => {
                    error = Some(text);
                    return false;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    error = Some("the export stopped".to_string());
                    return false;
                }
            }
            // `j` rows are in the file.
            if !progress(j as u32) {
                return false;
            }
        }
        let line = &band[at..at + out.len()];
        at += out.len();
        let pixels = line.as_chunks::<4>().0.iter();
        for (out, &[r, g, b, a]) in out.as_chunks_mut::<4>().0.iter_mut().zip(pixels) {
            let plain = |c: u8| {
                let c = (u32::from(c) * 255).checked_div(u32::from(a));
                c.unwrap_or(0).min(255) as u8
            };
            *out = [plain(r), plain(g), plain(b), a];
        }
        true
    };
    let result = write_colors(world, options, size, path, &mut next, progress);
    match (result, error) {
        (Err(ExportError::Canceled(name)), Some(why)) => {
            Err(ExportError::Failed(format!("Cannot export {name}: {why}")))
        }
        (result, _) => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::globe::export::{Content, RasterFormat};

    fn options() -> RasterExport {
        RasterExport {
            content: Content::Colors,
            format: RasterFormat::Png8,
            ..RasterExport::default()
        }
    }

    #[test]
    fn the_bands_become_the_rows_of_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.png");
        let (tx, rx) = mpsc::sync_channel(3);
        // A half-transparent red, and then a row of clear pixels.
        tx.send(Ok([100, 0, 0, 128].repeat(4))).unwrap();
        tx.send(Ok(vec![0; 16])).unwrap();
        let world = World::default();
        let done = write_bands(&world, &options(), (4, 2), &path, &rx, &|_| true);
        assert_eq!(done.map(|d| (d.width, d.height)), Ok((4, 2)));
        let image = image::open(&path).unwrap().into_rgba8();
        assert_eq!(image.get_pixel(3, 0).0, [199, 0, 0, 128]);
        assert_eq!(image.get_pixel(0, 1).0, [0, 0, 0, 0]);
    }

    #[test]
    fn a_cancel_and_an_error_remove_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.png");
        let world = World::default();
        let (tx, rx) = mpsc::sync_channel(3);
        // No band arrives, and the cancel stops the worker.
        let canceled = write_bands(&world, &options(), (4, 2), &path, &rx, &|_| false);
        assert_eq!(canceled, Err(ExportError::Canceled("c.png".to_string())));
        assert!(!path.exists());

        tx.send(Err("no memory".to_string())).unwrap();
        let failed = write_bands(&world, &options(), (4, 2), &path, &rx, &|_| true);
        let text = "Cannot export c.png: no memory".to_string();
        assert_eq!(failed, Err(ExportError::Failed(text)));
        assert!(!path.exists());
    }
}
