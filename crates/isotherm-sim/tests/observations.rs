//! The Earth preset against observations.

use isotherm_fields::{Output, Period};
use isotherm_sim::observations::{
    CellReference, OBSERVATION_FACE_SIZE, Reference, RunMeans, checks, last_values, regressions,
    report,
};
use isotherm_sim::{Fine, Grid, Model, STEPS_PER_YEAR, result_fields};

/// The years of the run. A stable run stops earlier.
const YEARS: u64 = 30;

#[test]
fn the_cells_of_the_reference_are_the_cells_of_the_grid() {
    let reference = Reference::earth();
    let grid = Grid::new(reference.face_size);
    for (i, &(lat, lon)) in reference.centers.iter().enumerate() {
        let (a, b) = grid.lat_lon(i);
        let dlon = (b.to_degrees() - lon + 540.0) % 360.0 - 180.0;
        assert!((a.to_degrees() - lat).abs() < 1e-3, "cell {i}");
        assert!(dlon.abs() < 1e-3 || lat.abs() > 89.99, "cell {i}");
    }
}

/// The run of the Earth preset on the grid of the observations.
fn run() -> Model {
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::new(&world, OBSERVATION_FACE_SIZE);
    model.run(YEARS * u64::from(STEPS_PER_YEAR));
    model
}

#[test]
fn no_check_of_the_earth_preset_gets_worse() {
    let model = run();
    let world = isotherm_import::earth().unwrap();
    let fields = result_fields(model.means(), model.end()).unwrap();
    let field = |output| {
        &fields[model
            .means()
            .outputs()
            .iter()
            .position(|&o| o == output)
            .unwrap()]
    };
    let fine = Fine::new(&world, model.grid(), model.setup().lapse);
    let checks = checks(
        &RunMeans {
            grid: model.grid(),
            land: model.land(),
            temperature: field(Output::Temperature),
            ice_cover: field(Output::IceCover),
            radius_m: world.planet.radius_m,
            fine: Some(&fine),
        },
        &Reference::earth(),
    )
    .unwrap();
    eprintln!("after {} years:\n{}", model.year(), report(&checks));
    let regressions = regressions(&checks, &last_values());
    assert!(regressions.is_empty(), "{}", regressions.join("\n"));
}

#[test]
fn the_tibetan_plateau_has_little_ice_in_august_and_its_july_is_near_observations() {
    let model = run();
    let grid = model.grid();
    let reference = Reference::earth();
    let means = model.means();
    let august = means.field(Output::IceCover).get(Period::Month(7)).unwrap();
    let july = means
        .field(Output::Temperature)
        .get(Period::Month(6))
        .unwrap();
    let (mut ice, mut weight, mut count) = (0.0, 0.0, 0);
    let (mut model_july, mut observed_july, mut observed_weight) = (0.0, 0.0, 0.0);
    for (i, &cover) in august.iter().enumerate() {
        let (lat, lon) = grid.lat_lon(i);
        let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
        let plateau = (27.0..40.0).contains(&lat) && (75.0..105.0).contains(&lon);
        if !(plateau && model.land()[i] && model.height_m()[i] > 4300.0) {
            continue;
        }
        let w = grid.area(i);
        ice += f64::from(cover) * w;
        weight += w;
        count += 1;
        if let CellReference::Land(obs) = &reference.cells[i] {
            model_july += f64::from(july[i]) * w;
            observed_july += obs[6] * w;
            observed_weight += w;
        }
    }
    let cover = ice / weight;
    let (model_july, observed_july) = (
        model_july / observed_weight,
        observed_july / observed_weight,
    );
    eprintln!(
        "{count} cells above 4,300 m: ice cover in August {cover:.3}, July {model_july:.1} °C, observed {observed_july:.1} °C"
    );
    assert!(count >= 10, "{count}");
    assert!(cover < 0.10, "{cover}");
    assert!(
        (model_july - observed_july).abs() < 3.0,
        "{model_july} {observed_july}"
    );
}
