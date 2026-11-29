use isotherm_import::ImportError;
use isotherm_import::vale_project::{ValeWorld, height_layers, read_layer, world};
use vale_store::{
    GeometryKind, HEIGHT_UNIT, Project, ProjectFile, TILE_SIZE, TileChanges, TileKey, World,
};

#[test]
fn the_height_layers_of_a_vale_project_are_listed_and_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    let mut project = Project::new(World::default());
    project.add_raster("Old".into(), 256, HEIGHT_UNIT.into(), -6000.0, 6000.0);
    project.add_raster("Rain".into(), 256, "mm".into(), 0.0, 4000.0);
    let new = project.add_raster("New".into(), 512, HEIGHT_UNIT.into(), -9000.0, 7000.0);
    project.add_layer("Towns".into(), GeometryKind::Point, None, vec![]);
    let mut file = ProjectFile::create(&path, &project).unwrap();
    let pixels = vec![40000u16; TILE_SIZE * TILE_SIZE];
    let key = TileKey {
        level: 0,
        face: 2,
        column: 1,
        row: 0,
    };
    let changes = TileChanges {
        raster: new,
        all: false,
        put: vec![(key, &pixels[..])],
        delete: vec![],
    };
    file.save_tiles(&project, &[changes]).unwrap();
    drop(file);

    let layers = height_layers(&path).unwrap();
    let names: Vec<_> = layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Old", "New"]);
    let layer = &layers[1];
    assert_eq!(layer.face_size, 512);
    assert_eq!((layer.low_m, layer.high_m), (-9000.0, 7000.0));

    let terrain = read_layer(&path, layer.id).unwrap();
    assert_eq!(terrain.heights.face_size(), 512);
    assert_eq!((terrain.low_m, terrain.high_m), (-9000.0, 7000.0));
    assert_eq!(terrain.sea_level_m, 0.0);
    assert_eq!(terrain.heights.get(2, TILE_SIZE as i64 + 5, 7), 40000);
    assert_eq!(terrain.heights.get(2, 5, 7), 0);
}

#[test]
fn the_name_and_the_radius_of_a_vale_world_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    let project = Project::new(World {
        name: "Aster".into(),
        radius_km: 3000.0,
        ..World::default()
    });
    ProjectFile::create(&path, &project).unwrap();
    let before = std::fs::read(&path).unwrap();
    let got = world(&path).unwrap();
    assert_eq!(
        got,
        ValeWorld {
            name: "Aster".into(),
            radius_m: 3_000_000.0,
        }
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn a_project_of_a_newer_vale_is_a_newer_project_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Naos.gpkg");
    ProjectFile::create(&path, &Project::new(World::default())).unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    let newer = (vale_store::FORMAT_VERSION + 1).to_string();
    conn.execute(
        "UPDATE vale_meta SET value = ?1 WHERE key = 'format_version'",
        [newer],
    )
    .unwrap();
    drop(conn);
    for result in [world(&path).map(|_| ()), height_layers(&path).map(|_| ())] {
        match result {
            Err(ImportError::NewerProject { name }) => assert_eq!(name, "Naos"),
            other => panic!("{other:?}"),
        }
    }
}
