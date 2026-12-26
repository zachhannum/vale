//! The undo log of the project file.
//!
//! A step is one edit. It holds an image of each record, each raster tile, and
//! each rock tile that the edit changed, from before the edit. An undo swaps
//! each image with the record or the tile in the file, so the step then holds
//! the images from after the edit, and a redo swaps them back. A record is the world, one
//! raster, one image, one layer with its features, the atlas, or the
//! collections. The step of a new raster layer or of a removed one holds
//! the image of the layer and the image of the raster. The same is true of
//! an image layer. A step does not hold the tiles of an image, because they
//! do not change. They stay in the file while a step holds the record of the
//! image.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use rusqlite::{OptionalExtension, Transaction, params};

use crate::atlas::{
    Atlas, Border, CoordFormat, EdgeLabels, FrameBreak, FrameId, FrameRecord, FrameShape,
    Furniture, FurnitureId, FurnitureRecord, Graticule, LayoutGrid, MapId, MapRecord, MapStyleId,
    MapStyleRecord, Neatline, PageId, PageRecord, PageUnits, ProjectionPreset, encode_rings,
    read_rings,
};
use crate::gpkg::{
    DELETE_ROCK_TILE, PUT_ROCK_TILE, Reader, StoreError, TileKey, corrupt, decode_geometry,
    encode_geometry, remove_image_tiles,
};
use crate::image_tile::image_levels;
use crate::tile;
use crate::{
    BlendMode, Collection, CollectionId, Feature, Field, FieldType, GeometryKind, Hillshade, Image,
    ImageId, Layer, LayerId, LayerKind, Project, Raster, RasterDisplay, RasterId, RasterRock,
    Smoothing, Stop, StopLine, Units, Uuid, Value, World, clamp_blend_depth, clamp_feature_size,
    clamp_opacity,
};

/// The default limit of the size of the log, in bytes of compressed images.
pub const UNDO_LIMIT: u64 = 256 << 20;

/// The codec of a record image: deflate.
const DEFLATE: u8 = 1;

const WORLD: &str = "world";
const RASTER: &str = "raster";
const IMAGE: &str = "image";
const LAYER: &str = "layer";
const ATLAS: &str = "atlas";
const COLLECTIONS: &str = "collections";

/// The SQL that keeps the image `?7` of one tile for a step. The image is
/// NULL if the file has no such tile. The first image of a tile in a step
/// stays.
pub(crate) const KEEP_TILE: &str = "INSERT OR IGNORE INTO vale_undo_tile
       (step_id, raster_id, level, face, tile_column, tile_row, data)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)";

/// The SQL that keeps the image of one tile that the file holds.
pub(crate) const KEEP_OLD_TILE: &str = "INSERT OR IGNORE INTO vale_undo_tile
       (step_id, raster_id, level, face, tile_column, tile_row, data)
     SELECT ?1, raster_id, level, face, tile_column, tile_row, data FROM vale_raster_tile
     WHERE raster_id = ?2 AND level = ?3 AND face = ?4 AND tile_column = ?5 AND tile_row = ?6";

/// The SQL that keeps the image `?6` of one rock tile for a step, as
/// `KEEP_TILE` does for a raster tile.
pub(crate) const KEEP_ROCK_TILE: &str = "INSERT OR IGNORE INTO vale_undo_rock_tile
       (step_id, raster_id, face, tile_column, tile_row, data)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6)";

/// The selection of the app from before or from after a step. It is not a
/// record, so an undo does not swap it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StepSelection {
    pub features: Vec<(LayerId, Uuid)>,
    pub key: Option<(LayerId, Uuid)>,
    pub frame: Option<FrameId>,
    pub item: Option<FurnitureId>,
}

/// The version byte of an encoded selection.
const SELECTION_VERSION: u8 = 1;

impl StepSelection {
    pub(crate) fn encode(&self) -> Vec<u8> {
        fn put_feature(out: &mut Vec<u8>, (layer, uuid): &(LayerId, Uuid)) {
            put_u32(out, layer.0 as usize);
            out.extend_from_slice(uuid.as_bytes());
        }
        let mut out = vec![SELECTION_VERSION];
        put_u32(&mut out, self.features.len());
        for feature in &self.features {
            put_feature(&mut out, feature);
        }
        out.push(self.key.is_some().into());
        if let Some(key) = &self.key {
            put_feature(&mut out, key);
        }
        for id in [self.frame.map(|f| f.0), self.item.map(|i| i.0)] {
            out.push(id.is_some().into());
            if let Some(id) = id {
                put_u32(&mut out, id as usize);
            }
        }
        out
    }

    /// `None` if the blob is not a selection of this version.
    fn decode(blob: &[u8]) -> Option<Self> {
        fn feature(r: &mut Reader) -> Option<(LayerId, Uuid)> {
            Some((LayerId(r.u32()?), Uuid::from_bytes(r.take()?)))
        }
        fn some(r: &mut Reader) -> Option<bool> {
            match r.take::<1>()? {
                [0] => Some(false),
                [1] => Some(true),
                _ => None,
            }
        }
        let r = &mut Reader(blob);
        (r.take::<1>()? == [SELECTION_VERSION]).then_some(())?;
        let n = r.u32()? as usize;
        // Each feature takes 20 bytes.
        (n <= r.0.len() / 20).then_some(())?;
        let features = (0..n).map(|_| feature(r)).collect::<Option<_>>()?;
        let key = if some(r)? { Some(feature(r)?) } else { None };
        let frame = if some(r)? {
            Some(FrameId(r.u32()?))
        } else {
            None
        };
        let item = if some(r)? {
            Some(FurnitureId(r.u32()?))
        } else {
            None
        };
        r.0.is_empty().then_some(Self {
            features,
            key,
            frame,
            item,
        })
    }
}

/// Starts a step with the selection from before and from after it, and
/// returns its ID.
pub(crate) fn begin(
    tx: &Transaction,
    selection: Option<(&StepSelection, &StepSelection)>,
) -> Result<i64, StoreError> {
    let (before, after) = selection.map(|(b, a)| (b.encode(), a.encode())).unzip();
    tx.execute(
        "INSERT INTO vale_undo_step (redo, bytes, before_selection, after_selection)
         VALUES (0, 0, ?1, ?2)",
        params![before, after],
    )?;
    Ok(tx.last_insert_rowid())
}

/// The selection from before a step, or with `redo`, from after it. `None`
/// if the step has no selection or a damaged one.
pub(crate) fn selection(
    tx: &Transaction,
    step: i64,
    redo: bool,
) -> Result<Option<StepSelection>, StoreError> {
    let sql = if redo {
        "SELECT after_selection FROM vale_undo_step WHERE id = ?1"
    } else {
        "SELECT before_selection FROM vale_undo_step WHERE id = ?1"
    };
    let blob: Option<Vec<u8>> = tx.query_row(sql, [step], |r| r.get(0))?;
    Ok(blob.and_then(|b| StepSelection::decode(&b)))
}

/// Keeps the image of each record of `old` that is not the same in `new`.
pub(crate) fn keep_records(
    tx: &Transaction,
    step: i64,
    old: &Project,
    new: &Project,
) -> Result<(), StoreError> {
    let mut changed: Vec<(&str, u32)> = Vec::new();
    if old.world != new.world {
        changed.push((WORLD, 0));
    }
    if old.atlas != new.atlas {
        changed.push((ATLAS, 0));
    }
    if !old.same_collections(new) {
        changed.push((COLLECTIONS, 0));
    }
    let ids = |a: &Project, b: &Project| -> Vec<u32> {
        let rasters = a.rasters.iter().filter(|r| b.raster(r.id) != Some(r));
        rasters.map(|r| r.id.0).collect()
    };
    let mut rasters = ids(old, new);
    rasters.extend(ids(new, old));
    let ids = |a: &Project, b: &Project| -> Vec<u32> {
        let images = a.images.iter().filter(|i| b.image(i.id) != Some(i));
        images.map(|i| i.id.0).collect()
    };
    let mut images = ids(old, new);
    images.extend(ids(new, old));
    let ids = |a: &Project, b: &Project| -> Vec<u32> {
        let layers = a.layers.iter().enumerate();
        let layers = layers.filter(|(i, l)| b.layers.get(*i) != Some(l));
        layers.map(|(_, l)| l.id.0).collect()
    };
    let mut layers = ids(old, new);
    layers.extend(ids(new, old));
    changed.extend(rasters.into_iter().map(|id| (RASTER, id)));
    changed.extend(images.into_iter().map(|id| (IMAGE, id)));
    changed.extend(layers.into_iter().map(|id| (LAYER, id)));

    let mut keep = tx.prepare(
        "INSERT OR IGNORE INTO vale_undo_record (step_id, kind, id, data) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (kind, id) in changed {
        keep.execute(params![step, kind, id, image(old, kind, id)])?;
    }
    Ok(())
}

/// Keeps the image of each tile of a raster.
pub(crate) fn keep_raster_tiles(
    tx: &Transaction,
    step: i64,
    raster: u32,
) -> Result<(), StoreError> {
    tx.execute(
        "INSERT OR IGNORE INTO vale_undo_tile
           (step_id, raster_id, level, face, tile_column, tile_row, data)
         SELECT ?1, raster_id, level, face, tile_column, tile_row, data
         FROM vale_raster_tile WHERE raster_id = ?2",
        params![step, raster],
    )?;
    Ok(())
}

/// Keeps the image of each rock tile of a raster.
pub(crate) fn keep_rock_tiles(tx: &Transaction, step: i64, raster: u32) -> Result<(), StoreError> {
    tx.execute(
        "INSERT OR IGNORE INTO vale_undo_rock_tile
           (step_id, raster_id, face, tile_column, tile_row, data)
         SELECT ?1, raster_id, face, tile_column, tile_row, data
         FROM vale_rock_tile WHERE raster_id = ?2",
        params![step, raster],
    )?;
    Ok(())
}

/// Ends the step of an edit. A step with no image goes, and the redo steps
/// stay. Any other step makes the redo steps invalid.
pub(crate) fn end(tx: &Transaction, step: i64, limit: u64) -> Result<(), StoreError> {
    let empty: bool = tx.query_row(
        "SELECT NOT EXISTS (SELECT 1 FROM vale_undo_record WHERE step_id = ?1)
           AND NOT EXISTS (SELECT 1 FROM vale_undo_tile WHERE step_id = ?1)
           AND NOT EXISTS (SELECT 1 FROM vale_undo_rock_tile WHERE step_id = ?1)",
        [step],
        |r| r.get(0),
    )?;
    if empty {
        return remove(tx, step);
    }
    let redo: Vec<i64> = tx
        .prepare("SELECT id FROM vale_undo_step WHERE redo = 1")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for id in redo {
        remove(tx, id)?;
    }
    measure(tx, step)?;
    trim(tx, limit)
}

/// The next step to undo, or with `redo`, the next step to redo.
pub(crate) fn next(tx: &Transaction, redo: bool) -> Result<Option<i64>, StoreError> {
    let sql = if redo {
        "SELECT MIN(id) FROM vale_undo_step WHERE redo = 1"
    } else {
        "SELECT MAX(id) FROM vale_undo_step WHERE redo = 0"
    };
    Ok(tx.query_row(sql, [], |r| r.get(0))?)
}

/// Swaps the record images of a step with the records of `current`. Returns
/// the project with the records of the step.
pub(crate) fn swap_records(
    tx: &Transaction,
    step: i64,
    current: &Project,
) -> Result<Project, StoreError> {
    let rows: Vec<(String, u32, Option<Vec<u8>>)> = tx
        .prepare("SELECT kind, id, data FROM vale_undo_record WHERE step_id = ?1")?
        .query_map([step], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let mut update = tx.prepare(
        "UPDATE vale_undo_record SET data = ?4 WHERE step_id = ?1 AND kind = ?2 AND id = ?3",
    )?;
    let mut next = current.clone();
    let mut layers = Vec::new();
    for (kind, id, data) in rows {
        let bad = || corrupt(format!("the {kind} image of undo step {step}"));
        update.execute(params![step, kind, id, image(current, &kind, id)])?;
        let payload = match &data {
            Some(blob) => Some(unpack(blob).ok_or_else(bad)?),
            None => None,
        };
        let mut r = Reader(payload.as_deref().unwrap_or_default());
        match kind.as_str() {
            WORLD => {
                next.world = payload
                    .is_some()
                    .then(|| world(&mut r))
                    .flatten()
                    .ok_or_else(bad)?
            }
            RASTER => {
                next.rasters.retain(|x| x.id.0 != id);
                if payload.is_some() {
                    next.rasters.push(raster(&mut r).ok_or_else(bad)?);
                }
            }
            IMAGE => {
                next.images.retain(|x| x.id.0 != id);
                if payload.is_some() {
                    next.images.push(read_image(&mut r).ok_or_else(bad)?);
                }
            }
            LAYER => {
                next.layers.retain(|x| x.id.0 != id);
                if payload.is_some() {
                    layers.push(layer(&mut r).ok_or_else(bad)?);
                }
            }
            ATLAS => {
                let image = payload.is_some().then(|| atlas(&mut r)).flatten();
                let (maps, pages, presets, grid, styles, next_style) = image.ok_or_else(bad)?;
                let atlas = &mut next.atlas;
                (atlas.maps, atlas.pages, atlas.presets, atlas.grid) = (maps, pages, presets, grid);
                atlas.map_styles = styles;
                atlas.next_map_style_id = atlas.next_map_style_id.max(next_style);
            }
            COLLECTIONS => {
                let image = payload.is_some().then(|| collections(&mut r)).flatten();
                let image = image.ok_or_else(bad)?;
                next.collections = image.list;
                next.globe_collections = image.globe;
                next.map_stacks = image.maps;
                next.next_collection_id = next.next_collection_id.max(image.next_id);
            }
            _ => return Err(bad()),
        }
    }
    next.rasters.sort_by_key(|r| r.id);
    next.images.sort_by_key(|i| i.id);
    // Each layer that did not change has its old place, so each image goes
    // to its old place when the images go in from the first place up.
    layers.sort_by_key(|(position, _)| *position);
    for (position, layer) in layers {
        let at = position.min(next.layers.len());
        next.layers.insert(at, layer);
    }
    next.prune_snap_targets();
    next.prune_collections();
    Ok(next)
}

/// Swaps the tile images of a step with the tiles of the file. Returns the
/// key and the pixels of each tile that the file holds after the swap. The
/// pixels decode on other threads while the database writes.
pub(crate) fn swap_tiles(tx: &Transaction, step: i64) -> Result<Vec<SwappedTile>, StoreError> {
    let rows: Vec<(u32, TileKey, Option<Vec<u8>>)> = tx
        .prepare(
            "SELECT raster_id, level, face, tile_column, tile_row, data FROM vale_undo_tile
             WHERE step_id = ?1 ORDER BY raster_id, level, face, tile_row, tile_column",
        )?
        .query_map([step], |r| {
            let key = TileKey {
                level: r.get(1)?,
                face: r.get(2)?,
                column: r.get(3)?,
                row: r.get(4)?,
            };
            Ok((r.get(0)?, key, r.get(5)?))
        })?
        .collect::<Result<_, _>>()?;
    const IMAGE: &str = "step_id = ?1 AND raster_id = ?2 AND level = ?3 AND face = ?4
        AND tile_column = ?5 AND tile_row = ?6";
    const TILE: &str = "raster_id = ?2 AND level = ?3 AND face = ?4
        AND tile_column = ?5 AND tile_row = ?6";
    let mut keep = tx.prepare(&format!(
        "UPDATE vale_undo_tile SET data = (SELECT data FROM vale_raster_tile WHERE {TILE})
         WHERE {IMAGE}"
    ))?;
    let mut put = tx.prepare(
        "INSERT INTO vale_raster_tile (raster_id, level, face, tile_column, tile_row, data)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT DO UPDATE SET data = excluded.data",
    )?;
    let mut delete = tx.prepare(
        "DELETE FROM vale_raster_tile WHERE raster_id = ?1 AND level = ?2 AND face = ?3
           AND tile_column = ?4 AND tile_row = ?5",
    )?;
    let pixels = std::thread::scope(|scope| -> Result<_, StoreError> {
        let rows = &rows;
        let decode = scope.spawn(move || {
            tile::parallel_map(rows, |(_, _, image)| image.as_deref().map(tile::decode))
        });
        for (raster, key, image) in rows {
            let at = params![step, raster, key.level, key.face, key.column, key.row];
            keep.execute(at)?;
            match image {
                Some(blob) => put.execute(params![
                    raster, key.level, key.face, key.column, key.row, blob
                ])?,
                None => {
                    delete.execute(params![raster, key.level, key.face, key.column, key.row])?
                }
            };
        }
        Ok(decode.join().expect("a decode thread"))
    })?;
    let tiles = rows.iter().zip(pixels).map(|((raster, key, _), pixels)| {
        let pixels = match pixels {
            None => None,
            Some(None) => return Err(corrupt(format!("the pixels of raster tile {key:?}"))),
            Some(pixels) => pixels,
        };
        Ok((RasterId(*raster), *key, pixels))
    });
    tiles.collect()
}

/// A tile that an undo or a redo put back: its raster, its key, and its
/// pixels. `None`: the file has no such tile.
pub(crate) type SwappedTile = (RasterId, TileKey, Option<Vec<u16>>);

/// The blob of one rock tile. `None`: the file has no such tile.
pub(crate) type RockBlob = (RasterId, TileKey, Option<Vec<u8>>);

/// Swaps the rock tile images of a step with the rock tiles of the file.
/// Returns each rock tile after the swap.
pub(crate) fn swap_rock_tiles(tx: &Transaction, step: i64) -> Result<Vec<RockBlob>, StoreError> {
    let rows: Vec<RockBlob> = tx
        .prepare(
            "SELECT raster_id, face, tile_column, tile_row, data FROM vale_undo_rock_tile
             WHERE step_id = ?1 ORDER BY raster_id, face, tile_row, tile_column",
        )?
        .query_map([step], |r| {
            let key = TileKey {
                level: 0,
                face: r.get(1)?,
                column: r.get(2)?,
                row: r.get(3)?,
            };
            Ok((RasterId(r.get(0)?), key, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut keep = tx.prepare(
        "UPDATE vale_undo_rock_tile SET data =
           (SELECT data FROM vale_rock_tile WHERE raster_id = ?2 AND face = ?3
              AND tile_column = ?4 AND tile_row = ?5)
         WHERE step_id = ?1 AND raster_id = ?2 AND face = ?3
           AND tile_column = ?4 AND tile_row = ?5",
    )?;
    let mut put = tx.prepare(PUT_ROCK_TILE)?;
    let mut delete = tx.prepare(DELETE_ROCK_TILE)?;
    for (raster, key, image) in &rows {
        keep.execute(params![step, raster.0, key.face, key.column, key.row])?;
        match image {
            Some(blob) => put.execute(params![raster.0, key.face, key.column, key.row, blob])?,
            None => delete.execute(params![raster.0, key.face, key.column, key.row])?,
        };
    }
    Ok(rows)
}

/// Ends an undo or a redo. The step is a redo step after an undo.
pub(crate) fn moved(tx: &Transaction, step: i64, redo: bool, limit: u64) -> Result<(), StoreError> {
    tx.execute(
        "UPDATE vale_undo_step SET redo = ?2 WHERE id = ?1",
        params![step, redo],
    )?;
    measure(tx, step)?;
    trim(tx, limit)
}

/// True if the log has an undo step, true if it has a redo step, and the
/// size of the images, in bytes.
pub(crate) fn state(conn: &rusqlite::Connection) -> Result<(bool, bool, u64), StoreError> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM vale_undo_step WHERE redo = 0),
                EXISTS (SELECT 1 FROM vale_undo_step WHERE redo = 1),
                (SELECT COALESCE(SUM(bytes), 0) FROM vale_undo_step)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?)
}

/// Sets the size of a step from its images.
#[tracing::instrument(name = "store.measure", skip_all)]
fn measure(tx: &Transaction, step: i64) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE vale_undo_step SET bytes =
           (SELECT COALESCE(SUM(LENGTH(data)), 0) FROM vale_undo_record WHERE step_id = ?1)
           + (SELECT COALESCE(SUM(LENGTH(data)), 0) FROM vale_undo_tile WHERE step_id = ?1)
           + (SELECT COALESCE(SUM(LENGTH(data)), 0) FROM vale_undo_rock_tile WHERE step_id = ?1)
         WHERE id = ?1",
        [step],
    )?;
    Ok(())
}

/// Removes steps until the log is inside the limit. The oldest undo steps go
/// first. The redo steps go after them, and the next redo goes last.
#[tracing::instrument(name = "store.trim", skip_all)]
fn trim(tx: &Transaction, limit: u64) -> Result<(), StoreError> {
    loop {
        let bytes: u64 = tx.query_row(
            "SELECT COALESCE(SUM(bytes), 0) FROM vale_undo_step",
            [],
            |r| r.get(0),
        )?;
        if bytes <= limit {
            remove_image_tiles(tx)?;
            return Ok(());
        }
        let step: Option<i64> = tx
            .query_row(
                "SELECT id FROM vale_undo_step
                 ORDER BY redo, CASE redo WHEN 0 THEN id ELSE -id END LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        match step {
            Some(step) => remove(tx, step)?,
            None => {
                remove_image_tiles(tx)?;
                return Ok(());
            }
        }
    }
}

/// Removes each step.
pub(crate) fn clear(tx: &Transaction) -> Result<(), StoreError> {
    tx.execute_batch(
        "DELETE FROM vale_undo_record; DELETE FROM vale_undo_tile;
         DELETE FROM vale_undo_rock_tile; DELETE FROM vale_undo_step;",
    )?;
    remove_image_tiles(tx)?;
    Ok(())
}

fn remove(tx: &Transaction, step: i64) -> Result<(), StoreError> {
    tx.execute("DELETE FROM vale_undo_record WHERE step_id = ?1", [step])?;
    tx.execute("DELETE FROM vale_undo_tile WHERE step_id = ?1", [step])?;
    tx.execute("DELETE FROM vale_undo_rock_tile WHERE step_id = ?1", [step])?;
    tx.execute("DELETE FROM vale_undo_step WHERE id = ?1", [step])?;
    Ok(())
}

/// The image of one record of a project. `None`: the project has no such
/// record.
fn image(project: &Project, kind: &str, id: u32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    match kind {
        WORLD => put_world(&mut out, &project.world),
        RASTER => put_raster(&mut out, project.raster(RasterId(id))?),
        IMAGE => put_image(&mut out, project.image(ImageId(id))?),
        ATLAS => put_atlas(&mut out, &project.atlas),
        COLLECTIONS => put_collections(&mut out, project),
        _ => {
            let at = project.layers.iter().position(|l| l.id.0 == id)?;
            put_layer(&mut out, at, &project.layers[at]);
        }
    }
    Some(pack(&out))
}

pub(crate) fn pack(payload: &[u8]) -> Vec<u8> {
    let mut encoder = DeflateEncoder::new(vec![DEFLATE], Compression::fast());
    encoder
        .write_all(payload)
        .and_then(|()| encoder.finish())
        .expect("a write to memory")
}

fn unpack(blob: &[u8]) -> Option<Vec<u8>> {
    let (&codec, stream) = blob.split_first()?;
    if codec != DEFLATE {
        return None;
    }
    let mut payload = Vec::new();
    DeflateDecoder::new(stream).read_to_end(&mut payload).ok()?;
    Some(payload)
}

fn put_u32(out: &mut Vec<u8>, n: usize) {
    out.extend_from_slice(&(n as u32).to_le_bytes());
}

fn put_f64(out: &mut Vec<u8>, n: f64) {
    out.extend_from_slice(&n.to_le_bytes());
}

fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    put_u32(out, bytes.len());
    out.extend_from_slice(bytes);
}

fn bytes<'a>(r: &mut Reader<'a>) -> Option<&'a [u8]> {
    let n = r.u32()? as usize;
    let (head, rest) = r.0.split_at_checked(n)?;
    r.0 = rest;
    Some(head)
}

fn string(r: &mut Reader) -> Option<String> {
    String::from_utf8(bytes(r)?.to_vec()).ok()
}

fn count(r: &mut Reader) -> Option<usize> {
    r.u32().map(|n| n as usize)
}

/// The version byte of an image of the collections.
const COLLECTIONS_VERSION: u8 = 2;

/// The image of the collections of a project: the collections with their
/// layers in order, the checked collections of the globe, and the stack of
/// each map that has its own.
struct CollectionsImage {
    next_id: u32,
    list: Vec<Collection>,
    globe: Vec<CollectionId>,
    maps: BTreeMap<MapId, Vec<CollectionId>>,
}

fn put_ids(out: &mut Vec<u8>, ids: impl ExactSizeIterator<Item = u32>) {
    put_u32(out, ids.len());
    for id in ids {
        put_u32(out, id as usize);
    }
}

fn read_ids(r: &mut Reader) -> Option<Vec<u32>> {
    (0..count(r)?).map(|_| r.u32()).collect()
}

fn put_collections(out: &mut Vec<u8>, project: &Project) {
    put_collections_image(
        out,
        project.next_collection_id,
        &project.collections,
        &project.globe_collections,
        &project.map_stacks,
    );
}

fn put_collections_image(
    out: &mut Vec<u8>,
    next_id: u32,
    list: &[Collection],
    globe: &[CollectionId],
    maps: &BTreeMap<MapId, Vec<CollectionId>>,
) {
    out.push(COLLECTIONS_VERSION);
    put_u32(out, next_id as usize);
    put_u32(out, list.len());
    for c in list {
        put_u32(out, c.id.0 as usize);
        put_bytes(out, c.name.as_bytes());
        put_ids(out, c.layers.iter().map(|l| l.0));
    }
    put_ids(out, globe.iter().map(|c| c.0));
    put_u32(out, maps.len());
    for (map, stack) in maps {
        put_u32(out, map.0 as usize);
        put_ids(out, stack.iter().map(|c| c.0));
    }
}

fn collections(r: &mut Reader) -> Option<CollectionsImage> {
    (r.take::<1>()? == [COLLECTIONS_VERSION]).then_some(())?;
    let next_id = r.u32()?;
    let mut list = Vec::new();
    for _ in 0..count(r)? {
        let id = CollectionId(r.u32()?);
        let name = string(r)?;
        let layers = read_ids(r)?.into_iter().map(LayerId).collect();
        list.push(Collection { id, name, layers });
    }
    let globe = read_ids(r)?.into_iter().map(CollectionId).collect();
    let mut maps = BTreeMap::new();
    for _ in 0..count(r)? {
        let map = MapId(r.u32()?);
        maps.insert(map, read_ids(r)?.into_iter().map(CollectionId).collect());
    }
    r.0.is_empty().then_some(CollectionsImage {
        next_id,
        list,
        globe,
        maps,
    })
}

fn put_world(out: &mut Vec<u8>, world: &World) {
    put_bytes(out, world.name.as_bytes());
    put_f64(out, world.radius_km);
    put_bytes(out, world.units.id().as_bytes());
    out.extend_from_slice(&world.seed.to_le_bytes());
    put_f64(out, world.wind_deg);
    put_f64(out, world.rain_shadow);
}

fn world(r: &mut Reader) -> Option<World> {
    let world = World {
        name: string(r)?,
        radius_km: r.f64()?,
        units: Units::from_id(&string(r)?)?,
        seed: r.u32()?,
        wind_deg: r.f64()?,
        rain_shadow: r.f64()?,
    };
    r.0.is_empty().then_some(world)
}

fn put_flag(out: &mut Vec<u8>, on: bool) {
    out.push(on as u8);
}

fn flag(r: &mut Reader) -> Option<bool> {
    match r.take::<1>()? {
        [0] => Some(false),
        [1] => Some(true),
        _ => None,
    }
}

fn put_optional_id(out: &mut Vec<u8>, id: Option<u32>) {
    put_flag(out, id.is_some());
    if let Some(id) = id {
        put_u32(out, id as usize);
    }
}

fn optional_id(r: &mut Reader) -> Option<Option<u32>> {
    Some(if flag(r)? { Some(r.u32()?) } else { None })
}

fn put_layers(out: &mut Vec<u8>, layers: &BTreeSet<LayerId>) {
    put_ids(out, layers.iter().map(|l| l.0));
}

fn layers(r: &mut Reader) -> Option<BTreeSet<LayerId>> {
    Some(read_ids(r)?.into_iter().map(LayerId).collect())
}

fn put_texts(out: &mut Vec<u8>, texts: &BTreeMap<LayerId, String>) {
    put_u32(out, texts.len());
    for (layer, text) in texts {
        put_u32(out, layer.0 as usize);
        put_bytes(out, text.as_bytes());
    }
}

fn texts(r: &mut Reader) -> Option<BTreeMap<LayerId, String>> {
    (0..count(r)?)
        .map(|_| Some((LayerId(r.u32()?), string(r)?)))
        .collect()
}

fn put_neatline(out: &mut Vec<u8>, line: &Neatline) {
    put_flag(out, line.on);
    out.extend_from_slice(&line.color);
    put_f64(out, line.width);
}

fn neatline(r: &mut Reader) -> Option<Neatline> {
    Some(Neatline {
        on: flag(r)?,
        color: r.take()?,
        width: r.f64()?,
    })
}

fn put_frame(out: &mut Vec<u8>, frame: &FrameRecord) {
    put_u32(out, frame.id.0 as usize);
    put_u32(out, frame.map.0 as usize);
    put_bytes(out, frame.shape.kind_id().as_bytes());
    out.extend_from_slice(&encode_rings(&frame.shape.rings()));
    put_f64(out, frame.center[0]);
    put_f64(out, frame.center[1]);
    put_f64(out, frame.scale);
    put_f64(out, frame.rotation);
    let graticule = &frame.graticule;
    put_flag(out, graticule.on);
    put_flag(out, graticule.interval.is_some());
    if let Some(interval) = graticule.interval {
        put_f64(out, interval);
    }
    out.extend_from_slice(&graticule.color);
    put_f64(out, graticule.width);
    put_bytes(out, graticule.format.id().as_bytes());
    put_bytes(out, graticule.meridians.to_json().as_bytes());
    put_bytes(out, graticule.parallels.to_json().as_bytes());
    put_neatline(out, &frame.neatline);
    put_neatline(out, &frame.world_outline);
    put_bytes(out, frame.border.to_json().as_bytes());
    put_bytes(out, frame.frame_break.to_json().as_bytes());
}

fn frame(r: &mut Reader) -> Option<FrameRecord> {
    let id = FrameId(r.u32()?);
    let map = MapId(r.u32()?);
    let kind = string(r)?;
    let shape = FrameShape::from_rings(&kind, read_rings(r)?)?;
    Some(FrameRecord {
        id,
        map,
        shape,
        center: [r.f64()?, r.f64()?],
        scale: r.f64()?,
        rotation: r.f64()?,
        graticule: Graticule {
            on: flag(r)?,
            interval: if flag(r)? { Some(r.f64()?) } else { None },
            color: r.take()?,
            width: r.f64()?,
            format: CoordFormat::from_id(&string(r)?)?,
            meridians: EdgeLabels::from_json(&string(r)?)?,
            parallels: EdgeLabels::from_json(&string(r)?)?,
        },
        neatline: neatline(r)?,
        world_outline: neatline(r)?,
        border: Border::from_json(&string(r)?)?,
        frame_break: FrameBreak::from_json(&string(r)?)?,
    })
}

fn put_furniture(out: &mut Vec<u8>, f: &FurnitureRecord) {
    put_u32(out, f.id.0 as usize);
    for x in f.rect {
        put_f64(out, x);
    }
    put_bytes(out, f.item.kind_id().as_bytes());
    put_optional_id(out, f.item.frame().map(|id| id.0));
    put_bytes(out, f.item.to_json().as_bytes());
}

fn furniture(r: &mut Reader) -> Option<FurnitureRecord> {
    let id = FurnitureId(r.u32()?);
    let rect = [r.f64()?, r.f64()?, r.f64()?, r.f64()?];
    let kind = string(r)?;
    let frame = optional_id(r)?.map(FrameId);
    let item = Furniture::from_json(&kind, &string(r)?, frame)?;
    Some(FurnitureRecord { id, rect, item })
}

fn put_page(out: &mut Vec<u8>, page: &PageRecord) {
    put_u32(out, page.id.0 as usize);
    put_bytes(out, page.name.as_bytes());
    put_f64(out, page.width_mm);
    put_f64(out, page.height_mm);
    put_bytes(out, page.units.id().as_bytes());
    out.extend_from_slice(&page.paper);
    put_u32(out, page.dpi as usize);
    put_u32(out, page.frames.len());
    for frame in &page.frames {
        put_frame(out, frame);
    }
    put_u32(out, page.furniture.len());
    for f in &page.furniture {
        put_furniture(out, f);
    }
}

fn page(r: &mut Reader) -> Option<PageRecord> {
    Some(PageRecord {
        id: PageId(r.u32()?),
        name: string(r)?,
        width_mm: r.f64()?,
        height_mm: r.f64()?,
        units: PageUnits::from_id(&string(r)?)?,
        paper: r.take()?,
        dpi: r.u32()?,
        frames: (0..count(r)?).map(|_| frame(r)).collect::<Option<_>>()?,
        furniture: (0..count(r)?)
            .map(|_| furniture(r))
            .collect::<Option<_>>()?,
    })
}

/// The image of the atlas holds the maps, the map styles, the custom
/// projections, the pages with their frames and furniture, and the layout
/// grid. Of the counters of the IDs, it holds only the counter of the map
/// styles. Many maps hold the same layer style, so the image holds each
/// distinct style text one time, and a layer style is the index of its text.
fn put_atlas(out: &mut Vec<u8>, atlas: &Atlas) {
    let mut index = HashMap::new();
    let mut distinct = Vec::new();
    let all = (atlas.map_styles.iter().flat_map(|s| s.styles.values()))
        .chain(atlas.maps.iter().flat_map(|m| m.styles.values()));
    for text in all {
        index.entry(text.as_str()).or_insert_with(|| {
            distinct.push(text);
            distinct.len() - 1
        });
    }
    put_u32(out, distinct.len());
    for text in distinct {
        put_bytes(out, text.as_bytes());
    }
    let put_styles = |out: &mut Vec<u8>, styles: &BTreeMap<LayerId, String>| {
        put_u32(out, styles.len());
        for (layer, text) in styles {
            put_u32(out, layer.0 as usize);
            put_u32(out, index[text.as_str()]);
        }
    };
    put_u32(out, atlas.maps.len());
    for map in &atlas.maps {
        put_u32(out, map.id.0 as usize);
        put_bytes(out, map.name.as_bytes());
        put_bytes(out, map.projection.as_bytes());
        put_optional_id(out, map.style.map(|s| s.0));
        put_layers(out, &map.hidden);
        put_layers(out, &map.shown);
        put_styles(out, &map.styles);
        put_texts(out, &map.labels);
    }
    put_u32(out, atlas.map_styles.len());
    for style in &atlas.map_styles {
        put_u32(out, style.id.0 as usize);
        put_bytes(out, style.name.as_bytes());
        put_layers(out, &style.hidden);
        put_styles(out, &style.styles);
        put_texts(out, &style.labels);
    }
    put_u32(out, atlas.next_map_style_id as usize);
    put_u32(out, atlas.presets.len());
    for preset in &atlas.presets {
        put_bytes(out, preset.name.as_bytes());
        put_bytes(out, preset.projection.as_bytes());
    }
    put_u32(out, atlas.pages.len());
    for page in &atlas.pages {
        put_page(out, page);
    }
    put_bytes(out, atlas.grid.to_json().as_bytes());
}

type AtlasImage = (
    Vec<MapRecord>,
    Vec<PageRecord>,
    Vec<ProjectionPreset>,
    LayoutGrid,
    Vec<MapStyleRecord>,
    u32,
);

fn atlas(r: &mut Reader) -> Option<AtlasImage> {
    let distinct: Vec<String> = (0..count(r)?).map(|_| string(r)).collect::<Option<_>>()?;
    let styles = |r: &mut Reader| -> Option<BTreeMap<LayerId, String>> {
        (0..count(r)?)
            .map(|_| Some((LayerId(r.u32()?), distinct.get(count(r)?)?.clone())))
            .collect()
    };
    let mut maps = Vec::new();
    for _ in 0..count(r)? {
        maps.push(MapRecord {
            id: MapId(r.u32()?),
            name: string(r)?,
            projection: string(r)?,
            style: optional_id(r)?.map(MapStyleId),
            hidden: layers(r)?,
            shown: layers(r)?,
            styles: styles(r)?,
            labels: texts(r)?,
        });
    }
    let mut map_styles = Vec::new();
    for _ in 0..count(r)? {
        map_styles.push(MapStyleRecord {
            id: MapStyleId(r.u32()?),
            name: string(r)?,
            hidden: layers(r)?,
            styles: styles(r)?,
            labels: texts(r)?,
        });
    }
    let next_style = r.u32()?;
    let presets = (0..count(r)?)
        .map(|_| {
            Some(ProjectionPreset {
                name: string(r)?,
                projection: string(r)?,
            })
        })
        .collect::<Option<_>>()?;
    let pages = (0..count(r)?).map(|_| page(r)).collect::<Option<_>>()?;
    let grid = LayoutGrid::from_json(&string(r)?)?;
    let image = (maps, pages, presets, grid, map_styles, next_style);
    r.0.is_empty().then_some(image)
}

fn put_f32(out: &mut Vec<u8>, n: f32) {
    out.extend_from_slice(&n.to_le_bytes());
}

fn f32(r: &mut Reader) -> Option<f32> {
    r.take().map(f32::from_le_bytes)
}

/// The first number of a raster image with a version byte. An image of format
/// 1 starts with the raster ID, and no raster has this ID.
pub(crate) const RASTER_MARKER: u32 = u32::MAX;

/// The version byte of a raster image.
const RASTER_VERSION: u8 = 2;

fn put_raster(out: &mut Vec<u8>, raster: &Raster) {
    put_u32(out, RASTER_MARKER as usize);
    out.push(RASTER_VERSION);
    put_u32(out, raster.id.0 as usize);
    put_u32(out, raster.face_size as usize);
    put_bytes(out, raster.unit.as_bytes());
    put_f64(out, raster.value_min);
    put_f64(out, raster.value_max);
    put_u32(out, raster.base as usize);
    put_bytes(out, raster.display.id().as_bytes());
    put_u32(out, raster.stops.len());
    for stop in &raster.stops {
        put_f64(out, stop.value);
        put_flag(out, stop.line.on);
        put_f32(out, stop.line.weight);
        out.extend_from_slice(&stop.line.color);
        put_flag(out, stop.line.darker);
        put_f32(out, stop.line.darken);
    }
    put_u32(out, raster.colors.len());
    for color in &raster.colors {
        out.extend_from_slice(color);
    }
    put_u32(out, raster.names.len());
    for name in &raster.names {
        put_bytes(out, name.as_bytes());
    }
    put_f32(out, raster.opacity);
    put_bytes(out, raster.blend.id().as_bytes());
    let smoothing = &raster.smoothing;
    put_flag(out, smoothing.on);
    put_f32(out, smoothing.feature_size);
    put_f32(out, smoothing.sea_feature_size);
    put_f32(out, smoothing.blend_depth);
    let shade = &raster.hillshade;
    put_flag(out, shade.on);
    put_f32(out, shade.opacity);
    put_flag(out, shade.highlights);
    put_f32(out, shade.azimuth);
    put_f32(out, shade.altitude);
    put_f32(out, shade.exaggeration);
    out.extend_from_slice(&shade.color);
    put_flag(out, raster.rivers);
    put_flag(out, raster.lines);
    put_flag(out, raster.rock.is_some());
    if let Some(rock) = &raster.rock {
        put_u32(out, rock.cell as usize);
        put_bytes(out, rock.lists_text().as_bytes());
    }
}

fn line(r: &mut Reader) -> Option<StopLine> {
    Some(StopLine {
        on: flag(r)?,
        weight: f32(r)?,
        color: r.take()?,
        darker: flag(r)?,
        darken: f32(r)?,
    })
}

/// An unknown display gives bands, and an unknown blend mode blends as
/// normal. Names that are not one for each band give no names. An image of
/// format 1 has no version, and the rock layers are then off.
fn raster(r: &mut Reader) -> Option<Raster> {
    let first = r.u32()?;
    let versioned = first == RASTER_MARKER;
    let id = match versioned {
        true => {
            (r.take::<1>()? == [RASTER_VERSION]).then_some(())?;
            r.u32()?
        }
        false => first,
    };
    let id = RasterId(id);
    let face_size = r.u32()?;
    let unit = string(r)?;
    let (value_min, value_max) = (r.f64()?, r.f64()?);
    let base = u16::try_from(r.u32()?).ok()?;
    let display = RasterDisplay::from_id(&string(r)?).unwrap_or_default();
    let stops = (0..count(r)?)
        .map(|_| {
            Some(Stop {
                value: r.f64()?,
                line: line(r)?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let colors = (0..count(r)?)
        .map(|_| r.take())
        .collect::<Option<Vec<_>>>()?;
    let mut names = (0..count(r)?)
        .map(|_| string(r))
        .collect::<Option<Vec<_>>>()?;
    if names.len() != colors.len() {
        names.clear();
    }
    let opacity = clamp_opacity(f32(r)?);
    let blend = BlendMode::from_id(&string(r)?).unwrap_or_default();
    let smoothing = Smoothing {
        on: flag(r)?,
        feature_size: clamp_feature_size(f32(r)?),
        sea_feature_size: clamp_feature_size(f32(r)?),
        blend_depth: clamp_blend_depth(f32(r)?),
    };
    let hillshade = Hillshade {
        on: flag(r)?,
        opacity: f32(r)?,
        highlights: flag(r)?,
        azimuth: f32(r)?,
        altitude: f32(r)?,
        exaggeration: f32(r)?,
        color: r.take()?,
    }
    .clamped();
    let rivers = flag(r)?;
    let lines = flag(r)?;
    let rock = match versioned && flag(r)? {
        true => Some(RasterRock::parse(r.u32()?, &string(r)?)?),
        false => None,
    };
    r.0.is_empty().then_some(Raster {
        id,
        opacity,
        display,
        blend,
        face_size,
        unit,
        value_min,
        value_max,
        base,
        stops,
        colors,
        names,
        smoothing,
        hillshade,
        rivers,
        lines,
        rock,
    })
}

fn put_image(out: &mut Vec<u8>, image: &Image) {
    put_u32(out, image.id.0 as usize);
    put_u32(out, image.width as usize);
    put_u32(out, image.height as usize);
    put_f32(out, image.opacity);
    put_bytes(out, image.blend.id().as_bytes());
}

/// An unknown blend mode blends as normal.
fn read_image(r: &mut Reader) -> Option<Image> {
    let (id, width, height) = (ImageId(r.u32()?), r.u32()?, r.u32()?);
    let image = Image {
        id,
        width,
        height,
        levels: image_levels(width, height),
        opacity: clamp_opacity(f32(r)?),
        blend: BlendMode::from_id(&string(r)?).unwrap_or_default(),
    };
    r.0.is_empty().then_some(image)
}

const KINDS: [GeometryKind; 3] = [
    GeometryKind::Point,
    GeometryKind::Line,
    GeometryKind::Polygon,
];

/// The kind byte of the image of a raster layer. The ID of the raster comes
/// after it.
const RASTER_KIND: u8 = KINDS.len() as u8;
/// The kind byte of the image of an image layer. The ID of the image comes
/// after it.
const IMAGE_KIND: u8 = RASTER_KIND + 1;

fn put_layer(out: &mut Vec<u8>, position: usize, layer: &Layer) {
    put_u32(out, position);
    put_u32(out, layer.id.0 as usize);
    put_bytes(out, layer.name.as_bytes());
    match layer.kind {
        LayerKind::Vector(kind) => {
            out.push(KINDS.iter().position(|k| *k == kind).expect("a kind") as u8);
        }
        LayerKind::Raster(raster) => {
            out.push(RASTER_KIND);
            put_u32(out, raster.0 as usize);
        }
        LayerKind::Image(image) => {
            out.push(IMAGE_KIND);
            put_u32(out, image.0 as usize);
        }
    }
    put_flag(out, layer.visible);
    put_flag(out, layer.style.is_some());
    put_bytes(out, layer.style.as_deref().unwrap_or_default().as_bytes());
    put_u32(out, layer.fields.len());
    for field in &layer.fields {
        put_bytes(out, field.name.as_bytes());
        let kind = FieldType::ALL.iter().position(|k| *k == field.kind);
        out.push(kind.expect("a field type") as u8);
        put_value(out, &field.default);
    }
    put_u32(out, layer.features.len());
    for feature in &layer.features {
        out.extend_from_slice(feature.uuid().as_bytes());
        put_bytes(out, &encode_geometry(&feature.geometry));
        put_u32(out, feature.attributes.len());
        for (name, value) in &feature.attributes {
            put_bytes(out, name.as_bytes());
            put_value(out, value);
        }
    }
}

fn put_value(out: &mut Vec<u8>, value: &Value) {
    match value {
        Value::Null => out.push(0),
        Value::Bool(b) => out.extend_from_slice(&[1, *b as u8]),
        Value::Number(n) => {
            out.push(2);
            put_f64(out, *n);
        }
        Value::Text(s) => {
            out.push(3);
            put_bytes(out, s.as_bytes());
        }
    }
}

fn value(r: &mut Reader) -> Option<Value> {
    let [tag] = r.take()?;
    Some(match tag {
        0 => Value::Null,
        1 => Value::Bool(r.take::<1>()? == [1]),
        2 => Value::Number(r.f64()?),
        3 => Value::Text(string(r)?),
        _ => return None,
    })
}

/// A layer and its place in the project.
fn layer(r: &mut Reader) -> Option<(usize, Layer)> {
    let position = count(r)?;
    let id = LayerId(r.u32()?);
    let name = string(r)?;
    let kind = match r.take()? {
        [RASTER_KIND] => LayerKind::Raster(RasterId(r.u32()?)),
        [IMAGE_KIND] => LayerKind::Image(ImageId(r.u32()?)),
        [kind] => LayerKind::Vector(*KINDS.get(kind as usize)?),
    };
    let visible = flag(r)?;
    let has_style = flag(r)?;
    let style = string(r)?;
    let style = has_style.then_some(style);
    let fields = (0..count(r)?)
        .map(|_| {
            let name = string(r)?;
            let [kind] = r.take()?;
            Some(Field {
                name,
                kind: *FieldType::ALL.get(kind as usize)?,
                default: value(r)?,
            })
        })
        .collect::<Option<_>>()?;
    let mut features = Vec::new();
    for _ in 0..count(r)? {
        let uuid = Uuid::from_bytes(r.take()?);
        let LayerKind::Vector(kind) = kind else {
            return None;
        };
        let geometry = decode_geometry(bytes(r)?, kind)?;
        let mut attributes = BTreeMap::new();
        for _ in 0..count(r)? {
            let name = string(r)?;
            attributes.insert(name, value(r)?);
        }
        features.push(Feature::with_uuid(uuid, geometry, attributes));
    }
    let layer = Layer {
        id,
        name,
        kind,
        visible,
        fields,
        features,
        style,
    };
    r.0.is_empty().then_some((position, layer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas::{
        EdgeOrientation, LegendEntry, LegendItem, NorthArrowItem, ScaleBarItem, TextItem,
    };
    use crate::{RockLayer, RockList};

    #[test]
    fn an_atlas_image_keeps_the_frames() {
        let mut before = Atlas::new(Units::Metric);
        before.maps[0].hidden.insert(LayerId(3));
        before.maps[0].name = "Wide".into();
        let second_map = before.add_map();
        let text = r#"{"rules":[]}"#.to_string();
        before.maps[0].styles.insert(LayerId(3), text.clone());
        before
            .map_mut(second_map)
            .unwrap()
            .styles
            .insert(LayerId(4), text);
        let classes = r#"[{"name":"Towns"}]"#.to_string();
        before.maps[0].labels.insert(LayerId(3), classes);
        before.maps[0].labels.insert(LayerId(5), "[]".into());
        let first = before.pages[0].id;
        let second = before.add_page(Some(first), 420.0, 297.0, PageUnits::In);
        before.page_mut(second).unwrap().name = "North".into();
        before.page_mut(second).unwrap().paper = [0xf3, 0xef, 0xdf];
        let frame = |shape, graticule: Graticule| FrameRecord {
            id: FrameId(0),
            map: MapId(0),
            shape,
            center: [-12.5, 33.25],
            scale: 25_000_000.0,
            rotation: 271.5,
            neatline: if graticule.on {
                Neatline::default()
            } else {
                Neatline {
                    on: false,
                    color: [0xaa, 0x10, 0x20, 0x40],
                    width: 3.5,
                }
            },
            world_outline: if graticule.on {
                Neatline::world_outline()
            } else {
                Neatline {
                    on: false,
                    color: [0x30, 0x40, 0x50, 0x60],
                    width: 2.25,
                }
            },
            border: Border {
                on: !graticule.on,
                style: crate::atlas::BorderStyle::Graduated,
                width_mm: 3.5,
                stroke: true,
                grid: true,
                ..Border::default()
            },
            frame_break: FrameBreak {
                on: !graticule.on,
                distance_mm: 6.5,
                area: crate::atlas::FrameBreakArea::Features,
                layer: Some(LayerId(3)),
                features: [crate::Uuid::from_u128(9)].into(),
                whole_features: true,
                whole_parts: true,
                graticule: false,
                gap_mm: 2.25,
            },
            graticule,
        };
        let manual = Graticule {
            on: false,
            interval: Some(7.5),
            color: [0x12, 0x34, 0x56, 0x80],
            width: 1.25,
            format: CoordFormat::Decimal,
            parallels: EdgeLabels {
                outside: true,
                orientation: EdgeOrientation::Horizontal,
                ..EdgeLabels::default()
            },
            ..Graticule::default()
        };
        let rect = FrameShape::Rectangle([10.0, 10.0, 200.0, 150.0]);
        let ring = vec![
            [0.0, 0.0],
            [90.0, 0.0],
            [45.0, 20.0],
            [90.0, 60.0],
            [0.0, 60.0],
        ];
        let hole = vec![[5.0, 5.0], [15.0, 5.0], [15.0, 15.0]];
        let polygon = FrameShape::Polygon(vec![ring, hole]);
        before
            .add_frame(second, frame(rect, Graticule::default()))
            .unwrap();
        before.add_frame(second, frame(polygon, manual)).unwrap();

        let linked = before.pages[1].frames[1].id;
        let legend = LegendItem {
            frame: Some(linked),
            entries: [((LayerId(3), "Large".to_string()), LegendEntry::default())].into(),
            ..LegendItem::default()
        };
        let items = [
            Furniture::Text(TextItem::default()),
            Furniture::Legend(legend),
            Furniture::ScaleBar(ScaleBarItem::default()),
            Furniture::NorthArrow(NorthArrowItem {
                frame: Some(linked),
                ..NorthArrowItem::default()
            }),
        ];
        for (i, item) in items.into_iter().enumerate() {
            let rect = [i as f64, 2.0, 30.5, 40.0];
            let page = if i == 0 { first } else { second };
            before.add_furniture(page, rect, item).unwrap();
        }

        before.save_preset("Home", "+proj=laea +lon_0=10 +lat_0=50");
        before.grid = LayoutGrid {
            on: true,
            spacing_mm: 12.5,
            color: [0x10, 0x20, 0x30, 0x80],
        };
        let mut out = Vec::new();
        put_atlas(&mut out, &before);
        let image = atlas(&mut Reader(&out)).unwrap();
        assert_eq!(
            image,
            (
                before.maps.clone(),
                before.pages.clone(),
                before.presets.clone(),
                before.grid.clone(),
                Vec::new(),
                0,
            )
        );
        out.pop();
        assert_eq!(atlas(&mut Reader(&out)), None);
    }

    #[test]
    fn an_atlas_image_keeps_the_map_styles() {
        let mut before = Atlas::new(Units::Metric);
        let second = before.add_map();
        let style = MapStyleRecord {
            id: MapStyleId(0),
            name: "Coast".into(),
            hidden: [LayerId(1), LayerId(4)].into(),
            styles: [(LayerId(2), r#"{"rules":[]}"#.into())].into(),
            labels: [(LayerId(3), "[]".into())].into(),
        };
        let gone = before.add_map_style(style.clone());
        let id = before.add_map_style(style);
        before.remove_map_style(gone);
        before.maps[0].style = Some(id);
        before.maps[0].shown.insert(LayerId(4));
        before.map_mut(second).unwrap().shown.insert(LayerId(1));
        let own = [
            (LayerId(2), r#"{"rules":[]}"#.into()),
            (LayerId(5), "{}".into()),
        ];
        before.map_mut(second).unwrap().styles = own.into();
        let mut out = Vec::new();
        put_atlas(&mut out, &before);
        let image = atlas(&mut Reader(&out)).unwrap();
        assert_eq!(image.0, before.maps);
        assert_eq!(image.4, before.map_styles);
        assert_eq!(image.5, 2);
        out.pop();
        assert_eq!(atlas(&mut Reader(&out)), None);
    }

    #[test]
    fn an_atlas_image_holds_each_layer_style_one_time() {
        let mut before = Atlas::new(Units::Metric);
        let text = format!(r#"{{"rules":[{{"name":"{}"}}]}}"#, "x".repeat(1000));
        for _ in 0..9 {
            before.add_map();
        }
        for map in &mut before.maps {
            map.styles = (0..20).map(|i| (LayerId(i), text.clone())).collect();
        }
        let mut image = Vec::new();
        put_atlas(&mut image, &before);
        // One text, and a layer and an index for each of 200 styles.
        assert!(image.len() < text.len() + 200 * 8 + 1000, "{}", image.len());
        assert_eq!(atlas(&mut Reader(&image)).unwrap().0, before.maps);
    }

    #[test]
    fn an_atlas_image_keeps_the_resolution_of_a_page() {
        let mut before = Atlas::new(Units::Metric);
        before.pages[0].dpi = 96;
        let mut out = Vec::new();
        put_atlas(&mut out, &before);
        assert_eq!(atlas(&mut Reader(&out)).unwrap().1[0].dpi, 96);
    }

    #[test]
    fn a_world_image_keeps_the_seed_the_wind_and_the_rain_shadow() {
        let before = World {
            name: "Aerth".to_string(),
            radius_km: 4321.125,
            units: Units::Imperial,
            seed: 0xDEAD_BEEF,
            wind_deg: 90.0,
            rain_shadow: 0.6,
        };
        let mut out = Vec::new();
        put_world(&mut out, &before);
        assert_eq!(world(&mut Reader(&out)), Some(before));
    }

    #[test]
    fn a_layer_image_keeps_the_visibility() {
        let mut project = Project::new(World::default());
        let id = project.add_layer("Roads".into(), GeometryKind::Line, vec![]);
        project.set_layer_visible(id, false);
        let hidden = project.layer(id).unwrap();
        let mut out = Vec::new();
        put_layer(&mut out, 0, hidden);
        assert_eq!(layer(&mut Reader(&out)), Some((0, hidden.clone())));
        out.pop();
        assert_eq!(layer(&mut Reader(&out)), None);
    }

    #[test]
    fn a_layer_image_keeps_the_style() {
        const STYLE: &str = r#"{"width":2}"#;
        let mut project = Project::new(World::default());
        project.add_layer("Roads".into(), GeometryKind::Line, vec![]);
        project.layers[0].style = Some(STYLE.into());
        let styled = &project.layers[0];
        let mut out = Vec::new();
        put_layer(&mut out, 0, styled);
        assert_eq!(layer(&mut Reader(&out)), Some((0, styled.clone())));
        out.pop();
        assert_eq!(layer(&mut Reader(&out)), None);
    }

    #[test]
    fn a_layer_image_keeps_the_type_and_the_default_of_each_field() {
        let mut project = Project::new(World::default());
        let id = project.add_layer("Towns".into(), GeometryKind::Point, vec![]);
        let fields = [
            Field {
                default: Value::Text("?".into()),
                ..Field::new("name", FieldType::Text)
            },
            Field {
                default: Value::Number(3.0),
                ..Field::new("pop", FieldType::Integer)
            },
            Field::new("area", FieldType::Real),
            Field {
                default: Value::Bool(true),
                ..Field::new("capital", FieldType::Bool)
            },
        ];
        for field in fields {
            assert!(project.add_field(id, field));
        }
        let point = Feature::new(crate::Geometry::Points(vec![]), Default::default());
        assert!(project.add_feature(id, point));
        let towns = project.layer(id).unwrap();
        let mut out = Vec::new();
        put_layer(&mut out, 0, towns);
        assert_eq!(layer(&mut Reader(&out)), Some((0, towns.clone())));
        // An image that ends inside the schema is not valid.
        out.pop();
        assert_eq!(layer(&mut Reader(&out)), None);
    }

    #[test]
    fn the_image_of_a_raster_layer_keeps_the_id_of_its_raster() {
        let mut project = Project::new(World::default());
        project.add_raster("Height".into(), 1000, "m".into(), 0.0, 1.0);
        let id = project.add_raster("Rain".into(), 1000, "mm".into(), 0.0, 5000.0);
        let rain = project.raster_layer(id).unwrap().id;
        project.set_layer_visible(rain, false);
        let hidden = project.layer(rain).unwrap();
        assert_eq!(hidden.kind, LayerKind::Raster(id));
        let mut out = Vec::new();
        put_layer(&mut out, 1, hidden);
        assert_eq!(layer(&mut Reader(&out)), Some((1, hidden.clone())));
    }

    /// A raster with values, an opacity, a display, smoothing, stops, and
    /// band colors that are not the defaults.
    fn rain() -> Raster {
        let mut project = Project::new(World::default());
        let id = project.add_raster("Rain".into(), 1000, "mm".into(), 0.0, 5000.0);
        let rain = project.raster_mut(id).unwrap();
        rain.opacity = 0.375;
        rain.display = RasterDisplay::Grey;
        rain.smoothing = Smoothing {
            on: true,
            feature_size: 3.25,
            sea_feature_size: 5.5,
            blend_depth: 750.0,
        };
        rain.stops = vec![
            Stop {
                value: 0.0,
                line: StopLine::default(),
            },
            Stop {
                value: 250.5,
                line: StopLine {
                    on: true,
                    weight: 2.5,
                    color: [10, 11, 12],
                    darker: true,
                    darken: 0.25,
                },
            },
            Stop {
                value: 5000.0,
                line: StopLine::default(),
            },
        ];
        rain.colors = vec![[1, 2, 3], [4, 5, 6]];
        rain.rivers = false;
        rain.lines = false;
        rain.clone()
    }

    #[test]
    fn a_raster_image_keeps_the_values_and_the_opacity() {
        let mut rain = rain();
        rain.hillshade = Hillshade {
            on: true,
            opacity: 0.375,
            highlights: false,
            azimuth: 45.0,
            altitude: 60.0,
            exaggeration: 3.0,
            color: [30, 60, 90],
        };
        rain.blend = BlendMode::SoftLight;
        let mut out = Vec::new();
        put_raster(&mut out, &rain);
        assert_eq!(raster(&mut Reader(&out)), Some(rain.clone()));
        out.pop();
        assert_eq!(raster(&mut Reader(&out)), None);
    }

    #[test]
    fn an_undo_image_keeps_the_band_colors() {
        let mut rain = rain();
        rain.colors = vec![[255, 0, 128], [7, 7, 7]];
        let mut out = Vec::new();
        put_raster(&mut out, &rain);
        assert_eq!(raster(&mut Reader(&out)).unwrap().colors, rain.colors);
    }

    #[test]
    fn an_undo_image_keeps_the_band_names() {
        let mut rain = rain();
        rain.colors = vec![[255, 0, 128], [7, 7, 7]];
        rain.names = vec!["Dry".into(), String::new()];
        let mut out = Vec::new();
        put_raster(&mut out, &rain);
        assert_eq!(raster(&mut Reader(&out)), Some(rain.clone()));
        // An image that ends early is not valid.
        out.pop();
        assert_eq!(raster(&mut Reader(&out)), None);
    }

    #[test]
    fn an_undo_image_keeps_the_rock() {
        let mut rain = rain();
        let list = |number, thickness| RockList {
            number,
            seed: 77,
            variation: 1.0 / 3.0,
            layers: vec![
                RockLayer {
                    thickness,
                    hardness: 0.05,
                },
                RockLayer {
                    thickness: 0.0,
                    hardness: 1.0,
                },
            ],
        };
        rain.rock = Some(RasterRock {
            cell: 4,
            current: 2,
            lists: vec![list(1, 260.1), list(2, 340.0)],
        });
        let mut out = Vec::new();
        put_raster(&mut out, &rain);
        assert_eq!(out[..5], [255, 255, 255, 255, 2]);
        assert_eq!(raster(&mut Reader(&out)), Some(rain.clone()));
        for end in 0..out.len() {
            assert_eq!(raster(&mut Reader(&out[..end])), None, "{end} bytes");
        }
        // A version that this code does not know.
        out[4] = 3;
        assert_eq!(raster(&mut Reader(&out)), None);
    }

    /// The image that an app of format 1 wrote for `rain` with other names, a
    /// blend mode, and rivers.
    const FORMAT_1_IMAGE: &str = "\
00000000e8030000020000006d6d0000000000000000000000000088b34000000000040000006772\
6579030000000000000000000000000000803f282828000000003f0000000000506f400100002040\
0a0b0c010000803e000000000088b340000000803f282828000000003f0200000001020304050602\
00000003000000447279030000005765740000c03e0a000000736f66742d6c696768740100005040\
0000b04000803b44000000003f0100809d43000034420000803f0000000100";

    #[test]
    fn a_raster_image_of_format_1_has_the_rock_off() {
        let image: Vec<u8> = (0..FORMAT_1_IMAGE.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&FORMAT_1_IMAGE[i..i + 2], 16).unwrap())
            .collect();
        let mut want = rain();
        want.names = vec!["Dry".into(), "Wet".into()];
        want.blend = BlendMode::SoftLight;
        want.rivers = true;
        assert_eq!(raster(&mut Reader(&image)), Some(want));
        for end in 0..image.len() {
            assert_eq!(raster(&mut Reader(&image[..end])), None, "{end} bytes");
        }
    }
}
