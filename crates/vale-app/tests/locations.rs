//! The two folders of the projects: the start screen, the form of a new
//! world, the download of a project, the versions of a project, and the
//! watch of the file of the open project.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use vale_app::document::Document;
use vale_app::files::{Availability, Files, Version};
use vale_app::globe::WorldView;
use vale_app::globe::view::GlobeView;
use vale_app::projects::{Location, Locations};
use vale_app::resume::{Resume, View};
use vale_app::session::new_project_path;
use vale_app::ui::browser::{
    CHANGED_TITLE, Dialog, KEEP_BOTH, OPEN_THIS_COPY, USE_OTHER, info_line, keep_name,
};
use vale_app::ui::desk::Theme;
use vale_app::ui::world_form::{CREATE, NEW_WORLD};
use vale_app::ui::{Action, AppState, Layout, Screen, Workspace, draw};
use vale_sphere::{Point, ProjectionKind, ProjectionSpec};
use vale_store::{Project, ProjectFile, World};

type App = Harness<'static, AppState>;

/// A sync service that the test controls.
#[derive(Clone, Default)]
struct FakeFiles(Rc<RefCell<Fake>>);

#[derive(Default)]
struct Fake {
    availability: HashMap<PathBuf, Availability>,
    conflicts: HashMap<PathBuf, Vec<Version>>,
    kept: Vec<(PathBuf, Option<usize>)>,
    downloads: Vec<PathBuf>,
}

impl FakeFiles {
    fn set(&self, path: &Path, availability: Availability) {
        let mut fake = self.0.borrow_mut();
        fake.availability.insert(path.to_path_buf(), availability);
    }

    fn downloads(&self) -> Vec<PathBuf> {
        self.0.borrow().downloads.clone()
    }
}

impl Files for FakeFiles {
    fn availability(&self, path: &Path) -> Availability {
        let fake = self.0.borrow();
        fake.availability.get(path).copied().unwrap_or_default()
    }

    fn start_download(&self, path: &Path) -> std::io::Result<()> {
        let mut fake = self.0.borrow_mut();
        fake.downloads.push(path.to_path_buf());
        // An older version stays at the path while the new one comes.
        if fake.availability.get(path) == Some(&Availability::InCloud) {
            fake.availability
                .insert(path.to_path_buf(), Availability::Downloading);
        }
        Ok(())
    }

    fn conflicts(&self, path: &Path) -> Vec<Version> {
        let fake = self.0.borrow();
        fake.conflicts.get(path).cloned().unwrap_or_default()
    }

    fn resolve(&self, path: &Path, keep: Option<usize>) -> std::io::Result<()> {
        let mut fake = self.0.borrow_mut();
        fake.conflicts.remove(path);
        fake.kept.push((path.to_path_buf(), keep));
        Ok(())
    }
}

/// The folders of a test: the local folder, the iCloud folder, and the
/// folder of the state.
struct Dirs {
    _root: tempfile::TempDir,
    local: PathBuf,
    cloud: PathBuf,
    state: PathBuf,
}

impl Dirs {
    fn new() -> Dirs {
        let root = tempfile::tempdir().unwrap();
        let dir = |name: &str| {
            let dir = root.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            dir
        };
        Dirs {
            local: dir("local"),
            cloud: dir("cloud"),
            state: dir("state"),
            _root: root,
        }
    }

    /// `cloud`: the device has iCloud Drive.
    fn locations(&self, cloud: bool) -> Locations {
        let mut locations = Locations::new(Some(self.local.clone()), Some(self.state.clone()));
        locations.set_cloud(cloud.then(|| self.cloud.clone()));
        locations
    }
}

/// The app on the start screen.
fn app(locations: Locations, files: FakeFiles, layout: Layout) -> App {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.set_layout(layout);
    state.globe.set_face_size(256);
    state.projects = locations;
    state.files = Box::new(files);
    state.show_projects();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1194.0, 834.0))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(2);
    h
}

/// Runs frames, and runs the actions of the UI as the window does.
fn run(h: &mut App) {
    for _ in 0..3 {
        h.run_steps(2);
        for action in std::mem::take(&mut h.state_mut().actions) {
            h.state_mut().run_action(action);
        }
    }
    h.run_steps(2);
}

fn click(h: &mut App, label: &str) {
    h.get_by_label(label).click();
    run(h);
}

/// Makes a project file of an empty world with this name.
fn create(dir: &Path, name: &str) -> PathBuf {
    let path = new_project_path(dir, name);
    let world = World {
        name: name.to_string(),
        ..World::default()
    };
    ProjectFile::create(&path, &Project::new(world)).unwrap();
    path
}

fn open_path(h: &App) -> PathBuf {
    h.state().session.as_ref().unwrap().path().to_path_buf()
}

#[test]
fn the_start_screen_lists_the_projects_of_both_folders() {
    for layout in [Layout::Pad, Layout::Plain] {
        let dirs = Dirs::new();
        let local = create(&dirs.local, "Aurelia");
        let cloud = create(&dirs.cloud, "Borea");
        let mut h = app(dirs.locations(true), FakeFiles::default(), layout);

        let entries = h.state().browser.entries.clone();
        let location = |path: &Path| entries.iter().find(|e| e.path == path).unwrap().location;
        assert_eq!(entries.len(), 2);
        assert_eq!(location(&local), Location::Local);
        assert_eq!(location(&cloud), Location::Cloud);
        let pad = layout == Layout::Pad;
        let lines: Vec<String> = entries.iter().map(|e| info_line(e, pad, true).0).collect();
        assert!(lines.iter().any(|l| l.starts_with("iCloud Drive · ")));
        let here = if pad {
            "On this iPad"
        } else {
            "On this computer"
        };
        assert!(lines.iter().any(|l| l.starts_with(here)), "{lines:?}");

        // A project of each folder opens in place.
        click(&mut h, "Open Borea");
        assert_eq!(h.state().screen, Screen::Editor);
        assert_eq!(open_path(&h), cloud);
    }
}

#[test]
fn a_new_world_goes_to_the_location_of_the_form() {
    for layout in [Layout::Pad, Layout::Plain] {
        let dirs = Dirs::new();
        let local = Location::Local.label(layout == Layout::Pad);
        let mut h = app(dirs.locations(true), FakeFiles::default(), layout);

        // A device with iCloud Drive starts with it.
        click(&mut h, NEW_WORLD);
        click(&mut h, CREATE);
        assert_eq!(open_path(&h).parent(), Some(dirs.cloud.as_path()));

        h.state_mut().show_projects();
        run(&mut h);
        click(&mut h, NEW_WORLD);
        click(&mut h, local);
        click(&mut h, CREATE);
        assert_eq!(open_path(&h).parent(), Some(dirs.local.as_path()));

        // The form keeps the choice, and so does the next run of the app.
        assert_eq!(h.state().projects.choice(), Location::Local);
        assert_eq!(dirs.locations(true).choice(), Location::Local);
        h.state_mut().show_projects();
        run(&mut h);
        click(&mut h, NEW_WORLD);
        click(&mut h, CREATE);
        assert_eq!(open_path(&h).parent(), Some(dirs.local.as_path()));
    }
}

#[test]
fn with_no_icloud_the_app_has_the_local_folder_alone() {
    let dirs = Dirs::new();
    create(&dirs.local, "Aurelia");
    create(&dirs.cloud, "Borea");
    let mut h = app(dirs.locations(false), FakeFiles::default(), Layout::Pad);
    let names: Vec<String> = h
        .state()
        .browser
        .entries
        .iter()
        .map(|e| e.name.clone())
        .collect();
    assert_eq!(names, ["Aurelia"]);

    click(&mut h, NEW_WORLD);
    h.get_by_label("On this iPad");
    assert!(h.query_by_label("iCloud Drive").is_none());
    click(&mut h, CREATE);
    assert_eq!(open_path(&h).parent(), Some(dirs.local.as_path()));
    assert_eq!(h.state().projects.choice(), Location::Local);
}

#[test]
fn a_tap_downloads_a_project_and_then_opens_it() {
    for layout in [Layout::Pad, Layout::Plain] {
        let dirs = Dirs::new();
        let path = create(&dirs.cloud, "Aurelia");
        let files = FakeFiles::default();
        let set = |availability| {
            let mut fake = files.0.borrow_mut();
            fake.availability.insert(path.clone(), availability);
        };
        set(Availability::InCloud);
        let mut h = app(dirs.locations(true), files.clone(), layout);
        let entry = h.state().browser.entries[0].clone();
        assert_eq!(entry.availability, Availability::InCloud);
        assert_eq!(entry.thumbnail, None);
        assert!(info_line(&entry, true, false).0.contains("Not downloaded"));

        click(&mut h, "Open Aurelia");
        assert_eq!(h.state().screen, Screen::Browser);
        let entry = h.state().browser.entries[0].clone();
        assert_eq!(entry.availability, Availability::Downloading);

        set(Availability::Here);
        let later = Instant::now() + Duration::from_secs(2);
        assert!(h.state_mut().poll_downloads(later));
        run(&mut h);
        assert_eq!(h.state().screen, Screen::Editor, "{layout:?}");
        assert_eq!(open_path(&h), path);
    }
}

#[test]
fn a_placeholder_of_icloud_drive_is_a_project_that_is_not_on_the_device() {
    let dirs = Dirs::new();
    std::fs::write(dirs.cloud.join(".Aurelia.gpkg.icloud"), "x").unwrap();
    std::fs::write(dirs.cloud.join(".notes.txt.icloud"), "x").unwrap();
    let h = app(dirs.locations(true), FakeFiles::default(), Layout::Pad);
    let entries = &h.state().browser.entries;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "Aurelia");
    assert_eq!(entries[0].path, dirs.cloud.join("Aurelia.gpkg"));
    assert_eq!(entries[0].availability, Availability::InCloud);
    assert_eq!(entries[0].error, None);
}

#[test]
fn you_pick_one_version_of_a_project_that_two_devices_changed() {
    for layout in [Layout::Pad, Layout::Plain] {
        let dirs = Dirs::new();
        let path = create(&dirs.cloud, "Aurelia");
        let files = FakeFiles::default();
        let other = Version {
            device: "Mac of Zach".to_string(),
            modified: None,
        };
        let versions = vec![other.clone()];
        files
            .0
            .borrow_mut()
            .conflicts
            .insert(path.clone(), versions);
        let mut h = app(dirs.locations(true), files.clone(), layout);
        let entry = h.state().browser.entries[0].clone();
        assert_eq!(
            info_line(&entry, true, false),
            ("2 versions".to_string(), true)
        );

        // The world does not open until one version stays.
        click(&mut h, "Open Aurelia");
        assert_eq!(h.state().screen, Screen::Browser);
        assert!(matches!(
            h.state().browser.dialog,
            Some(Dialog::Versions { .. })
        ));
        assert_eq!(h.get_all_by_label_contains("Keep ").count(), 2);

        click(&mut h, &keep_name(&other.device, None));
        assert_eq!(h.state().browser.dialog, None);
        assert_eq!(files.0.borrow().kept, [(path.clone(), Some(0))]);
        assert!(h.state().browser.entries[0].conflicts.is_empty());
        click(&mut h, "Open Aurelia");
        assert_eq!(h.state().screen, Screen::Editor, "{layout:?}");
    }
}

/// The files of a folder, in the order of their names.
fn file_names(dir: &Path) -> Vec<String> {
    let Ok(files) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let name = |file: std::io::Result<std::fs::DirEntry>| {
        file.unwrap().file_name().to_string_lossy().into_owned()
    };
    let mut names: Vec<String> = files.map(name).collect();
    names.sort();
    names
}

fn world_name(path: &Path) -> String {
    vale_store::summary(path).unwrap().name
}

/// Gives the open world a new name, and saves it to the database of the
/// session. The project file of a working copy does not get the change.
fn rename_open_world(h: &mut App, name: &str) {
    h.state_mut().doc.project.world.name = name.to_string();
    let now = Instant::now();
    h.state_mut().save_tick(false, now);
    h.state_mut().save_tick(false, now + Duration::from_secs(1));
}

#[test]
fn a_project_in_icloud_drive_is_a_whole_file_that_opens_in_another_folder() {
    let dirs = Dirs::new();
    let mut h = app(dirs.locations(true), FakeFiles::default(), Layout::Pad);
    click(&mut h, NEW_WORLD);
    click(&mut h, CREATE);
    let path = open_path(&h);
    assert_eq!(path.parent(), Some(dirs.cloud.as_path()));
    // The new world is in the folder at once, and the database is not.
    assert_eq!(file_names(&dirs.cloud), ["New world.gpkg"]);
    assert_eq!(world_name(&path), "New world");

    rename_open_world(&mut h, "Aurelia");
    assert_eq!(world_name(&path), "New world");
    h.state_mut().show_projects();
    run(&mut h);
    assert_eq!(world_name(&path), "Aurelia");
    assert_eq!(file_names(&dirs.cloud), ["New world.gpkg"]);
    assert_eq!(file_names(&dirs.state.join("work")), [] as [&str; 0]);

    // Another device has the file in a plain folder.
    let desktop = tempfile::tempdir().unwrap();
    let copy = desktop.path().join("New world.gpkg");
    std::fs::copy(&path, &copy).unwrap();
    let mut other = app(
        Locations::single(desktop.path()),
        FakeFiles::default(),
        Layout::Plain,
    );
    click(&mut other, "Open Aurelia");
    assert_eq!(other.state().screen, Screen::Editor);
    rename_open_world(&mut other, "Borea");
    other.state_mut().show_projects();
    // The file comes back, and the first device opens it.
    std::fs::copy(&copy, &path).unwrap();
    h.state_mut().show_projects();
    run(&mut h);
    click(&mut h, "Open Borea");
    assert_eq!(h.state().doc.project.world.name, "Borea");
}

#[test]
fn the_next_start_saves_the_working_copy_of_a_run_that_stopped() {
    let dirs = Dirs::new();
    let path = create(&dirs.cloud, "Aurelia");
    let mut h = app(dirs.locations(true), FakeFiles::default(), Layout::Pad);
    click(&mut h, "Open Aurelia");
    rename_open_world(&mut h, "Borea");
    // The app stops with no close of the project.
    drop(h);
    assert_eq!(world_name(&path), "Aurelia");

    let mut state = AppState::new(Document::empty()).unwrap();
    state.projects = dirs.locations(true);
    state.recover_projects();
    assert_eq!(world_name(&path), "Borea");
    assert!(state.status.contains("Aurelia"), "{}", state.status);
    assert_eq!(file_names(&dirs.state.join("work")), [] as [&str; 0]);
}

#[test]
fn a_change_of_another_device_while_the_project_is_open_keeps_both_versions() {
    let dirs = Dirs::new();
    let path = create(&dirs.cloud, "Aurelia");
    let mut h = app(dirs.locations(true), FakeFiles::default(), Layout::Pad);
    click(&mut h, "Open Aurelia");
    rename_open_world(&mut h, "Mine");

    // The sync service brings the version of another device.
    std::thread::sleep(Duration::from_millis(20));
    vale_app::projects::rename(&path, "Theirs").unwrap();

    h.state_mut().show_projects();
    run(&mut h);
    let conflict = dirs.cloud.join("Aurelia conflict.gpkg");
    assert_eq!(world_name(&path), "Theirs");
    assert_eq!(world_name(&conflict), "Mine");
    assert!(h.state().status.contains("Aurelia conflict"));
    assert_eq!(h.state().browser.entries.len(), 2);
}

#[test]
fn rename_copy_and_delete_work_on_a_project_in_icloud_drive() {
    let dirs = Dirs::new();
    let path = create(&dirs.cloud, "Aurelia");
    let mut h = app(dirs.locations(true), FakeFiles::default(), Layout::Pad);
    let state = h.state_mut();
    state.run_action(Action::RenameProject(path.clone(), "Borea".to_string()));
    assert_eq!(world_name(&path), "Borea");
    state.run_action(Action::CopyProject(path.clone()));
    assert_eq!(
        world_name(&dirs.cloud.join("Borea copy.gpkg")),
        "Borea copy"
    );
    state.run_action(Action::DeleteProject(path.clone()));
    assert_eq!(file_names(&dirs.cloud), ["Borea copy.gpkg"]);
    assert_eq!(file_names(&dirs.state.join("work")), [] as [&str; 0]);

    // A project that is open and has a change goes away with its copy.
    let copy = dirs.cloud.join("Borea copy.gpkg");
    run(&mut h);
    click(&mut h, "Open Borea copy");
    rename_open_world(&mut h, "Cassia");
    h.state_mut().run_action(Action::DeleteProject(copy));
    assert_eq!(file_names(&dirs.cloud), [] as [&str; 0]);
    assert_eq!(file_names(&dirs.state.join("work")), [] as [&str; 0]);
}

#[test]
fn a_project_from_the_files_app_opens_in_place_or_as_a_copy() {
    let dirs = Dirs::new();
    let inside = create(&dirs.cloud, "Aurelia");
    let outside_dir = tempfile::tempdir().unwrap();
    let outside = create(outside_dir.path(), "Borea");
    let mut h = app(dirs.locations(true), FakeFiles::default(), Layout::Pad);

    // A file in one of the two folders opens in place.
    h.state().system.open(inside.clone());
    h.state_mut().poll_system();
    run(&mut h);
    assert_eq!(h.state().screen, Screen::Editor);
    assert_eq!(open_path(&h), inside);

    // A file in another place gets a copy in the local folder.
    h.state().system.open(outside.clone());
    h.state_mut().poll_system();
    run(&mut h);
    assert_eq!(open_path(&h), dirs.local.join("Borea.gpkg"));
    assert_eq!(h.state().doc.project.world.name, "Borea");
    assert!(outside.exists());

    // A second open of the file makes a second copy.
    h.state_mut().run_action(Action::OpenExternal(outside));
    assert_eq!(open_path(&h), dirs.local.join("Borea 2.gpkg"));
}

#[test]
fn the_icloud_folder_can_come_after_the_start() {
    let dirs = Dirs::new();
    create(&dirs.cloud, "Aurelia");
    let mut h = app(dirs.locations(false), FakeFiles::default(), Layout::Pad);
    assert!(h.state().browser.entries.is_empty());
    h.state().system.set_cloud(Some(dirs.cloud.clone()));
    h.state_mut().poll_system();
    assert_eq!(h.state().browser.entries.len(), 1);
    assert_eq!(h.state().projects.available().len(), 2);

    // The account goes away.
    h.state().system.set_cloud(None);
    h.state_mut().poll_system();
    assert!(h.state().browser.entries.is_empty());
}

#[test]
fn the_project_file_gets_the_working_copy_when_the_app_goes_to_the_background() {
    let dirs = Dirs::new();
    let path = create(&dirs.cloud, "Aurelia");
    let mut h = app(dirs.locations(true), FakeFiles::default(), Layout::Pad);
    click(&mut h, "Open Aurelia");
    rename_open_world(&mut h, "Borea");
    assert_eq!(world_name(&path), "Aurelia");
    h.state_mut().save_waiting().unwrap();
    assert_eq!(world_name(&path), "Borea");
    assert_eq!(h.state().screen, Screen::Editor);
}

#[test]
fn the_projects_of_an_older_version_move_to_the_local_folder() {
    let dirs = Dirs::new();
    create(&dirs.state, "Aurelia");
    create(&dirs.local, "Aurelia");
    assert_eq!(dirs.locations(false).adopt_old_projects(), 1);
    assert_eq!(file_names(&dirs.local), ["Aurelia 2.gpkg", "Aurelia.gpkg"]);
    assert_eq!(file_names(&dirs.state), [] as [&str; 0]);
    assert_eq!(Locations::single(&dirs.local).adopt_old_projects(), 0);
}

/// The time of a frame that is `secs` seconds after now.
fn after(secs: u64) -> Instant {
    Instant::now() + Duration::from_secs(secs)
}

#[test]
fn an_older_version_on_the_device_opens_after_the_download_of_the_current_version() {
    for layout in [Layout::Pad, Layout::Plain] {
        let dirs = Dirs::new();
        let path = create(&dirs.cloud, "Aurelia");
        let files = FakeFiles::default();
        files.set(&path, Availability::Stale);
        let mut h = app(dirs.locations(true), files.clone(), layout);
        assert!(!info_line(&h.state().browser.entries[0], true, false).1);

        click(&mut h, "Open Aurelia");
        assert!(h.state().session.is_none(), "{layout:?}");
        assert!(h.state().waiting.is_some());
        assert_eq!(files.downloads(), std::slice::from_ref(&path));
        h.get_by_label("Downloading Aurelia…");

        files.set(&path, Availability::Here);
        assert!(h.state_mut().poll_downloads(after(2)));
        run(&mut h);
        assert_eq!(h.state().screen, Screen::Editor, "{layout:?}");
        assert_eq!(open_path(&h), path);
        assert!(h.state().waiting.is_none());
    }
}

#[test]
fn each_way_to_open_a_project_waits_for_the_current_version() {
    let dirs = Dirs::new();
    let path = create(&dirs.cloud, "Aurelia");
    let files = FakeFiles::default();
    files.set(&path, Availability::Stale);
    let mut h = app(dirs.locations(true), files.clone(), Layout::Pad);

    // The menu of the worlds and the recent list.
    h.state_mut().run_action(Action::OpenWorld(path.clone()));
    assert!(h.state().session.is_none());
    assert!(h.state().waiting.is_some());
    run(&mut h);
    click(&mut h, "Cancel");
    assert!(h.state().waiting.is_none());
    assert_eq!(h.state().screen, Screen::Browser);

    // The Files app.
    h.state().system.open(path.clone());
    h.state_mut().poll_system();
    run(&mut h);
    assert!(h.state().session.is_none());
    assert!(h.state().waiting.is_some());
    files.set(&path, Availability::Here);
    h.state_mut().poll_downloads(after(2));
    run(&mut h);
    assert_eq!(open_path(&h), path);
}

#[test]
fn the_project_of_the_last_run_waits_for_its_current_version() {
    let dirs = Dirs::new();
    let path = create(&dirs.cloud, "Aurelia");
    let resume = Resume {
        project: Some(path.clone()),
        view: None,
    };
    resume.write(&dirs.state).unwrap();
    let files = FakeFiles::default();
    files.set(&path, Availability::Stale);
    let mut h = app(dirs.locations(true), files.clone(), Layout::Pad);
    h.state_mut().restore();
    run(&mut h);
    assert!(h.state().session.is_none());
    h.get_by_label("Downloading Aurelia…");

    files.set(&path, Availability::Here);
    h.state_mut().poll_downloads(after(2));
    run(&mut h);
    assert_eq!(h.state().screen, Screen::Editor);
    assert_eq!(open_path(&h), path);
}

/// The start compiles the shaders of the view that the restore shows.
#[test]
fn the_start_knows_if_the_view_of_the_last_run_is_flat() {
    let dirs = Dirs::new();
    let path = create(&dirs.cloud, "Aurelia");
    let restores_flat = |project: &Path, workspace, world_view| {
        let view = View {
            workspace,
            world_view,
            globe: GlobeView::centered(0.0, 0.0),
            flat_spec: ProjectionSpec::new(ProjectionKind::Mercator, 0.0, 0.0),
            flat_center: Point::new(0.0, 0.0),
            flat_zoom: 1.0,
            page: None,
            map: None,
            theme: Theme::default(),
            recent_modes: Default::default(),
            checks_before: None,
        };
        let resume = Resume {
            project: Some(project.to_path_buf()),
            view: Some(view),
        };
        resume.write(&dirs.state).unwrap();
        let h = app(dirs.locations(true), FakeFiles::default(), Layout::Pad);
        h.state().restores_flat()
    };
    assert!(!restores_flat(&path, Workspace::Globe, WorldView::Globe));
    assert!(restores_flat(&path, Workspace::Globe, WorldView::Flat));
    assert!(restores_flat(&path, Workspace::Atlas, WorldView::Globe));
    let gone = dirs.cloud.join("gone.gpkg");
    assert!(!restores_flat(&gone, Workspace::Globe, WorldView::Flat));
}

#[test]
fn with_no_connection_you_can_open_the_copy_on_the_device() {
    for layout in [Layout::Pad, Layout::Plain] {
        let dirs = Dirs::new();
        let path = create(&dirs.cloud, "Aurelia");
        let files = FakeFiles::default();
        files.set(&path, Availability::Stale);
        let mut h = app(dirs.locations(true), files.clone(), layout);
        click(&mut h, "Open Aurelia");
        h.state_mut().poll_downloads(after(30));
        run(&mut h);
        assert!(h.state().session.is_none());
        click(&mut h, OPEN_THIS_COPY);
        assert_eq!(h.state().screen, Screen::Editor, "{layout:?}");
        assert_eq!(open_path(&h), path);
    }

    // A file that is not on the device has no copy to open.
    let dirs = Dirs::new();
    let path = create(&dirs.cloud, "Aurelia");
    let files = FakeFiles::default();
    files.set(&path, Availability::InCloud);
    let mut h = app(dirs.locations(true), files, Layout::Pad);
    h.state_mut().run_action(Action::OpenWorld(path));
    run(&mut h);
    h.get_by_label("Downloading Aurelia…");
    assert!(h.query_by_label(OPEN_THIS_COPY).is_none());
}

#[test]
fn a_new_version_from_another_device_opens_when_the_world_has_no_unsaved_change() {
    let dirs = Dirs::new();
    let path = create(&dirs.cloud, "Aurelia");
    let files = FakeFiles::default();
    let mut h = app(dirs.locations(true), files.clone(), Layout::Pad);
    click(&mut h, "Open Aurelia");
    let view = h.state().globe.view;
    h.state_mut().save_tick(false, after(0));

    std::thread::sleep(Duration::from_millis(20));
    vale_app::projects::rename(&path, "Theirs").unwrap();
    // The device has the old version while the new one comes.
    files.set(&path, Availability::Stale);
    h.state_mut().save_tick(false, after(3));
    assert_eq!(files.downloads(), std::slice::from_ref(&path));
    assert_eq!(h.state().doc.project.world.name, "Aurelia");

    files.set(&path, Availability::Here);
    h.state_mut().save_tick(false, after(6));
    run(&mut h);
    assert_eq!(h.state().doc.project.world.name, "Theirs");
    assert_eq!(open_path(&h), path);
    assert_eq!(h.state().globe.view, view);
    assert_eq!(h.state().browser.dialog, None);
    assert_eq!(file_names(&dirs.cloud), ["Aurelia.gpkg"]);
}

/// The app with the world "Aurelia" open, with the unsaved name "Mine", and
/// a new version of the file from another device with the name "Theirs".
fn changed_on_two_devices(dirs: &Dirs, layout: Layout) -> (App, PathBuf) {
    let path = create(&dirs.cloud, "Aurelia");
    let mut h = app(dirs.locations(true), FakeFiles::default(), layout);
    click(&mut h, "Open Aurelia");
    rename_open_world(&mut h, "Mine");
    std::thread::sleep(Duration::from_millis(20));
    vale_app::projects::rename(&path, "Theirs").unwrap();
    h.state_mut().save_tick(false, after(4));
    assert!(matches!(
        h.state().browser.dialog,
        Some(Dialog::SourceChanged { .. })
    ));
    // The changes wait for an answer.
    h.state_mut().save_tick(false, after(30));
    assert_eq!(file_names(&dirs.cloud), ["Aurelia.gpkg"]);
    run(&mut h);
    (h, path)
}

#[test]
fn a_new_version_of_a_world_with_unsaved_changes_asks_which_version_stays() {
    for layout in [Layout::Pad, Layout::Plain] {
        let dirs = Dirs::new();
        let (mut h, path) = changed_on_two_devices(&dirs, layout);
        h.get_by_label_contains(CHANGED_TITLE);
        click(&mut h, USE_OTHER);
        assert_eq!(h.state().doc.project.world.name, "Theirs", "{layout:?}");
        assert_eq!(open_path(&h), path);
        assert_eq!(h.state().browser.dialog, None);
        h.state_mut().show_projects();
        assert_eq!(file_names(&dirs.cloud), ["Aurelia.gpkg"]);
        assert_eq!(world_name(&path), "Theirs");

        let dirs = Dirs::new();
        let (mut h, path) = changed_on_two_devices(&dirs, layout);
        click(&mut h, KEEP_BOTH);
        let conflict = dirs.cloud.join("Aurelia conflict.gpkg");
        assert_eq!(world_name(&conflict), "Mine", "{layout:?}");
        assert_eq!(world_name(&path), "Theirs");
        assert_eq!(open_path(&h), conflict);
        assert_eq!(h.state().browser.dialog, None);
        assert!(h.state().status.contains("Aurelia conflict"));
    }
}

#[test]
fn the_project_file_gets_a_change_after_15_seconds_with_no_change() {
    let dirs = Dirs::new();
    let path = create(&dirs.cloud, "Aurelia");
    let mut h = app(dirs.locations(true), FakeFiles::default(), Layout::Pad);
    click(&mut h, "Open Aurelia");
    rename_open_world(&mut h, "Borea");
    assert_eq!(world_name(&path), "Aurelia");
    h.state_mut().save_tick(false, after(16));
    assert_eq!(world_name(&path), "Borea");
}
