//! The fixture projects: one small project file for each format, with data
//! in each `vale_` table. A fixture does not change after its format is on
//! `main`.
//!
//! `VALE_WRITE_FIXTURE=1 cargo test -p vale-store --test fixtures -- --ignored manual_write_fixture`
//! writes the fixture of the current format.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use vale_store::{
    Border, ColorKeyItem, CoordFormat, FORMAT_VERSION, Feature, Field, FieldType, FrameBreak,
    FrameId, FrameRecord, FrameShape, Furniture, Geometry, GeometryKind, Graticule, LegendItem,
    MapStyleId, MapStyleRecord, Neatline, NorthArrowItem, Project, ProjectFile, RasterId,
    RasterRock, RockChanges, RockLayer, RockList, ScaleBarItem, SnapTypes, StepSelection,
    TILE_SIZE, TextItem, Thumbnail, TileChanges, TileKey, Units, Value, World, encode_tile,
};

fn fixture(version: u32) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("format-{version}.gpkg"))
}

fn tile_key(face: u8, column: u32, row: u32) -> TileKey {
    TileKey {
        level: 0,
        face,
        column,
        row,
    }
}

fn pixels(seed: u16) -> Vec<u16> {
    let side = TILE_SIZE as u16;
    (0..side)
        .flat_map(|y| (0..side).map(move |x| 30_000 + seed * 100 + x + y))
        .collect()
}

/// The side of a rock cell of the fixture, in texels.
const CELL: u32 = 4;

/// The planes of a rock tile with cells of list 1 and untouched cells.
fn rock_planes(seed: u8) -> Vec<u8> {
    let side = TILE_SIZE / CELL as usize;
    let cells = side * side;
    let mut planes = vec![0; 4 * cells];
    for i in (0..cells).filter(|i| i % side > 9) {
        let gone = (600 * (i % side)) as u16 + u16::from(seed);
        let [low, high] = gone.to_le_bytes();
        for (plane, byte) in [1, low, high, (4 * (i / side)) as u8]
            .into_iter()
            .enumerate()
        {
            planes[plane * cells + i] = byte;
        }
    }
    planes
}

/// The rock after the first step: the key and the seed of each tile.
fn first_rock() -> BTreeMap<TileKey, u8> {
    BTreeMap::from([(tile_key(0, 1, 0), 1), (tile_key(1, 1, 0), 2)])
}

/// The rock after the second step.
fn second_rock() -> BTreeMap<TileKey, u8> {
    BTreeMap::from([(tile_key(0, 1, 0), 3), (tile_key(4, 0, 1), 4)])
}

/// The rock record of the fixture after each step.
fn rock_record(step: usize) -> RasterRock {
    let layer = |thickness, hardness| RockLayer {
        thickness,
        hardness,
    };
    let list = |number, seed, layers| RockList {
        number,
        seed,
        variation: 1.2,
        layers,
    };
    let layers = vec![layer(260.1, 0.05), layer(340.0, 1.0), layer(0.0, 0.3)];
    let mut rock = RasterRock {
        cell: CELL,
        current: 1,
        lists: vec![list(1, 77, layers)],
    };
    if step == 2 {
        rock.current = 2;
        rock.lists.push(list(2, 78, vec![layer(0.0, 0.7)]));
    }
    rock
}

/// Makes sure that the file has these rock tiles.
fn assert_rock(file: &ProjectFile, id: RasterId, rock: &BTreeMap<TileKey, u8>) {
    let raster = file.project().raster(id).unwrap();
    let mut got = BTreeMap::new();
    for (face, row) in (0..6).flat_map(|face| [(face, 0), (face, 1)]) {
        file.load_rock_row(raster, face, row, |key, planes| {
            got.insert(key, planes);
        })
        .unwrap();
    }
    let want = rock.iter().map(|(key, seed)| (*key, rock_planes(*seed)));
    assert_eq!(got, want.collect());
}

/// The project of the fixture, and its file with two undo steps.
fn write_fixture(path: &Path) {
    let mut project = Project::new(World {
        name: "Fixture".into(),
        radius_km: 3000.0,
        units: Units::Metric,
        seed: 42,
        wind_deg: 250.0,
        rain_shadow: 0.5,
    });
    let towns = project.add_layer("Towns".into(), GeometryKind::Point, vec![]);
    for (name, kind) in [
        ("name", FieldType::Text),
        ("rank", FieldType::Integer),
        ("people", FieldType::Real),
        ("capital", FieldType::Bool),
    ] {
        assert!(project.add_field(towns, Field::new(name, kind)));
    }
    assert!(project.set_field_default(towns, "rank", Value::Number(3.0)));
    let town = |name: &str, rank: f64, capital: bool, at: [f64; 2]| {
        let attributes = BTreeMap::from([
            ("name".to_string(), Value::Text(name.into())),
            ("rank".to_string(), Value::Number(rank)),
            ("people".to_string(), Value::Number(1250.5)),
            ("capital".to_string(), Value::Bool(capital)),
        ]);
        Feature::new(Geometry::Points(vec![at]), attributes)
    };
    assert!(project.add_feature(towns, town("Oster", 1.0, true, [10.0, 20.0])));
    assert!(project.add_feature(towns, town("Weld", 2.0, false, [-30.5, 5.25])));
    let roads = project.add_layer(
        "Roads".into(),
        GeometryKind::Line,
        vec![Feature::new(
            Geometry::Lines(vec![vec![[10.0, 20.0], [-30.5, 5.25]]]),
            BTreeMap::from([("kind".to_string(), Value::Text("highway".into()))]),
        )],
    );
    let lakes = project.add_layer(
        "Lakes".into(),
        GeometryKind::Polygon,
        vec![Feature::new(
            Geometry::Polygons(vec![vec![vec![
                [0.0, 0.0],
                [4.0, 0.0],
                [4.0, 4.0],
                [0.0, 0.0],
            ]]]),
            BTreeMap::from([("depth".to_string(), Value::Number(12.0))]),
        )],
    );
    project.set_layer_style(roads, Some(r#"{"rules":[]}"#.into()));
    let height = project.add_raster("Height".into(), 512, "m".into(), -6000.0, 6000.0);
    project.raster_mut(height).unwrap().rock = Some(rock_record(1));
    project.add_raster("No rock".into(), 512, "m".into(), -6000.0, 6000.0);
    let plates = project.add_image("Plates".into(), 300, 200);
    project.add_symbol("Star", "<svg/>".into(), &[]);
    let vector = SnapTypes {
        vertices: true,
        edges: false,
        stops: true,
    };
    assert!(project.set_snap_target(roads, towns, vector));

    let places = project.add_collection("Places").unwrap();
    assert!(project.set_in_collection(places, towns, true));
    assert!(project.set_in_collection(places, lakes, true));
    assert!(project.set_collapsed(places, true));
    let world = project.world_collection();
    assert!(project.set_globe_collections(vec![world, places]));

    let atlas = &mut project.atlas;
    let first_map = atlas.maps[0].id;
    let second_map = atlas.add_map();
    assert!(project.set_map_stack(second_map, vec![places]));
    let atlas = &mut project.atlas;
    atlas.maps[0].hidden.insert(lakes);
    atlas.maps[0]
        .styles
        .insert(roads, r#"{"rules":[{"name":"Main"}]}"#.into());
    atlas.maps[0]
        .labels
        .insert(towns, r#"[{"name":"Towns"}]"#.into());
    let style = atlas.add_map_style(MapStyleRecord {
        id: MapStyleId(0),
        name: "Coast".into(),
        hidden: BTreeSet::from([roads]),
        styles: BTreeMap::from([(lakes, r#"{"rules":[]}"#.into())]),
        labels: BTreeMap::from([(towns, "[]".into())]),
    });
    let second = atlas.map_mut(second_map).unwrap();
    second.style = Some(style);
    second.shown.insert(roads);
    atlas.save_preset("Home", "+proj=laea +lon_0=10 +lat_0=50");
    let page = atlas.pages[0].id;
    let frame = atlas
        .add_frame(
            page,
            FrameRecord {
                id: FrameId(0),
                map: first_map,
                shape: FrameShape::Rectangle([10.0, 10.0, 200.0, 150.0]),
                center: [5.0, 10.0],
                scale: 20_000_000.0,
                rotation: 10.0,
                graticule: Graticule {
                    on: true,
                    interval: Some(15.0),
                    format: CoordFormat::Decimal,
                    ..Graticule::default()
                },
                neatline: Neatline::default(),
                world_outline: Neatline::world_outline(),
                border: Border::default(),
                frame_break: FrameBreak::default(),
            },
        )
        .unwrap();
    let items = [
        Furniture::Text(TextItem::default()),
        Furniture::Legend(LegendItem {
            frame: Some(frame),
            ..LegendItem::default()
        }),
        Furniture::ScaleBar(ScaleBarItem {
            frame: Some(frame),
            ..ScaleBarItem::default()
        }),
        Furniture::NorthArrow(NorthArrowItem {
            frame: Some(frame),
            ..NorthArrowItem::default()
        }),
        Furniture::ColorKey(ColorKeyItem {
            layer: project
                .layers()
                .iter()
                .find(|l| l.raster().is_some())
                .map(|l| l.id),
            ..ColorKeyItem::default()
        }),
    ];
    for (i, item) in items.into_iter().enumerate() {
        let x = 10.0 + 40.0 * i as f64;
        project
            .atlas
            .add_furniture(page, [x, 160.0, x + 30.0, 200.0], item)
            .unwrap();
    }

    let mut file = ProjectFile::create(path, &project).unwrap();
    file.set_thumbnail(&Thumbnail {
        width: 2,
        height: 2,
        rgba: vec![200; 16],
    })
    .unwrap();
    let rgba = vec![128; 256 * 200 * 4];
    let tiles = vec![(0, 0, 0, encode_tile(256, 200, &rgba))];
    file.put_image_tiles(plates, &tiles).unwrap();
    let first: Vec<(TileKey, Vec<u16>)> = (0..2u8)
        .map(|face| (tile_key(face, 1, 0), pixels(u16::from(face))))
        .collect();
    let changes = TileChanges {
        raster: height,
        all: false,
        put: first.iter().map(|(k, p)| (*k, &p[..])).collect(),
        delete: Vec::new(),
        rock: Some(RockChanges {
            all: true,
            keys: first_rock().into_keys().collect(),
            read: &|key| first_rock().get(&key).map(|seed| rock_planes(*seed)),
        }),
    };
    file.save_tiles(&project, &[changes]).unwrap();

    // The second step changes a tile, the rock, and a layer, with a
    // selection.
    let feature = project.layer(towns).unwrap().features[0].uuid();
    let selection = StepSelection {
        features: vec![(towns, feature)],
        key: Some((towns, feature)),
        frame: Some(frame),
        item: None,
    };
    let second_tiles = [(tile_key(0, 1, 0), pixels(7))];
    let changes = TileChanges {
        raster: height,
        all: false,
        put: second_tiles.iter().map(|(k, p)| (*k, &p[..])).collect(),
        delete: Vec::new(),
        rock: Some(RockChanges {
            all: true,
            keys: second_rock().into_keys().collect(),
            read: &|key| second_rock().get(&key).map(|seed| rock_planes(*seed)),
        }),
    };
    project.set_layer_visible(lakes, false);
    project.raster_mut(height).unwrap().rock = Some(rock_record(2));
    file.save_step(&project, &[changes], Some((&selection, &selection)))
        .unwrap();
    assert!(file.can_undo());
    drop(file);
    let conn = Connection::open(path).unwrap();
    conn.execute_batch("VACUUM").unwrap();
}

#[test]
#[ignore = "manual"]
fn manual_write_fixture() {
    if std::env::var("VALE_WRITE_FIXTURE").as_deref() != Ok("1") {
        return;
    }
    let path = fixture(FORMAT_VERSION);
    assert!(
        !path.exists(),
        "the fixture of format {FORMAT_VERSION} exists, and a fixture does not change"
    );
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let new = dir.path().join("world.gpkg");
    write_fixture(&new);
    std::fs::copy(&new, &path).unwrap();
}

#[test]
fn each_format_has_a_fixture() {
    for version in 1..=FORMAT_VERSION {
        assert!(
            fixture(version).exists(),
            "no fixture for format {version}: run manual_write_fixture"
        );
    }
}

/// The name, the type, the NOT NULL flag, the default, and the primary key
/// place of a column.
type Column = (String, String, bool, Option<String>, i64);

/// The parts of the schema of a file that a migration must make the same as
/// in a new file.
#[derive(Debug, PartialEq)]
struct Schema {
    /// The type, the name, the table, and the SQL of each item, with each
    /// run of white space as one space.
    master: Vec<(String, String, String, Option<String>)>,
    /// The columns of each table.
    columns: BTreeMap<String, Vec<Column>>,
    meta_keys: Vec<String>,
    /// The rows of `gpkg_contents` with no time.
    contents: Vec<Vec<String>>,
    extensions: Vec<Vec<String>>,
}

fn rows(conn: &Connection, sql: &str) -> Vec<Vec<String>> {
    let mut statement = conn.prepare(sql).unwrap();
    let n = statement.column_count();
    statement
        .query_map([], |r| {
            (0..n)
                .map(|i| {
                    let value: rusqlite::types::Value = r.get(i)?;
                    Ok(format!("{value:?}"))
                })
                .collect()
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn schema(path: &Path) -> Schema {
    let conn = Connection::open(path).unwrap();
    let squash = |sql: String| sql.split_whitespace().collect::<Vec<_>>().join(" ");
    let master: Vec<(String, String, String, Option<String>)> = conn
        .prepare("SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY type, name")
        .unwrap()
        .query_map([], |r| {
            let sql: Option<String> = r.get(3)?;
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, sql.map(squash)))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let mut columns = BTreeMap::new();
    for (kind, name, _, _) in &master {
        if kind != "table" {
            continue;
        }
        let info = conn
            .prepare("SELECT name, type, \"notnull\", dflt_value, pk FROM pragma_table_info(?1)")
            .unwrap()
            .query_map([name], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        columns.insert(name.clone(), info);
    }
    let meta_keys = rows(&conn, "SELECT key FROM vale_meta ORDER BY key")
        .into_iter()
        .flatten()
        .collect();
    Schema {
        master,
        columns,
        meta_keys,
        contents: rows(
            &conn,
            "SELECT table_name, data_type, identifier, description, min_x, min_y, max_x,
               max_y, srs_id
             FROM gpkg_contents ORDER BY table_name",
        ),
        extensions: rows(
            &conn,
            "SELECT * FROM gpkg_extensions ORDER BY table_name, column_name, extension_name",
        ),
    }
}

/// Each fixture opens, migrates, and keeps its data, and then has the schema
/// of a new file of the current format.
#[test]
fn each_fixture_migrates_to_the_schema_of_a_new_file() {
    for version in 1..=FORMAT_VERSION {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("world.gpkg");
        std::fs::copy(fixture(version), &path).unwrap();
        let (mut file, project) = ProjectFile::open(&path).unwrap();

        let vectors: Vec<_> = (project.layers().iter())
            .filter(|l| l.raster().is_none() && l.image().is_none())
            .collect();
        // Format 1 has no rock, and a later fixture has a second height layer
        // with the rock off.
        let has_rock = version > 1;
        let rasters = if has_rock { 2 } else { 1 };
        assert_eq!(project.layers().len(), 4 + rasters, "format {version}");
        assert_eq!(vectors.len(), 3, "format {version}");
        let features: usize = vectors.iter().map(|l| l.features.len()).sum();
        assert_eq!(features, 4, "format {version}");
        assert_eq!(vectors[0].fields.len(), 4, "format {version}");
        assert_eq!(project.rasters().len(), rasters, "format {version}");
        assert_eq!(project.images().len(), 1, "format {version}");
        let mut tiles = 0;
        let raster = &project.rasters()[0];
        file.load_tiles(raster, |_, _| tiles += 1).unwrap();
        assert_eq!(tiles, 2, "format {version}");
        let id = raster.id;
        let rock = |rock: BTreeMap<TileKey, u8>| match has_rock {
            true => rock,
            false => BTreeMap::new(),
        };
        let record = |step| has_rock.then(|| rock_record(step));
        assert_eq!(raster.rock, record(2), "format {version}");
        for other in &project.rasters()[1..] {
            assert_eq!(other.rock, None, "format {version}");
            assert_rock(&file, other.id, &BTreeMap::new());
        }
        assert_rock(&file, id, &rock(second_rock()));
        let image = project.images()[0].id;
        assert!(file.load_image_tile(image, 0, 0, 0).unwrap().is_some());
        let atlas = &project.atlas;
        assert_eq!(atlas.maps.len(), 2, "format {version}");
        assert_eq!(atlas.map_styles.len(), 1, "format {version}");
        assert_eq!(atlas.presets.len(), 1, "format {version}");
        assert_eq!(atlas.pages.len(), 1, "format {version}");
        assert_eq!(atlas.pages[0].frames.len(), 1, "format {version}");
        assert_eq!(atlas.pages[0].furniture.len(), 5, "format {version}");
        assert_eq!(project.collections().len(), 2, "format {version}");
        assert_eq!(project.symbols().len(), 1, "format {version}");
        let roads = vectors.iter().find(|l| l.name == "Roads").unwrap().id;
        let targets: Vec<_> = (project.snap_targets(roads).into_iter())
            .map(|(id, _)| id)
            .collect();
        assert_eq!(targets.len(), 2, "format {version}");
        let thumbnail = vale_store::summary(&path).unwrap().thumbnail;
        assert!(thumbnail.is_some(), "format {version}");

        let undo = file.undo().unwrap().unwrap();
        assert_eq!(undo.tiles.len(), 1, "format {version}");
        assert!(undo.selection.is_some(), "format {version}");
        let changed = if has_rock { 3 } else { 0 };
        assert_eq!(undo.rock.len(), changed, "format {version}");
        assert_rock(&file, id, &rock(first_rock()));
        let raster = file.project().raster(id).unwrap();
        assert_eq!(raster.rock, record(1), "format {version}");
        assert!(file.undo().unwrap().is_some(), "format {version}");
        assert!(!file.can_undo(), "format {version}");
        assert_rock(&file, id, &BTreeMap::new());
        file.redo().unwrap().unwrap();
        file.redo().unwrap().unwrap();
        assert_eq!(file.project(), &project, "format {version}");
        assert_rock(&file, id, &rock(second_rock()));
        drop(file);

        let new = dir.path().join("new.gpkg");
        let (_, migrated) = ProjectFile::open(&path).unwrap();
        drop(ProjectFile::create(&new, &migrated).unwrap());
        assert_eq!(schema(&path), schema(&new), "format {version}");
    }
}

#[test]
fn the_fixture_has_each_vale_table() {
    let conn = Connection::open(fixture(FORMAT_VERSION)).unwrap();
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name GLOB 'vale_*'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for table in tables {
        let rows: i64 = conn
            .query_row(&format!("SELECT count(*) FROM \"{table}\""), [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(rows > 0, "{table} has no rows");
    }
}
