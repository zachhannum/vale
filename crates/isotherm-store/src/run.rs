//! The state of a model run in the world file.
//!
//! `isotherm_run` holds the face size, the step, the model version, the
//! month of the sums, the key of the settings of the run, its end, and the
//! energy sums of the current year. `isotherm_run_grid` holds the
//! temperature, the ice, the snow, the water, and the sums of the month, as
//! deflated f64 values. `isotherm_field` holds each filled month of each output, as
//! deflated f32 values: slot 0 holds the latest means, and slots 1 to 3 hold
//! the finished years, the newest first. `isotherm_run_year` holds the
//! global means of each finished year.

use std::io::{Read, Write};
use std::path::Path;

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use isotherm_fields::{Field, KEEP_YEARS, Means, Output, Partial, cells};
use isotherm_sim::{MODEL_VERSION, RunEnd, RunState, STEPS_PER_YEAR, WaterState, YearSummary};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, params};

use crate::world_file::{StoreError, corrupt};

/// The run tables of format version 2, for the migration step that adds
/// them.
pub(crate) const RUN_TABLES_V2: &str = "
    CREATE TABLE isotherm_run (
      id INTEGER PRIMARY KEY CHECK (id = 1),
      face_size INTEGER NOT NULL,
      steps_per_year INTEGER NOT NULL,
      step INTEGER NOT NULL,
      model_version INTEGER NOT NULL,
      partial_month INTEGER NOT NULL,
      partial_count INTEGER NOT NULL);
    CREATE TABLE isotherm_run_grid (
      name TEXT PRIMARY KEY,
      data BLOB NOT NULL);
    CREATE TABLE isotherm_field (
      output TEXT NOT NULL,
      period INTEGER NOT NULL CHECK (period BETWEEN 0 AND 11),
      data BLOB NOT NULL,
      PRIMARY KEY (output, period));";

/// Drops the run tables of format version 2, for the migration step to
/// format version 4.
pub(crate) const DROP_RUN_TABLES_V2: &str = "
    DROP TABLE isotherm_run;
    DROP TABLE isotherm_run_grid;
    DROP TABLE isotherm_field;";

/// The run tables of format version 4, in a world file or a warm file.
pub(crate) const RUN_TABLES_V4: &str = "
    CREATE TABLE isotherm_run (
      id INTEGER PRIMARY KEY CHECK (id = 1),
      face_size INTEGER NOT NULL,
      steps_per_year INTEGER NOT NULL,
      step INTEGER NOT NULL,
      model_version INTEGER NOT NULL,
      partial_month INTEGER NOT NULL,
      partial_count INTEGER NOT NULL,
      settings_key INTEGER NOT NULL,
      ended TEXT CHECK (ended IN ('stable', 'failed')),
      absorbed_sum REAL NOT NULL,
      outgoing_sum REAL NOT NULL);
    CREATE TABLE isotherm_run_grid (
      name TEXT PRIMARY KEY,
      data BLOB NOT NULL);
    CREATE TABLE isotherm_field (
      output TEXT NOT NULL,
      slot INTEGER NOT NULL CHECK (slot BETWEEN 0 AND 3),
      period INTEGER NOT NULL CHECK (period BETWEEN 0 AND 11),
      data BLOB NOT NULL,
      PRIMARY KEY (output, slot, period));
    CREATE TABLE isotherm_run_year (
      year INTEGER PRIMARY KEY,
      mean_c REAL NOT NULL,
      absorbed_w REAL NOT NULL,
      outgoing_w REAL NOT NULL);";

/// Rebuilds `isotherm_run` of format version 4 with the end "unbalanced",
/// for format version 6.
pub(crate) const RUN_END_V6: &str = "
    CREATE TABLE isotherm_run_v6 (
      id INTEGER PRIMARY KEY CHECK (id = 1),
      face_size INTEGER NOT NULL,
      steps_per_year INTEGER NOT NULL,
      step INTEGER NOT NULL,
      model_version INTEGER NOT NULL,
      partial_month INTEGER NOT NULL,
      partial_count INTEGER NOT NULL,
      settings_key INTEGER NOT NULL,
      ended TEXT CHECK (ended IN ('stable', 'failed', 'unbalanced')),
      absorbed_sum REAL NOT NULL,
      outgoing_sum REAL NOT NULL);
    INSERT INTO isotherm_run_v6 SELECT * FROM isotherm_run;
    DROP TABLE isotherm_run;
    ALTER TABLE isotherm_run_v6 RENAME TO isotherm_run;";

/// A second connection to a world file that only writes the run, for the
/// save when the app goes to the background.
pub struct RunFile {
    conn: Connection,
}

impl RunFile {
    pub fn open(path: impl AsRef<Path>) -> Result<RunFile, StoreError> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)?;
        Ok(RunFile { conn })
    }

    pub fn save_run(&mut self, state: &RunState) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        write_run(&tx, state)?;
        tx.commit()?;
        Ok(())
    }
}

/// Deletes the run.
pub(crate) fn clear_run(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "DELETE FROM isotherm_run;
         DELETE FROM isotherm_run_grid;
         DELETE FROM isotherm_field;
         DELETE FROM isotherm_run_year;",
    )
}

/// Writes the run in place of the run of the file.
pub(crate) fn write_run(tx: &Transaction, state: &RunState) -> Result<(), StoreError> {
    clear_run(tx)?;
    let partial = state.means.partial();
    tx.execute(
        "INSERT INTO isotherm_run VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            state.face_size as i64,
            STEPS_PER_YEAR,
            state.step as i64,
            MODEL_VERSION,
            partial.month as i64,
            partial.count,
            state.settings_key as i64,
            state.end.map(RunEnd::key),
            state.year_energy[0],
            state.year_energy[1],
        ],
    )?;
    let mut grid = tx.prepare("INSERT INTO isotherm_run_grid VALUES (?1, ?2)")?;
    grid.execute(params!["temperature", deflate_f64(&state.temperature_k)?])?;
    grid.execute(params!["ground", deflate_f64(&state.ground_k)?])?;
    grid.execute(params!["ice_m", deflate_f64(&state.ice_m)?])?;
    grid.execute(params!["ice_fraction", deflate_f64(&state.ice_fraction)?])?;
    grid.execute(params!["deep", deflate_f64(&state.deep_k)?])?;
    grid.execute(params!["snow_kg", deflate_f64(&state.snow_kg)?])?;
    grid.execute(params![
        "streamfunction",
        deflate_f64(&state.streamfunction)?
    ])?;
    if !state.air.is_empty() {
        grid.execute(params!["air", deflate_f64(&state.air)?])?;
    }
    let water = &state.water;
    if !water.humidity.is_empty() {
        grid.execute(params!["humidity", deflate_f64(&water.humidity)?])?;
        grid.execute(params!["soil_water", deflate_f64(&water.soil)?])?;
        grid.execute(params!["lai", deflate_f64(&water.lai)?])?;
        grid.execute(params!["canopy", deflate_f64(&water.canopy)?])?;
        if !water.rain.is_empty() {
            grid.execute(params!["rain", deflate_f64(&water.rain)?])?;
        }
    }
    for (output, sum) in state.means.outputs().iter().zip(&partial.sums) {
        grid.execute(params![format!("sum:{}", output.key()), deflate_f64(sum)?])?;
    }
    let mut field = tx.prepare("INSERT INTO isotherm_field VALUES (?1, ?2, ?3, ?4)")?;
    let slots = std::iter::once(state.means.fields()).chain(state.means.done().rev());
    for (slot, fields) in slots.enumerate() {
        for (output, f) in state.means.outputs().iter().zip(fields) {
            for m in (0..12).filter(|&m| f.filled[m]) {
                let data = deflate_f32(&f.months[m])?;
                field.execute(params![output.key(), slot as i64, m as i64, data])?;
            }
        }
    }
    let mut year = tx.prepare("INSERT INTO isotherm_run_year VALUES (?1, ?2, ?3, ?4)")?;
    for (i, y) in state.years.iter().enumerate() {
        year.execute(params![i as i64, y.mean_c, y.absorbed_w, y.outgoing_w])?;
    }
    Ok(())
}

/// The head of a saved run that the app can load.
pub(crate) struct RunHead {
    pub face_size: usize,
    pub settings_key: u64,
    pub end: Option<RunEnd>,
}

/// The head of the run of the file, without its grids. `None`: the file has
/// no run, or a run of another version of the model or of another year
/// length.
pub(crate) fn read_head(conn: &Connection) -> Result<Option<RunHead>, StoreError> {
    read_head_of(conn, false)
}

/// [`read_head`], of a run of any version of the model if `any_version`.
fn read_head_of(conn: &Connection, any_version: bool) -> Result<Option<RunHead>, StoreError> {
    let head: Option<(i64, u32, u32, i64, Option<String>)> = conn
        .query_row(
            "SELECT face_size, steps_per_year, model_version, settings_key, ended
             FROM isotherm_run",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((n, steps_per_year, version, key, ended)) = head else {
        return Ok(None);
    };
    if (version != MODEL_VERSION && !any_version) || steps_per_year != STEPS_PER_YEAR {
        return Ok(None);
    }
    let end = match ended {
        Some(text) => {
            Some(RunEnd::from_key(&text).ok_or_else(|| corrupt(format!("run end {text:?}")))?)
        }
        None => None,
    };
    Ok(Some(RunHead {
        face_size: usize::try_from(n).map_err(|_| corrupt("a negative face size"))?,
        settings_key: key as u64,
        end,
    }))
}

/// The run of the file. `None`: the file has no run, or a run of another
/// version of the model or of another year length.
pub(crate) fn read_run(conn: &Connection) -> Result<Option<RunState>, StoreError> {
    read_run_of(conn, false)
}

/// [`read_run`], of a run of any version of the model if `any_version`.
fn read_run_of(conn: &Connection, any_version: bool) -> Result<Option<RunState>, StoreError> {
    let Some(head) = read_head_of(conn, any_version)? else {
        return Ok(None);
    };
    let (step, month, count, absorbed, outgoing): (i64, i64, u32, f64, f64) = conn.query_row(
        "SELECT step, partial_month, partial_count, absorbed_sum, outgoing_sum
         FROM isotherm_run",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    let n = head.face_size;
    let len = cells(n);
    let sized = |name: &str, len: usize| -> Result<Vec<f64>, StoreError> {
        let blob: Vec<u8> = conn
            .query_row(
                "SELECT data FROM isotherm_run_grid WHERE name = ?1",
                [name],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| corrupt(format!("no run grid {name}")))?;
        let values = inflate_f64(&blob)?;
        if values.len() != len {
            return Err(corrupt(format!("run grid {name} has the wrong size")));
        }
        Ok(values)
    };
    let grid = |name: &str| sized(name, len);
    // The size of the air depends on the grid of the damped mode, so the
    // model checks it. An older run has none.
    let air_blob: Option<Vec<u8>> = conn
        .query_row(
            "SELECT data FROM isotherm_run_grid WHERE name = 'air'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let air = match air_blob {
        Some(blob) => inflate_f64(&blob)?,
        None => Vec::new(),
    };
    // A run with no water grids starts its water from the start of a run.
    let has_water: bool = conn.query_row(
        "SELECT count(*) > 0 FROM isotherm_run_grid WHERE name = 'humidity'",
        [],
        |r| r.get(0),
    )?;
    // An older run has no rain of the last step.
    let has_rain: bool = conn.query_row(
        "SELECT count(*) > 0 FROM isotherm_run_grid WHERE name = 'rain'",
        [],
        |r| r.get(0),
    )?;
    let water = if has_water {
        WaterState {
            humidity: grid("humidity")?,
            soil: grid("soil_water")?,
            lai: grid("lai")?,
            canopy: grid("canopy")?,
            rain: if has_rain { grid("rain")? } else { Vec::new() },
        }
    } else {
        WaterState::default()
    };
    let outputs = Output::ALL;
    let slots: i64 = conn.query_row(
        "SELECT coalesce(max(slot), 0) FROM isotherm_field",
        [],
        |r| r.get(0),
    )?;
    let slots = usize::try_from(slots)
        .ok()
        .filter(|&s| s <= KEEP_YEARS)
        .ok_or_else(|| corrupt("a run field slot"))?;
    // Slot 0 and then the finished years, the newest first.
    let mut by_slot: Vec<Vec<Field>> = Vec::new();
    for slot in 0..=slots {
        let mut fields = Vec::new();
        for output in outputs {
            let mut field = Field::new(n);
            let mut rows = conn.prepare(
                "SELECT period, data FROM isotherm_field WHERE output = ?1 AND slot = ?2",
            )?;
            let rows = rows.query_map(params![output.key(), slot as i64], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?))
            })?;
            for row in rows {
                let (m, blob) = row?;
                let values = inflate_f32(&blob)?;
                let m = m as usize;
                if m >= 12 || values.len() != len {
                    return Err(corrupt("a run field has the wrong size"));
                }
                field.months[m] = values;
                field.filled[m] = true;
            }
            if field.filled.iter().all(|&f| f) {
                field.update_year();
            } else if slot > 0 {
                return Err(corrupt("a finished year of the run misses a month"));
            }
            fields.push(field);
        }
        by_slot.push(fields);
    }
    let mut sums = Vec::new();
    for output in outputs {
        sums.push(grid(&format!("sum:{}", output.key()))?);
    }
    let partial = Partial {
        month: usize::try_from(month).map_err(|_| corrupt("a negative month"))?,
        count,
        sums,
    };
    let mut slots = by_slot.into_iter();
    let fields = slots.next().expect("slot 0");
    let done: Vec<Vec<Field>> = slots.rev().collect();
    let means = Means::from_parts(&outputs, fields, done, partial)
        .ok_or_else(|| corrupt("the run means do not match"))?;
    let mut years = conn.prepare(
        "SELECT year, mean_c, absorbed_w, outgoing_w FROM isotherm_run_year ORDER BY year",
    )?;
    let years = years
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                YearSummary {
                    mean_c: r.get(1)?,
                    absorbed_w: r.get(2)?,
                    outgoing_w: r.get(3)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if years.iter().enumerate().any(|(i, (y, _))| *y != i as i64) {
        return Err(corrupt("a gap in the years of the run"));
    }
    Ok(Some(RunState {
        face_size: n,
        step: u64::try_from(step).map_err(|_| corrupt("a negative step"))?,
        temperature_k: grid("temperature")?,
        ground_k: grid("ground")?,
        ice_m: grid("ice_m")?,
        ice_fraction: grid("ice_fraction")?,
        // A run from before the deep layer starts it from the temperature.
        deep_k: match grid("deep") {
            Ok(deep) => deep,
            Err(StoreError::Corrupt(_)) => Vec::new(),
            Err(e) => return Err(e),
        },
        snow_kg: sized("snow_kg", len * isotherm_sim::model::SNOW_BANDS)?,
        means,
        // A streamfunction of another grid of the gyres is left out, and
        // the model solves it again.
        streamfunction: match sized(
            "streamfunction",
            6 * isotherm_sim::gyre::face_size(n).pow(2),
        ) {
            Ok(psi) => psi,
            Err(StoreError::Corrupt(_)) => Vec::new(),
            Err(e) => return Err(e),
        },
        air,
        settings_key: head.settings_key,
        end: head.end,
        years: years.into_iter().map(|(_, y)| y).collect(),
        year_energy: [absorbed, outgoing],
        clear: Default::default(),
        water,
    }))
}

/// Writes `state` to the warm file at `path`, in place of its old state.
/// A warm file holds only the run tables. It goes in place at the end, so
/// a stopped write keeps the old file.
pub fn save_warm_state(path: &Path, state: &RunState) -> Result<(), StoreError> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".part");
    let temp = std::path::PathBuf::from(temp);
    match std::fs::remove_file(&temp) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    {
        let mut conn = Connection::open(&temp)?;
        let tx = conn.transaction()?;
        tx.execute_batch(RUN_TABLES_V4)?;
        tx.execute_batch(RUN_END_V6)?;
        write_run(&tx, state)?;
        tx.commit()?;
    }
    std::fs::rename(&temp, path)?;
    Ok(())
}

/// The state of the warm file at `path`, of any version of the model.
/// `None`: no file, or a state of another year length.
pub fn load_warm_state(path: &Path) -> Result<Option<RunState>, StoreError> {
    if !path.exists() {
        return Ok(None);
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    read_run_of(&conn, true)
}

fn deflate(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(bytes)?;
    encoder.finish()
}

fn inflate(blob: &[u8]) -> Result<Vec<u8>, StoreError> {
    let mut bytes = Vec::new();
    DeflateDecoder::new(blob).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn deflate_f64(values: &[f64]) -> std::io::Result<Vec<u8>> {
    let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    deflate(&bytes)
}

fn deflate_f32(values: &[f32]) -> std::io::Result<Vec<u8>> {
    let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    deflate(&bytes)
}

fn inflate_f64(blob: &[u8]) -> Result<Vec<f64>, StoreError> {
    let bytes = inflate(blob)?;
    if bytes.len() % 8 != 0 {
        return Err(corrupt("a run grid has a partial value"));
    }
    Ok(bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|&c| f64::from_le_bytes(c))
        .collect())
}

fn inflate_f32(blob: &[u8]) -> Result<Vec<f32>, StoreError> {
    let bytes = inflate(blob)?;
    if bytes.len() % 4 != 0 {
        return Err(corrupt("a run field has a partial value"));
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&c| f32::from_le_bytes(c))
        .collect())
}
