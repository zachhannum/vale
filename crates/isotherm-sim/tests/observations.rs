//! The Earth preset against observations.
//!
//! The CI Earth job makes the same checks with the app. Run these tests with
//! `cargo test --release -p isotherm-sim --test observations -- --ignored`.

use isotherm_fields::{Output, Period};
use isotherm_sim::observations::{
    CellReference, OBSERVATION_FACE_SIZE, Reference, RunMeans, Source, checks, failures, koppen,
    koppen_report, last_values, report, update_last_values,
};
use isotherm_sim::{Fine, Model, STEPS_PER_YEAR, result_fields};

/// The years of the run. A stable run stops earlier.
const YEARS: u64 = 30;

/// The run of the Earth preset on the grid of the observations.
fn run() -> Model {
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::new(&world, OBSERVATION_FACE_SIZE);
    model.run(YEARS * u64::from(STEPS_PER_YEAR));
    model
}

#[test]
#[ignore = "slow: runs locally"]
fn no_check_of_the_earth_preset_gets_worse() {
    let model = run();
    let world = isotherm_import::earth().unwrap();
    let fields = result_fields(model.means(), model.end()).unwrap();
    let fine = Fine::new(&world, model.grid(), model.setup().lapse);
    let run = RunMeans {
        grid: model.grid(),
        land: model.land(),
        height_m: &model.setup().height_m,
        fields: model
            .means()
            .outputs()
            .iter()
            .copied()
            .zip(&fields)
            .collect(),
        radius_m: world.planet.radius_m,
        fine: Some(&fine),
        finished: None,
    };
    let reference = Reference::earth(OBSERVATION_FACE_SIZE).unwrap();
    let mut checks = checks(&run, &reference).unwrap();
    let score = koppen(&run, &reference).unwrap();
    checks.extend(score.checks.iter().cloned());
    let last = last_values(Source::Run, OBSERVATION_FACE_SIZE).unwrap();
    eprintln!(
        "after {} years:\n{}\n{}",
        model.year(),
        report(&checks, &last),
        koppen_report(&score)
    );
    update_last_values(Source::Run, OBSERVATION_FACE_SIZE, &checks).unwrap();
    let failures = failures(&checks, &last);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "slow: runs locally"]
fn the_tibetan_plateau_has_little_ice_in_august_and_its_july_is_near_observations() {
    let model = run();
    let grid = model.grid();
    let reference = Reference::earth(OBSERVATION_FACE_SIZE).unwrap();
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
        if let CellReference::Land(obs) = reference.cell(i) {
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
