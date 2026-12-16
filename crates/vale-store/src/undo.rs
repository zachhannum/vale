//! The undo log of the project file.
//!
//! A step is one edit. It holds an image of each record and each raster tile
//! that the edit changed, from before the edit. An undo swaps each image with
//! the record or the tile in the file, so the step then holds the images from
//! after the edit, and a redo swaps them back. A record is the world, one
//! raster, one image, one layer with its features, the atlas, or the
//! collections. The step of a new raster layer or of a removed one holds
//! the image of the layer and the image of the raster. The same is true of an image layer. A step does not hold the tiles of an
//! image, because they do not change. They stay in the file while a step
//! holds the record of the image.

use std::collections::BTreeMap;
use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use rusqlite::{OptionalExtension, Transaction, params};

use crate::atlas::{
    Atlas, Border, CoordFormat, DEFAULT_DPI, EdgeLabels, FrameBreak, FrameId, FrameRecord,
    FrameShape, Furniture, FurnitureId, FurnitureRecord, Graticule, LayoutGrid, MapId, MapRecord,
    MapStyleId, MapStyleRecord, Neatline, PageId, PageRecord, PageUnits, ProjectionPreset,
    encode_rings, read_rings,
};
use crate::gpkg::{
    Reader, StoreError, TileKey, V13Stop, corrupt, decode_geometry, encode_geometry,
    remove_image_tiles, v14_bands,
};
use crate::tile;
use crate::{
    BlendMode, Collection, CollectionId, Feature, Field, FieldType, GeometryKind, Hillshade, Image,
    ImageId, Layer, LayerId, LayerKind, Project, Raster, RasterDisplay, RasterId, Rgba, Smoothing,
    Stop, StopLine, Units, Uuid, Value, World, clamp_blend_depth, clamp_feature_size,
    clamp_opacity, infer_fields,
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

/// The log tables.
pub(crate) fn v3(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE vale_undo_step (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           redo INTEGER NOT NULL,
           bytes INTEGER NOT NULL);
         CREATE TABLE vale_undo_record (
           step_id INTEGER NOT NULL REFERENCES vale_undo_step(id),
           kind TEXT NOT NULL,
           id INTEGER NOT NULL,
           data BLOB,
           PRIMARY KEY (step_id, kind, id));
         CREATE TABLE vale_undo_tile (
           step_id INTEGER NOT NULL REFERENCES vale_undo_step(id),
           raster_id INTEGER NOT NULL,
           level INTEGER NOT NULL,
           face INTEGER NOT NULL,
           tile_column INTEGER NOT NULL,
           tile_row INTEGER NOT NULL,
           data BLOB,
           PRIMARY KEY (step_id, raster_id, level, face, tile_column, tile_row));
         INSERT INTO gpkg_contents (table_name, data_type, identifier)
           VALUES ('vale_undo_step', 'vale', 'vale_undo_step'),
                  ('vale_undo_record', 'vale', 'vale_undo_record'),
                  ('vale_undo_tile', 'vale', 'vale_undo_tile');
         INSERT INTO gpkg_extensions
           SELECT table_name, NULL, 'vale_project', 'Records of the Vale app', 'read-write'
           FROM gpkg_contents WHERE table_name GLOB 'vale_undo_*';",
    )
}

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

/// Adds the columns of the selection from before and from after a step.
/// A step of an older file has no selection.
pub(crate) fn v36(tx: &Transaction) -> rusqlite::Result<()> {
    for column in ["before_selection", "after_selection"] {
        let count: i64 = tx.query_row(
            "SELECT count(*) FROM pragma_table_info('vale_undo_step') WHERE name = ?1",
            [column],
            |r| r.get(0),
        )?;
        if count == 0 {
            tx.execute_batch(&format!(
                "ALTER TABLE vale_undo_step ADD COLUMN {column} BLOB"
            ))?;
        }
    }
    Ok(())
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

/// Ends the step of an edit. A step with no image goes, and the redo steps
/// stay. Any other step makes the redo steps invalid.
pub(crate) fn end(tx: &Transaction, step: i64, limit: u64) -> Result<(), StoreError> {
    let empty: bool = tx.query_row(
        "SELECT NOT EXISTS (SELECT 1 FROM vale_undo_record WHERE step_id = ?1)
           AND NOT EXISTS (SELECT 1 FROM vale_undo_tile WHERE step_id = ?1)",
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
        "DELETE FROM vale_undo_record; DELETE FROM vale_undo_tile; DELETE FROM vale_undo_step;",
    )?;
    remove_image_tiles(tx)?;
    Ok(())
}

fn remove(tx: &Transaction, step: i64) -> Result<(), StoreError> {
    tx.execute("DELETE FROM vale_undo_record WHERE step_id = ?1", [step])?;
    tx.execute("DELETE FROM vale_undo_tile WHERE step_id = ?1", [step])?;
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

/// A collection of an image of version 41: its ID, its name, and its
/// layers in ID order.
type V41Collection = (CollectionId, String, Vec<LayerId>);

/// The collections and the next collection ID of an image of version 41.
fn collections_v41(r: &mut Reader) -> Option<(Vec<V41Collection>, u32)> {
    let next_id = r.u32()?;
    let mut list = Vec::new();
    for _ in 0..count(r)? {
        let id = CollectionId(r.u32()?);
        let name = string(r)?;
        let layers = read_ids(r)?.into_iter().map(LayerId).collect();
        list.push((id, name, layers));
    }
    Some((list, next_id))
}

/// What the conversion of an image of version 41 needs from the file.
pub(crate) struct V41Collections<'a> {
    pub world: CollectionId,
    pub world_name: &'a str,
    /// The layers of the file in the order of the layer records.
    pub order: &'a [LayerId],
    /// The checked collections that the conversion gives the file.
    pub globe: &'a [CollectionId],
    pub maps: &'a BTreeMap<MapId, Vec<CollectionId>>,
}

/// Converts each image of the collections of version 41 to the current
/// encoding. World holds each layer of the file in the order of the layer
/// records, and then each other layer of the image. Each collection keeps
/// its layers in that order. The globe and the maps have the stacks that
/// the conversion gives the file.
pub(crate) fn v42(tx: &Transaction, file: &V41Collections) -> rusqlite::Result<()> {
    let rows: Vec<(i64, u32, Vec<u8>)> = tx
        .prepare(
            "SELECT step_id, id, data FROM vale_undo_record WHERE kind = ?1 AND data IS NOT NULL",
        )?
        .query_map([COLLECTIONS], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (step, id, blob) in rows {
        let old = unpack(&blob).and_then(|payload| collections_v41(&mut Reader(&payload)));
        let Some((old, next_id)) = old else {
            // A damaged image goes. The rest of its step stays.
            tx.execute(
                "DELETE FROM vale_undo_record WHERE step_id = ?1 AND kind = ?2 AND id = ?3",
                params![step, COLLECTIONS, id],
            )?;
            continue;
        };
        let place = |l: &LayerId| file.order.iter().position(|o| o == l).unwrap_or(usize::MAX);
        let mut world = file.order.to_vec();
        let mut list = Vec::new();
        for (id, name, mut layers) in old {
            // A stable sort keeps the layers that the file lacks in ID order.
            layers.sort_by_key(place);
            for layer in &layers {
                if !world.contains(layer) {
                    world.push(*layer);
                }
            }
            list.push(Collection { id, name, layers });
        }
        list.insert(
            0,
            Collection {
                id: file.world,
                name: file.world_name.to_owned(),
                layers: world,
            },
        );
        let globe: Vec<CollectionId> = (file.globe.iter().copied())
            .filter(|g| list.iter().any(|c| c.id == *g))
            .collect();
        let mut out = Vec::new();
        let next_id = next_id.max(file.world.0 + 1);
        put_collections_image(&mut out, next_id, &list, &globe, file.maps);
        tx.execute(
            "UPDATE vale_undo_record SET data = ?4 WHERE step_id = ?1 AND kind = ?2 AND id = ?3",
            params![step, COLLECTIONS, id, pack(&out)],
        )?;
    }
    Ok(())
}

fn put_world(out: &mut Vec<u8>, world: &World) {
    put_bytes(out, world.name.as_bytes());
    put_f64(out, world.radius_km);
    put_bytes(out, world.units.id().as_bytes());
    out.extend_from_slice(&world.seed.to_le_bytes());
    put_f64(out, world.wind_deg);
    put_f64(out, world.rain_shadow);
}

/// An image from format version 3 ends after the radius, and its world has
/// metric units. An image from format version 4 ends after the units. The
/// seed of each is zero. An image from a format version before 32 ends after
/// the seed, and its world has a west wind and no rain shadow.
fn world(r: &mut Reader) -> Option<World> {
    Some(World {
        name: string(r)?,
        radius_km: r.f64()?,
        units: match r.0.is_empty() {
            true => Units::Metric,
            false => Units::from_id(&string(r)?)?,
        },
        seed: if r.0.is_empty() { 0 } else { r.u32()? },
        wind_deg: if r.0.is_empty() { 270.0 } else { r.f64()? },
        rain_shadow: if r.0.is_empty() { 0.0 } else { r.f64()? },
    })
}

/// The image of the atlas holds the maps, the pages, the custom
/// projections, the style overrides of an older file and the label classes
/// of the maps, the
/// furniture of the pages, and the map styles. Of the counters of the IDs,
/// it holds only the counter of the map styles. An image that ends after the
/// projections has no overrides. An image that ends after the overrides has
/// no label classes. An image that ends after the label classes has no
/// furniture. An image that ends after the furniture has white paper, and
/// frames with no border. An image that ends after the borders has the
/// default layout grid. An image that ends after the layout grid has no map
/// styles. An image that ends after the resolutions has the default world
/// outlines. An image that ends after the world outlines has no frame breaks.
fn put_atlas(out: &mut Vec<u8>, atlas: &Atlas) {
    put_u32(out, atlas.maps.len());
    for map in &atlas.maps {
        put_u32(out, map.id.0 as usize);
        put_bytes(out, map.name.as_bytes());
        put_bytes(out, map.projection.as_bytes());
        put_u32(out, map.hidden.len());
        for layer in &map.hidden {
            put_u32(out, layer.0 as usize);
        }
    }
    put_u32(out, atlas.pages.len());
    for page in &atlas.pages {
        put_u32(out, page.id.0 as usize);
        put_bytes(out, page.name.as_bytes());
        put_f64(out, page.width_mm);
        put_f64(out, page.height_mm);
        put_bytes(out, page.units.id().as_bytes());
        put_u32(out, page.frames.len());
        for frame in &page.frames {
            put_u32(out, frame.id.0 as usize);
            put_u32(out, frame.map.0 as usize);
            put_bytes(out, frame.shape.kind_id().as_bytes());
            out.extend_from_slice(&encode_rings(&frame.shape.rings()));
            put_f64(out, frame.center[0]);
            put_f64(out, frame.center[1]);
            put_f64(out, frame.scale);
            put_f64(out, frame.rotation);
            let graticule = &frame.graticule;
            out.push(graticule.on as u8);
            match graticule.interval {
                Some(interval) => {
                    out.push(1);
                    put_f64(out, interval);
                }
                None => out.push(0),
            }
            out.extend_from_slice(&graticule.color[..3]);
            put_f64(out, graticule.width);
            put_bytes(out, graticule.format.id().as_bytes());
            put_bytes(out, graticule.meridians.to_json().as_bytes());
            put_bytes(out, graticule.parallels.to_json().as_bytes());
            let neatline = &frame.neatline;
            out.push(neatline.on as u8);
            out.extend_from_slice(&neatline.color[..3]);
            put_f64(out, neatline.width);
        }
    }
    put_u32(out, atlas.presets.len());
    for preset in &atlas.presets {
        put_bytes(out, preset.name.as_bytes());
        put_bytes(out, preset.projection.as_bytes());
    }
    let overrides: Vec<_> = (atlas.maps.iter())
        .flat_map(|m| {
            m.legacy_overrides
                .iter()
                .map(move |(layer, text)| (m.id, layer, text))
        })
        .collect();
    put_u32(out, overrides.len());
    for (map, layer, text) in overrides {
        put_u32(out, map.0 as usize);
        put_u32(out, layer.0 as usize);
        put_bytes(out, text.as_bytes());
    }
    let labels: Vec<_> = (atlas.maps.iter())
        .flat_map(|m| {
            m.labels
                .iter()
                .map(move |(layer, text)| (m.id, layer, text))
        })
        .collect();
    put_u32(out, labels.len());
    for (map, layer, text) in labels {
        put_u32(out, map.0 as usize);
        put_u32(out, layer.0 as usize);
        put_bytes(out, text.as_bytes());
    }
    let furniture: Vec<_> = (atlas.pages.iter())
        .flat_map(|p| p.furniture.iter().map(move |f| (p.id, f)))
        .collect();
    put_u32(out, furniture.len());
    for (page, f) in furniture {
        put_u32(out, page.0 as usize);
        put_u32(out, f.id.0 as usize);
        for x in f.rect {
            put_f64(out, x);
        }
        put_bytes(out, f.item.kind_id().as_bytes());
        match f.item.frame() {
            Some(frame) => {
                out.push(1);
                put_u32(out, frame.0 as usize);
            }
            None => out.push(0),
        }
        put_bytes(out, f.item.to_json().as_bytes());
    }
    put_u32(out, atlas.pages.len());
    for page in &atlas.pages {
        put_u32(out, page.id.0 as usize);
        out.extend_from_slice(&page.paper);
    }
    let frames: Vec<_> = atlas.pages.iter().flat_map(|p| &p.frames).collect();
    put_u32(out, frames.len());
    for frame in &frames {
        put_u32(out, frame.id.0 as usize);
        put_bytes(out, frame.border.to_json().as_bytes());
    }
    put_bytes(out, atlas.grid.to_json().as_bytes());
    // The alpha of the graticule and the neatline of each frame.
    put_u32(out, frames.len());
    for frame in frames {
        put_u32(out, frame.id.0 as usize);
        out.push(frame.graticule.color[3]);
        out.push(frame.neatline.color[3]);
    }
    put_map_styles(out, atlas);
    put_resolutions(out, atlas);
    put_world_outlines(out, atlas);
    put_frame_breaks(out, atlas);
}

/// The frame break of each frame.
fn put_frame_breaks(out: &mut Vec<u8>, atlas: &Atlas) {
    let frames: Vec<_> = atlas.pages.iter().flat_map(|p| &p.frames).collect();
    put_u32(out, frames.len());
    for frame in frames {
        put_u32(out, frame.id.0 as usize);
        put_bytes(out, frame.frame_break.to_json().as_bytes());
    }
}

/// The world outline of each frame.
fn put_world_outlines(out: &mut Vec<u8>, atlas: &Atlas) {
    let frames: Vec<_> = atlas.pages.iter().flat_map(|p| &p.frames).collect();
    put_u32(out, frames.len());
    for frame in frames {
        put_u32(out, frame.id.0 as usize);
        let outline = &frame.world_outline;
        out.push(outline.on as u8);
        out.extend_from_slice(&outline.color);
        put_f64(out, outline.width);
    }
}

/// The resolution of each page.
fn put_resolutions(out: &mut Vec<u8>, atlas: &Atlas) {
    put_u32(out, atlas.pages.len());
    for page in &atlas.pages {
        put_u32(out, page.id.0 as usize);
        put_u32(out, page.dpi as usize);
    }
}

fn opaque([r, g, b]: [u8; 3]) -> Rgba {
    [r, g, b, 255]
}

/// The map styles, the counter of their IDs, and the map style, the `shown`
/// set, and the layer styles of each map. Many maps hold the same layer
/// style, so the image holds each distinct style text one time, and a layer
/// style is the index of its text.
fn put_map_styles(out: &mut Vec<u8>, atlas: &Atlas) {
    let mut index = std::collections::HashMap::new();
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
    let put_layers = |out: &mut Vec<u8>, layers: &std::collections::BTreeSet<LayerId>| {
        put_u32(out, layers.len());
        for layer in layers {
            put_u32(out, layer.0 as usize);
        }
    };
    let put_texts = |out: &mut Vec<u8>, texts: &std::collections::BTreeMap<LayerId, String>| {
        put_u32(out, texts.len());
        for (layer, text) in texts {
            put_u32(out, layer.0 as usize);
            put_bytes(out, text.as_bytes());
        }
    };
    let put_styles = |out: &mut Vec<u8>, styles: &std::collections::BTreeMap<LayerId, String>| {
        put_u32(out, styles.len());
        for (layer, text) in styles {
            put_u32(out, layer.0 as usize);
            put_u32(out, index[text.as_str()]);
        }
    };
    put_u32(out, atlas.map_styles.len());
    for style in &atlas.map_styles {
        put_u32(out, style.id.0 as usize);
        put_bytes(out, style.name.as_bytes());
        put_layers(out, &style.hidden);
        put_styles(out, &style.styles);
        put_texts(out, &style.labels);
    }
    put_u32(out, atlas.next_map_style_id as usize);
    put_u32(out, atlas.maps.len());
    for map in &atlas.maps {
        put_u32(out, map.id.0 as usize);
        match map.style {
            Some(style) => {
                out.push(1);
                put_u32(out, style.0 as usize);
            }
            None => out.push(0),
        }
        put_layers(out, &map.shown);
        put_styles(out, &map.styles);
    }
}

fn flag(r: &mut Reader) -> Option<bool> {
    match r.take::<1>()? {
        [0] => Some(false),
        [1] => Some(true),
        _ => None,
    }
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
    let mut maps = Vec::new();
    for _ in 0..count(r)? {
        let id = MapId(r.u32()?);
        let name = string(r)?;
        let projection = string(r)?;
        let mut hidden = std::collections::BTreeSet::new();
        for _ in 0..count(r)? {
            hidden.insert(LayerId(r.u32()?));
        }
        maps.push(MapRecord {
            id,
            name,
            projection,
            style: None,
            hidden,
            shown: std::collections::BTreeSet::new(),
            styles: std::collections::BTreeMap::new(),
            legacy_overrides: std::collections::BTreeMap::new(),
            labels: std::collections::BTreeMap::new(),
        });
    }
    let mut pages = Vec::new();
    for _ in 0..count(r)? {
        let id = PageId(r.u32()?);
        let name = string(r)?;
        let (width_mm, height_mm) = (r.f64()?, r.f64()?);
        let units = PageUnits::from_id(&string(r)?)?;
        let mut frames = Vec::new();
        for _ in 0..count(r)? {
            let id = FrameId(r.u32()?);
            let map = MapId(r.u32()?);
            let kind = string(r)?;
            let shape = FrameShape::from_rings(&kind, read_rings(r)?)?;
            frames.push(FrameRecord {
                id,
                map,
                shape,
                center: [r.f64()?, r.f64()?],
                scale: r.f64()?,
                rotation: r.f64()?,
                graticule: Graticule {
                    on: flag(r)?,
                    interval: if flag(r)? { Some(r.f64()?) } else { None },
                    color: opaque(r.take::<3>()?),
                    width: r.f64()?,
                    format: CoordFormat::from_id(&string(r)?)?,
                    meridians: EdgeLabels::from_json(&string(r)?)?,
                    parallels: EdgeLabels::from_json(&string(r)?)?,
                },
                neatline: Neatline {
                    on: flag(r)?,
                    color: opaque(r.take::<3>()?),
                    width: r.f64()?,
                },
                world_outline: Neatline::world_outline(),
                border: Border::default(),
                frame_break: FrameBreak::default(),
            });
        }
        pages.push(PageRecord {
            id,
            name,
            width_mm,
            height_mm,
            units,
            paper: [0xff, 0xff, 0xff],
            dpi: DEFAULT_DPI,
            frames,
            furniture: Vec::new(),
        });
    }
    let mut presets = Vec::new();
    for _ in 0..count(r)? {
        presets.push(ProjectionPreset {
            name: string(r)?,
            projection: string(r)?,
        });
    }
    if !r.0.is_empty() {
        for _ in 0..count(r)? {
            let id = MapId(r.u32()?);
            let layer = LayerId(r.u32()?);
            let text = string(r)?;
            let map = maps.iter_mut().find(|m| m.id == id)?;
            map.legacy_overrides.insert(layer, text);
        }
    }
    if !r.0.is_empty() {
        for _ in 0..count(r)? {
            let id = MapId(r.u32()?);
            let layer = LayerId(r.u32()?);
            let text = string(r)?;
            let map = maps.iter_mut().find(|m| m.id == id)?;
            map.labels.insert(layer, text);
        }
    }
    if !r.0.is_empty() {
        for _ in 0..count(r)? {
            let page = PageId(r.u32()?);
            let id = FurnitureId(r.u32()?);
            let rect = [r.f64()?, r.f64()?, r.f64()?, r.f64()?];
            let kind = string(r)?;
            let frame = if flag(r)? {
                Some(FrameId(r.u32()?))
            } else {
                None
            };
            let item = Furniture::from_json(&kind, &string(r)?, frame)?;
            let page = pages.iter_mut().find(|p| p.id == page)?;
            page.furniture.push(FurnitureRecord { id, rect, item });
        }
    }
    if !r.0.is_empty() {
        for _ in 0..count(r)? {
            let id = PageId(r.u32()?);
            let paper = r.take::<3>()?;
            pages.iter_mut().find(|p| p.id == id)?.paper = paper;
        }
        for _ in 0..count(r)? {
            let id = FrameId(r.u32()?);
            let border = Border::from_json(&string(r)?)?;
            let mut frames = pages.iter_mut().flat_map(|p| &mut p.frames);
            let frame = frames.find(|f| f.id == id)?;
            frame.border = border;
        }
    }
    let mut grid = LayoutGrid::default();
    if !r.0.is_empty() {
        grid = LayoutGrid::from_json(&string(r)?)?;
    }
    if !r.0.is_empty() {
        for _ in 0..count(r)? {
            let id = FrameId(r.u32()?);
            let [graticule, neatline] = r.take::<2>()?;
            let mut frames = pages.iter_mut().flat_map(|p| &mut p.frames);
            let frame = frames.find(|f| f.id == id)?;
            frame.graticule.color[3] = graticule;
            frame.neatline.color[3] = neatline;
        }
    }
    let (mut styles, mut next_style) = (Vec::new(), 0);
    if !r.0.is_empty() {
        let distinct: Vec<String> = (0..count(r)?).map(|_| string(r)).collect::<Option<_>>()?;
        let styles_of = |r: &mut Reader| -> Option<std::collections::BTreeMap<LayerId, String>> {
            (0..count(r)?)
                .map(|_| Some((LayerId(r.u32()?), distinct.get(count(r)?)?.clone())))
                .collect()
        };
        let layers = |r: &mut Reader| -> Option<std::collections::BTreeSet<LayerId>> {
            (0..count(r)?).map(|_| Some(LayerId(r.u32()?))).collect()
        };
        let texts = |r: &mut Reader| -> Option<std::collections::BTreeMap<LayerId, String>> {
            (0..count(r)?)
                .map(|_| Some((LayerId(r.u32()?), string(r)?)))
                .collect()
        };
        for _ in 0..count(r)? {
            styles.push(MapStyleRecord {
                id: MapStyleId(r.u32()?),
                name: string(r)?,
                hidden: layers(r)?,
                styles: styles_of(r)?,
                labels: texts(r)?,
            });
        }
        next_style = r.u32()?;
        for _ in 0..count(r)? {
            let id = MapId(r.u32()?);
            let style = if flag(r)? {
                Some(MapStyleId(r.u32()?))
            } else {
                None
            };
            let shown = layers(r)?;
            let own = styles_of(r)?;
            let map = maps.iter_mut().find(|m| m.id == id)?;
            (map.style, map.shown, map.styles) = (style, shown, own);
        }
    }
    if !r.0.is_empty() {
        for _ in 0..count(r)? {
            let id = PageId(r.u32()?);
            let dpi = r.u32()?;
            pages.iter_mut().find(|p| p.id == id)?.dpi = dpi;
        }
    }
    if !r.0.is_empty() {
        for _ in 0..count(r)? {
            let id = FrameId(r.u32()?);
            let outline = Neatline {
                on: flag(r)?,
                color: r.take::<4>()?,
                width: r.f64()?,
            };
            let mut frames = pages.iter_mut().flat_map(|p| &mut p.frames);
            frames.find(|f| f.id == id)?.world_outline = outline;
        }
    }
    if !r.0.is_empty() {
        for _ in 0..count(r)? {
            let id = FrameId(r.u32()?);
            let frame_break = FrameBreak::from_json(&string(r)?)?;
            let mut frames = pages.iter_mut().flat_map(|p| &mut p.frames);
            frames.find(|f| f.id == id)?.frame_break = frame_break;
        }
    }
    let image = (maps, pages, presets, grid, styles, next_style);
    r.0.is_empty().then_some(image)
}

/// The raster images of the log get one color for each band, as the
/// rasters of the file do.
pub(crate) fn v14(tx: &Transaction) -> rusqlite::Result<()> {
    let rows: Vec<(i64, u32, Vec<u8>)> = tx
        .prepare(
            "SELECT step_id, id, data FROM vale_undo_record
             WHERE kind = ?1 AND data IS NOT NULL",
        )?
        .query_map([RASTER], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let mut update = tx.prepare(
        "UPDATE vale_undo_record SET data = ?4 WHERE step_id = ?1 AND kind = ?2 AND id = ?3",
    )?;
    let mut steps = std::collections::BTreeSet::new();
    for (step, id, blob) in rows {
        // A damaged image stays, and an undo of its step gives an error.
        let payload = unpack(&blob);
        let Some(old) = payload.and_then(|p| raster_v13(&mut Reader(&p))) else {
            continue;
        };
        let mut out = Vec::new();
        put_raster(&mut out, &old);
        update.execute(params![step, RASTER, id, pack(&out)])?;
        steps.insert(step);
    }
    for step in steps {
        measure(tx, step)?;
    }
    Ok(())
}

fn put_raster(out: &mut Vec<u8>, raster: &Raster) {
    put_u32(out, raster.id.0 as usize);
    put_u32(out, raster.face_size as usize);
    put_bytes(out, raster.unit.as_bytes());
    put_f64(out, raster.value_min);
    put_f64(out, raster.value_max);
    put_u32(out, raster.base as usize);
    out.extend_from_slice(&raster.opacity.to_le_bytes());
    put_bytes(out, raster.display.id().as_bytes());
    put_u32(out, raster.stops.len());
    for stop in &raster.stops {
        put_f64(out, stop.value);
        out.push(stop.line.on as u8);
        out.extend_from_slice(&stop.line.weight.to_le_bytes());
        out.extend_from_slice(&stop.line.color);
        out.push(stop.line.darker as u8);
        out.extend_from_slice(&stop.line.darken.to_le_bytes());
    }
    put_u32(out, raster.colors.len());
    for color in &raster.colors {
        out.extend_from_slice(color);
    }
    out.extend_from_slice(&raster.smoothing.feature_size.to_le_bytes());
    out.push(raster.smoothing.on as u8);
    out.extend_from_slice(&raster.hillshade.opacity.to_le_bytes());
    out.push(raster.hillshade.on as u8);
    out.push(raster.hillshade.highlights as u8);
    out.extend_from_slice(&raster.hillshade.azimuth.to_le_bytes());
    out.extend_from_slice(&raster.hillshade.altitude.to_le_bytes());
    out.extend_from_slice(&raster.hillshade.exaggeration.to_le_bytes());
    out.extend_from_slice(&raster.hillshade.color);
    out.push(raster.rivers as u8);
    out.push(raster.lines as u8);
    put_bytes(out, raster.blend.id().as_bytes());
    put_u32(out, raster.names.len());
    for name in &raster.names {
        put_bytes(out, name.as_bytes());
    }
    out.extend_from_slice(&raster.smoothing.sea_feature_size.to_le_bytes());
    out.extend_from_slice(&raster.smoothing.blend_depth.to_le_bytes());
}

fn put_image(out: &mut Vec<u8>, image: &Image) {
    put_u32(out, image.id.0 as usize);
    put_u32(out, image.width as usize);
    put_u32(out, image.height as usize);
    put_u32(out, image.levels as usize);
    out.extend_from_slice(&image.opacity.to_le_bytes());
    put_bytes(out, image.blend.id().as_bytes());
}

/// An unknown blend mode blends as normal.
fn read_image(r: &mut Reader) -> Option<Image> {
    let image = Image {
        id: ImageId(r.u32()?),
        width: r.u32()?,
        height: r.u32()?,
        levels: r.u32()?,
        opacity: clamp_opacity(f32::from_le_bytes(r.take()?)),
        blend: BlendMode::from_id(&string(r)?).unwrap_or_default(),
    };
    r.0.is_empty().then_some(image)
}

/// A raster image of format version 13 with the stops `old`.
#[cfg(test)]
fn put_raster_v13(out: &mut Vec<u8>, raster: &Raster, old: &[V13Stop]) {
    put_u32(out, raster.id.0 as usize);
    put_u32(out, raster.face_size as usize);
    put_bytes(out, raster.unit.as_bytes());
    put_f64(out, raster.value_min);
    put_f64(out, raster.value_max);
    put_u32(out, raster.base as usize);
    out.extend_from_slice(&raster.opacity.to_le_bytes());
    put_bytes(out, raster.display.id().as_bytes());
    put_u32(out, old.len());
    for stop in old {
        put_f64(out, stop.value);
        out.extend_from_slice(&stop.below);
        out.extend_from_slice(&stop.above);
    }
    for stop in old {
        out.push(stop.line.on as u8);
        out.extend_from_slice(&stop.line.weight.to_le_bytes());
        out.extend_from_slice(&stop.line.color);
        out.push(stop.line.darker as u8);
        out.extend_from_slice(&stop.line.darken.to_le_bytes());
    }
    out.extend_from_slice(&raster.smoothing.feature_size.to_le_bytes());
    out.push(raster.smoothing.on as u8);
}

/// The packed raster image of format version 13 with the stops `old`.
#[cfg(test)]
pub(crate) fn image_v13(raster: &Raster, old: &[V13Stop]) -> Vec<u8> {
    let mut out = Vec::new();
    put_raster_v13(&mut out, raster, old);
    pack(&out)
}

fn line(r: &mut Reader) -> Option<StopLine> {
    let [on]: [u8; 1] = r.take()?;
    let weight = f32::from_le_bytes(r.take()?);
    let color = r.take()?;
    let [darker]: [u8; 1] = r.take()?;
    Some(StopLine {
        on: on != 0,
        weight,
        color,
        darker: darker != 0,
        darken: f32::from_le_bytes(r.take()?),
    })
}

fn smoothing(r: &mut Reader) -> Option<Smoothing> {
    let feature_size = clamp_feature_size(f32::from_le_bytes(r.take()?));
    let [on]: [u8; 1] = r.take()?;
    Some(Smoothing {
        on: on != 0,
        feature_size,
        sea_feature_size: feature_size,
        blend_depth: Smoothing::BLEND_DEPTH_DEFAULT,
    })
}

/// The length of the hillshade at the end of a raster image.
#[cfg(test)]
const HILLSHADE_LEN: usize = 4 + 2 + 3 * 4 + 3;

/// An image of an early build of version 15 ends after the switch, or after
/// the highlights, and gets the defaults of the rest.
fn hillshade(r: &mut Reader) -> Option<Hillshade> {
    let mut h = Hillshade {
        opacity: f32::from_le_bytes(r.take()?),
        ..Hillshade::default()
    };
    let [on]: [u8; 1] = r.take()?;
    h.on = on != 0;
    if !r.0.is_empty() {
        let [highlights]: [u8; 1] = r.take()?;
        h.highlights = highlights != 0;
    }
    if !r.0.is_empty() {
        h.azimuth = f32::from_le_bytes(r.take()?);
        h.altitude = f32::from_le_bytes(r.take()?);
        h.exaggeration = f32::from_le_bytes(r.take()?);
        h.color = r.take()?;
    }
    Some(h.clamped())
}

/// An unknown display gives bands. An image of format version 14 ends after
/// the smoothing, and gets the default hillshade. An image of a version
/// before 17 has no switch of the rivers, and shows them. An image of a
/// version before 18 has no switch of the lines, and shows them. An image of
/// a version before 23 has no blend mode, and blends as normal. An image of
/// a version before 44 has no sea size and no blend depth, and gets the land
/// size and the default depth.
fn raster(r: &mut Reader) -> Option<Raster> {
    let id = RasterId(r.u32()?);
    let face_size = r.u32()?;
    let unit = string(r)?;
    let (value_min, value_max) = (r.f64()?, r.f64()?);
    let base = u16::try_from(r.u32()?).ok()?;
    let opacity = clamp_opacity(f32::from_le_bytes(r.take()?));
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
    let mut smoothing = smoothing(r)?;
    let hillshade = match r.0.is_empty() {
        true => Hillshade::default(),
        false => hillshade(r)?,
    };
    let mut rivers = true;
    if !r.0.is_empty() {
        let [on]: [u8; 1] = r.take()?;
        rivers = on != 0;
    }
    let mut lines = true;
    if !r.0.is_empty() {
        let [on]: [u8; 1] = r.take()?;
        lines = on != 0;
    }
    let blend = match r.0.is_empty() {
        true => BlendMode::Normal,
        false => BlendMode::from_id(&string(r)?).unwrap_or_default(),
    };
    let mut names = Vec::new();
    if !r.0.is_empty() {
        names = (0..count(r)?)
            .map(|_| string(r))
            .collect::<Option<Vec<_>>>()?;
    }
    if names.len() != colors.len() {
        names.clear();
    }
    if !r.0.is_empty() {
        smoothing.sea_feature_size = clamp_feature_size(f32::from_le_bytes(r.take()?));
        smoothing.blend_depth = clamp_blend_depth(f32::from_le_bytes(r.take()?));
    }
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
    })
}

/// A raster image of format version 11, 12, or 13, with its stops and band
/// colors as `gpkg::v14_bands` gives them. An unknown display gives bands.
/// An image of version 11 has no lines. An image of version 11 or 12 has no
/// smoothing, and gets the default. Each gets the default hillshade.
fn raster_v13(r: &mut Reader) -> Option<Raster> {
    let id = RasterId(r.u32()?);
    let face_size = r.u32()?;
    let unit = string(r)?;
    let (value_min, value_max) = (r.f64()?, r.f64()?);
    let base = u16::try_from(r.u32()?).ok()?;
    let opacity = clamp_opacity(f32::from_le_bytes(r.take()?));
    let display = RasterDisplay::from_id(&string(r)?).unwrap_or_default();
    let mut old = (0..count(r)?)
        .map(|_| {
            Some(V13Stop {
                value: r.f64()?,
                below: r.take()?,
                above: r.take()?,
                line: StopLine::default(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let mut smooth = Smoothing::default();
    if !r.0.is_empty() {
        for stop in &mut old {
            stop.line = line(r)?;
        }
    }
    if !r.0.is_empty() {
        smooth = smoothing(r)?;
    }
    let (stops, colors) = v14_bands(&unit, value_min, value_max, &old);
    r.0.is_empty().then_some(Raster {
        id,
        opacity,
        display,
        face_size,
        unit,
        value_min,
        value_max,
        base,
        stops,
        colors,
        names: Vec::new(),
        smoothing: smooth,
        hillshade: Hillshade::default(),
        rivers: true,
        lines: true,
        blend: BlendMode::Normal,
    })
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
    out.push(layer.source.is_some() as u8);
    put_bytes(out, layer.source.as_deref().unwrap_or_default().as_bytes());
    put_u32(out, layer.fields.len());
    for field in &layer.fields {
        put_bytes(out, field.name.as_bytes());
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
    out.push(layer.visible as u8);
    for field in &layer.fields {
        let kind = FieldType::ALL.iter().position(|k| *k == field.kind);
        out.push(kind.expect("a field type") as u8);
        put_value(out, &field.default);
    }
    out.push(layer.style.is_some() as u8);
    put_bytes(out, layer.style.as_deref().unwrap_or_default().as_bytes());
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

/// A layer and its place in the project. An image of a format before
/// version 20 ends before the style, and an image before version 19 ends
/// after the visibility. Its fields get their types as an
/// import gives them, and the values turn into values of those types.
fn layer(r: &mut Reader) -> Option<(usize, Layer)> {
    let position = count(r)?;
    let id = LayerId(r.u32()?);
    let name = string(r)?;
    let kind = match r.take()? {
        [RASTER_KIND] => LayerKind::Raster(RasterId(r.u32()?)),
        [IMAGE_KIND] => LayerKind::Image(ImageId(r.u32()?)),
        [kind] => LayerKind::Vector(*KINDS.get(kind as usize)?),
    };
    let [has_source] = r.take()?;
    let source = string(r)?;
    let source = (has_source == 1).then_some(source);
    let names: Vec<String> = (0..count(r)?).map(|_| string(r)).collect::<Option<_>>()?;
    let mut features = Vec::new();
    for _ in 0..count(r)? {
        let uuid = Uuid::from_bytes(r.take()?);
        let LayerKind::Vector(kind) = kind else {
            return None;
        };
        let geometry = decode_geometry(bytes(r)?, kind)?;
        let mut attributes = std::collections::BTreeMap::new();
        for _ in 0..count(r)? {
            let name = string(r)?;
            attributes.insert(name, value(r)?);
        }
        features.push(Feature::with_uuid(uuid, geometry, attributes));
    }
    let visible = r.take::<1>()? == [1];
    let fields = match r.0.is_empty() {
        true => {
            let inferred = infer_fields(&mut features);
            names
                .into_iter()
                .map(|name| {
                    let kind = inferred.iter().find(|f| f.name == name).map(|f| f.kind);
                    Field::new(name, kind.unwrap_or(FieldType::Text))
                })
                .collect()
        }
        false => names
            .into_iter()
            .map(|name| {
                let [kind] = r.take()?;
                Some(Field {
                    name,
                    kind: *FieldType::ALL.get(kind as usize)?,
                    default: value(r)?,
                })
            })
            .collect::<Option<_>>()?,
    };
    let style = match r.0.is_empty() {
        true => None,
        false => {
            let [has_style] = r.take()?;
            let style = string(r)?;
            (has_style == 1).then_some(style)
        }
    };
    let layer = Layer {
        id,
        name,
        kind,
        visible,
        source,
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

    #[test]
    fn an_atlas_image_keeps_the_frames() {
        let mut before = Atlas::new(Units::Metric);
        before.maps[0].hidden.insert(LayerId(3));
        before.maps[0].name = "Wide".into();
        let second_map = before.add_map();
        let text = r#"{"/label/size":20.0}"#.to_string();
        before.maps[0]
            .legacy_overrides
            .insert(LayerId(3), text.clone());
        before
            .map_mut(second_map)
            .unwrap()
            .legacy_overrides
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

    /// The image of an atlas, as a build with no map styles writes it.
    fn without_map_styles(atlas: &Atlas) -> Vec<u8> {
        let (mut out, mut styles) = (Vec::new(), Vec::new());
        put_atlas(&mut out, atlas);
        put_map_styles(&mut styles, atlas);
        put_resolutions(&mut styles, atlas);
        put_world_outlines(&mut styles, atlas);
        put_frame_breaks(&mut styles, atlas);
        out.truncate(out.len() - styles.len());
        out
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

        // An image of an older build ends after the layout grid.
        let image = atlas(&mut Reader(&without_map_styles(&before))).unwrap();
        assert!(
            image
                .0
                .iter()
                .all(|m| m.style.is_none() && m.shown.is_empty() && m.styles.is_empty())
        );
        assert_eq!((image.4, image.5), (Vec::new(), 0));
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
        let mut out = Vec::new();
        put_map_styles(&mut out, &before);
        // One text, and a layer and an index for each of 200 styles.
        assert!(out.len() < text.len() + 200 * 8 + 200, "{}", out.len());
        let mut image = Vec::new();
        put_atlas(&mut image, &before);
        assert_eq!(atlas(&mut Reader(&image)).unwrap().0, before.maps);
    }

    #[test]
    fn an_atlas_image_without_overrides_reads() {
        let before = Atlas::new(Units::Metric);
        let mut out = without_map_styles(&before);
        // The paper of one page, no frames, the layout grid, and no alphas.
        out.truncate(out.len() - 15 - 4 - before.grid.to_json().len() - 4);
        // An image of an older build ends after the projections.
        assert_eq!(out.split_off(out.len() - 12), [0; 12]);
        let image = atlas(&mut Reader(&out)).unwrap();
        assert_eq!(image.0, before.maps);
    }

    #[test]
    fn an_atlas_image_without_label_classes_reads() {
        let mut before = Atlas::new(Units::Metric);
        let text = r#"{"/label/size":20.0}"#.to_string();
        before.maps[0].legacy_overrides.insert(LayerId(3), text);
        let mut out = without_map_styles(&before);
        // The paper of one page, no frames, the layout grid, and no alphas.
        out.truncate(out.len() - 15 - 4 - before.grid.to_json().len() - 4);
        // An image of an older build ends after the overrides.
        assert_eq!(out.split_off(out.len() - 8), [0; 8]);
        let image = atlas(&mut Reader(&out)).unwrap();
        assert_eq!(image.0, before.maps);
    }

    #[test]
    fn an_atlas_image_without_furniture_reads() {
        let mut before = Atlas::new(Units::Metric);
        before.maps[0].labels.insert(LayerId(3), "[]".into());
        let mut out = without_map_styles(&before);
        out.truncate(out.len() - 4 - before.grid.to_json().len() - 4);
        // An image of an older build ends after the label classes. The rest
        // is the furniture count, one page with white paper, and no frames.
        let tail = out.split_off(out.len() - 19);
        assert_eq!(tail[..8], [0, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(tail[12..], [0xff, 0xff, 0xff, 0, 0, 0, 0]);
        let image = atlas(&mut Reader(&out)).unwrap();
        assert_eq!((image.0, image.1), (before.maps, before.pages));
    }

    #[test]
    fn an_atlas_image_keeps_the_resolution_of_a_page() {
        let mut before = Atlas::new(Units::Metric);
        before.pages[0].dpi = 96;
        let mut out = Vec::new();
        put_atlas(&mut out, &before);
        assert_eq!(atlas(&mut Reader(&out)).unwrap().1[0].dpi, 96);
        // An image of an older build ends after the map styles.
        let mut resolutions = Vec::new();
        put_resolutions(&mut resolutions, &before);
        put_world_outlines(&mut resolutions, &before);
        put_frame_breaks(&mut resolutions, &before);
        out.truncate(out.len() - resolutions.len());
        assert_eq!(atlas(&mut Reader(&out)).unwrap().1[0].dpi, DEFAULT_DPI);
    }

    #[test]
    fn an_atlas_image_without_paper_and_borders_reads() {
        let mut before = Atlas::new(Units::Metric);
        let page = before.pages[0].id;
        let frame = FrameRecord {
            id: FrameId(0),
            map: MapId(0),
            shape: FrameShape::Rectangle([10.0, 10.0, 100.0, 80.0]),
            center: [0.0, 0.0],
            scale: 1e7,
            rotation: 0.0,
            graticule: Graticule::default(),
            neatline: Neatline::default(),
            world_outline: Neatline::world_outline(),
            border: Border::default(),
            frame_break: FrameBreak::default(),
        };
        let id = before.add_frame(page, frame).unwrap();
        let mut out = without_map_styles(&before);
        // An image of an older build ends after the furniture.
        let frame = before.frame(id).unwrap();
        let border = frame.border.to_json();
        let grid = before.grid.to_json();
        let tail = 4 + 7 + 4 + 4 + (4 + border.len()) + (4 + grid.len()) + (4 + 6);
        out.truncate(out.len() - tail);
        let image = atlas(&mut Reader(&out)).unwrap();
        assert_eq!(image.1, before.pages);
    }

    #[test]
    fn an_atlas_image_without_world_outlines_reads_the_default() {
        let mut before = Atlas::new(Units::Metric);
        let page = before.pages[0].id;
        let frame = FrameRecord {
            id: FrameId(0),
            map: MapId(0),
            shape: FrameShape::Rectangle([10.0, 10.0, 100.0, 80.0]),
            center: [0.0, 0.0],
            scale: 1e7,
            rotation: 0.0,
            graticule: Graticule::default(),
            neatline: Neatline::default(),
            world_outline: Neatline {
                on: false,
                color: [1, 2, 3, 4],
                width: 2.5,
            },
            border: Border::default(),
            frame_break: FrameBreak::default(),
        };
        let id = before.add_frame(page, frame).unwrap();
        let mut out = Vec::new();
        put_atlas(&mut out, &before);
        assert_eq!(atlas(&mut Reader(&out)).unwrap().1, before.pages);
        // An image of an older build ends after the resolutions.
        let mut outlines = Vec::new();
        put_world_outlines(&mut outlines, &before);
        put_frame_breaks(&mut outlines, &before);
        out.truncate(out.len() - outlines.len());
        let image = atlas(&mut Reader(&out)).unwrap();
        let frame = image.1[0].frames.iter().find(|f| f.id == id).unwrap();
        assert_eq!(frame.world_outline, Neatline::world_outline());
    }

    #[test]
    fn an_atlas_image_without_frame_breaks_reads_the_default() {
        let mut before = Atlas::new(Units::Metric);
        let page = before.pages[0].id;
        let frame = FrameRecord {
            id: FrameId(0),
            map: MapId(0),
            shape: FrameShape::Rectangle([10.0, 10.0, 100.0, 80.0]),
            center: [0.0, 0.0],
            scale: 1e7,
            rotation: 0.0,
            graticule: Graticule::default(),
            neatline: Neatline::default(),
            world_outline: Neatline::world_outline(),
            border: Border::default(),
            frame_break: FrameBreak {
                on: true,
                layer: Some(LayerId(2)),
                features: [crate::Uuid::from_u128(5)].into(),
                ..FrameBreak::default()
            },
        };
        let id = before.add_frame(page, frame).unwrap();
        let mut out = Vec::new();
        put_atlas(&mut out, &before);
        assert_eq!(atlas(&mut Reader(&out)).unwrap().1, before.pages);
        // An image of an older build ends after the world outlines.
        let mut frame_breaks = Vec::new();
        put_frame_breaks(&mut frame_breaks, &before);
        out.truncate(out.len() - frame_breaks.len());
        let image = atlas(&mut Reader(&out)).unwrap();
        let frame = image.1[0].frames.iter().find(|f| f.id == id).unwrap();
        assert_eq!(frame.frame_break, FrameBreak::default());
    }

    #[test]
    fn an_atlas_image_without_alphas_reads_opaque() {
        let mut before = Atlas::new(Units::Metric);
        let page = before.pages[0].id;
        let frame = FrameRecord {
            id: FrameId(0),
            map: MapId(0),
            shape: FrameShape::Rectangle([10.0, 10.0, 100.0, 80.0]),
            center: [0.0, 0.0],
            scale: 1e7,
            rotation: 0.0,
            graticule: Graticule {
                color: [1, 2, 3, 4],
                ..Graticule::default()
            },
            neatline: Neatline {
                color: [5, 6, 7, 8],
                ..Neatline::default()
            },
            world_outline: Neatline::world_outline(),
            border: Border::default(),
            frame_break: FrameBreak::default(),
        };
        let id = before.add_frame(page, frame).unwrap();
        let mut out = Vec::new();
        put_atlas(&mut out, &before);
        let image = atlas(&mut Reader(&out)).unwrap();
        let mut out = without_map_styles(&before);
        assert_eq!(image.1, before.pages);
        // An image of an older build ends after the layout grid.
        out.truncate(out.len() - 4 - 6);
        let image = atlas(&mut Reader(&out)).unwrap();
        let frame = image.1[0].frames.iter().find(|f| f.id == id).unwrap();
        assert_eq!(frame.graticule.color, [1, 2, 3, 255]);
        assert_eq!(frame.neatline.color, [5, 6, 7, 255]);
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
    fn a_world_image_of_version_31_gets_a_west_wind_and_no_rain_shadow() {
        let mut out = Vec::new();
        put_bytes(&mut out, b"Old");
        put_f64(&mut out, 1234.5);
        put_bytes(&mut out, Units::Imperial.id().as_bytes());
        out.extend_from_slice(&7u32.to_le_bytes());
        let old = world(&mut Reader(&out)).unwrap();
        assert_eq!((old.seed, old.wind_deg, old.rain_shadow), (7, 270.0, 0.0));
    }

    #[test]
    fn a_layer_image_keeps_the_visibility() {
        let mut project = Project::new(World::default());
        let id = project.add_layer("Roads".into(), GeometryKind::Line, None, vec![]);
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
        project.add_layer("Roads".into(), GeometryKind::Line, None, vec![]);
        project.layers[0].style = Some(STYLE.into());
        let styled = &project.layers[0];
        let mut out = Vec::new();
        put_layer(&mut out, 0, styled);
        assert_eq!(layer(&mut Reader(&out)), Some((0, styled.clone())));
        // An image of version 19 ends before the style.
        out.truncate(out.len() - 5 - STYLE.len());
        let old = Layer {
            style: None,
            ..styled.clone()
        };
        assert_eq!(layer(&mut Reader(&out)), Some((0, old)));
    }

    #[test]
    fn a_layer_image_keeps_the_type_and_the_default_of_each_field() {
        let mut project = Project::new(World::default());
        let id = project.add_layer("Towns".into(), GeometryKind::Point, None, vec![]);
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
    fn a_layer_image_of_version_18_gets_the_types_of_an_import() {
        let attributes = |pairs: [(&str, Value); 3]| {
            pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
        };
        let point = |pairs| Feature::new(crate::Geometry::Points(vec![]), attributes(pairs));
        let mut project = Project::new(World::default());
        let id = project.add_layer(
            "Towns".into(),
            GeometryKind::Point,
            None,
            vec![
                point([
                    ("any", Value::Number(1.0)),
                    ("flag", Value::Bool(true)),
                    ("pop", Value::Number(2.0)),
                ]),
                point([
                    ("any", Value::Bool(false)),
                    ("flag", Value::Null),
                    ("pop", Value::Number(0.5)),
                ]),
            ],
        );
        let towns = project.layer(id).unwrap();
        // An old image ends after the visibility, and its values have
        // their own types.
        let mut old = towns.clone();
        old.features[0]
            .attributes
            .insert("any".into(), Value::Number(1.0));
        old.features[1]
            .attributes
            .insert("any".into(), Value::Bool(false));
        let mut out = Vec::new();
        put_layer(&mut out, 2, &old);
        // Each field has a type byte and a null default, and the style
        // has a presence byte and a length.
        out.truncate(out.len() - 2 * old.fields.len() - 5);
        assert_eq!(layer(&mut Reader(&out)), Some((2, towns.clone())));
        let kinds: Vec<FieldType> = towns.fields.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, [FieldType::Text, FieldType::Bool, FieldType::Real]);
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
            on: false,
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
        // An image of version 43 ends after the names, and it gets the land
        // size below sea level and the default blend depth.
        out.truncate(out.len() - 8);
        let land = Smoothing {
            sea_feature_size: rain.smoothing.feature_size,
            blend_depth: Smoothing::BLEND_DEPTH_DEFAULT,
            ..rain.smoothing
        };
        let rain = Raster {
            smoothing: land,
            ..rain
        };
        assert_eq!(raster(&mut Reader(&out)), Some(rain.clone()));
        // An image of version 36 ends after the blend mode.
        out.truncate(out.len() - 4);
        assert_eq!(raster(&mut Reader(&out)), Some(rain.clone()));
        // An image of version 22 ends after the switch of the lines, and it
        // blends as normal.
        out.truncate(out.len() - (4 + rain.blend.id().len()));
        let normal = Raster {
            blend: BlendMode::Normal,
            ..rain.clone()
        };
        assert_eq!(raster(&mut Reader(&out)), Some(normal.clone()));
        let rain = normal;
        // An image of version 17 ends after the switch of the rivers, and it
        // shows the lines.
        out.pop();
        let lines = Raster {
            lines: true,
            ..rain.clone()
        };
        assert_eq!(raster(&mut Reader(&out)), Some(lines.clone()));
        // An image of version 16 ends after the hillshade, and it shows the
        // rivers.
        out.pop();
        let shown = Raster {
            rivers: true,
            ..lines
        };
        assert_eq!(raster(&mut Reader(&out)), Some(shown));
        out.pop();
        assert_eq!(raster(&mut Reader(&out)), None);

        // An image of version 14 ends after the smoothing, and it gets the
        // default hillshade.
        out.truncate(out.len() + 1 - HILLSHADE_LEN);
        let old = raster(&mut Reader(&out)).unwrap();
        assert_eq!(old.hillshade, Hillshade::default());
        assert_eq!(old.smoothing, rain.smoothing);
    }

    #[test]
    fn a_raster_image_of_an_early_build_gets_the_default_light() {
        let mut rain = rain();
        rain.hillshade = Hillshade {
            on: true,
            opacity: 0.375,
            highlights: false,
            azimuth: 90.0,
            ..Hillshade::default()
        };
        let mut full = Vec::new();
        put_raster(&mut full, &rain);
        full.truncate(full.len() - 8 - 4 - 2 - (4 + rain.blend.id().len()));
        let light = HILLSHADE_LEN - 4 - 2;
        // The image ends after the highlights.
        let out = &full[..full.len() - light];
        let shade = raster(&mut Reader(out)).unwrap().hillshade;
        let want = Hillshade {
            azimuth: Hillshade::AZIMUTH_DEFAULT,
            ..rain.hillshade
        };
        assert_eq!(shade, want);
        // The image ends after the switch.
        let out = &full[..full.len() - light - 1];
        let shade = raster(&mut Reader(out)).unwrap().hillshade;
        assert!(shade.highlights);
        assert_eq!((shade.on, shade.opacity), (true, 0.375));
        // An image that ends inside the light is not valid.
        assert_eq!(raster(&mut Reader(&full[..full.len() - 1])), None);
    }

    #[test]
    fn an_undo_image_keeps_the_band_colors() {
        let mut rain = rain();
        rain.colors = vec![[255, 0, 128], [7, 7, 7]];
        let mut out = Vec::new();
        put_raster(&mut out, &rain);
        assert_eq!(raster(&mut Reader(&out)).unwrap().colors, rain.colors);
        // An image with a color that ends early is not valid.
        out.truncate(out.len() - 4 - 2 - HILLSHADE_LEN - 5 - 1);
        assert_eq!(raster(&mut Reader(&out)), None);
    }

    #[test]
    fn an_undo_image_keeps_the_band_names() {
        let mut rain = rain();
        rain.colors = vec![[255, 0, 128], [7, 7, 7]];
        rain.names = vec!["Dry".into(), String::new()];
        let mut out = Vec::new();
        put_raster(&mut out, &rain);
        assert_eq!(raster(&mut Reader(&out)), Some(rain.clone()));
        // An image with a name that ends early is not valid.
        out.pop();
        assert_eq!(raster(&mut Reader(&out)), None);
    }

    #[test]
    fn an_older_raster_image_has_no_band_names() {
        let mut rain = rain();
        rain.colors = vec![[255, 0, 128], [7, 7, 7]];
        let mut out = Vec::new();
        put_raster(&mut out, &rain);
        out.truncate(out.len() - 8 - 4);
        let old = raster(&mut Reader(&out)).unwrap();
        assert!(old.names.is_empty());
        assert_eq!(old.colors, rain.colors);
        // Names that are not one for each band are dropped.
        rain.names = vec!["Dry".into()];
        let mut out = Vec::new();
        put_raster(&mut out, &rain);
        assert!(raster(&mut Reader(&out)).unwrap().names.is_empty());
    }

    #[test]
    fn a_raster_image_of_version_13_gets_band_colors() {
        let rain = rain();
        let old = [
            V13Stop {
                value: 0.0,
                below: [1, 2, 3],
                above: [1, 2, 3],
                line: StopLine::default(),
            },
            V13Stop {
                value: 250.5,
                below: [4, 5, 6],
                above: [4, 5, 6],
                line: rain.stops[1].line,
            },
            V13Stop {
                value: 5000.0,
                below: [7, 8, 9],
                above: [7, 8, 9],
                line: StopLine::default(),
            },
        ];
        let mut out = Vec::new();
        put_raster_v13(&mut out, &rain, &old);
        // The image smooths the sea as the land.
        let shown = Raster {
            rivers: true,
            lines: true,
            smoothing: Smoothing {
                sea_feature_size: rain.smoothing.feature_size,
                blend_depth: Smoothing::BLEND_DEPTH_DEFAULT,
                ..rain.smoothing
            },
            ..rain.clone()
        };
        assert_eq!(raster_v13(&mut Reader(&out)), Some(shown));
        out.pop();
        assert_eq!(raster_v13(&mut Reader(&out)), None);

        // An image of version 12 ends after the lines, and it gets the
        // default smoothing.
        out.truncate(out.len() + 1 - 5);
        let v12 = raster_v13(&mut Reader(&out)).unwrap();
        assert_eq!(v12.smoothing, Smoothing::default());
        assert_eq!((&v12.stops, &v12.colors), (&rain.stops, &rain.colors));

        // An image of version 11 ends after the stops, and its stops have
        // no line.
        out.truncate(out.len() - 3 * 13);
        let v11 = raster_v13(&mut Reader(&out)).unwrap();
        assert!(v11.stops.iter().all(|s| s.line == StopLine::default()));
        assert_eq!(v11.colors, rain.colors);
        assert_eq!(v11.smoothing, Smoothing::default());

        // With no stops, an image of version 12 is one of version 13 with
        // no smoothing.
        let mut out = Vec::new();
        put_raster_v13(&mut out, &rain, &[]);
        assert!(!raster_v13(&mut Reader(&out)).unwrap().smoothing.on);
        out.truncate(out.len() - 5);
        let old = raster_v13(&mut Reader(&out)).unwrap();
        assert_eq!(old.smoothing, Smoothing::default());
        assert!(old.stops.is_empty() && old.colors.is_empty());
    }

    #[test]
    fn a_world_image_of_version_3_gets_a_seed_of_zero() {
        let mut out = Vec::new();
        put_bytes(&mut out, b"Old");
        put_f64(&mut out, 1234.5);
        let old = world(&mut Reader(&out)).unwrap();
        assert_eq!(
            (old.name.as_str(), old.radius_km, old.seed),
            ("Old", 1234.5, 0)
        );
    }
}
