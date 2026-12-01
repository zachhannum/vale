//! The 3D core: the levels, the semi-implicit matrix, and the steps of the
//! dry atmosphere. The speeds are those of `simatrix.py` of the prototype.

use isotherm_sim::dycore::implicit::Implicit;
use isotherm_sim::dycore::vertical::{KAPPA, Levels, R};

const P0: f64 = 1.0e5;

#[test]
fn the_gravity_speeds_of_the_modes_match_the_prototype() {
    // The first five speeds of `simatrix.py`, at T_r = 300 K.
    let cases: [(&str, Levels, [f64; 5]); 3] = [
        (
            "hs20",
            Levels::equal_sigma(20, P0),
            [341.0, 181.0, 97.0, 60.0, 42.0],
        ),
        (
            "plan16",
            Levels::plan(16, P0),
            [344.0, 214.0, 130.0, 85.0, 59.0],
        ),
        (
            "plan12",
            Levels::plan(12, P0),
            [343.0, 205.0, 120.0, 76.0, 51.0],
        ),
    ];
    let lamb = (R * 300.0 / (1.0 - KAPPA)).sqrt();
    for (name, levels, reference) in cases {
        let imp = Implicit::new(&levels, 300.0);
        let c = imp.speeds();
        println!(
            "{name}: {:?}, asymmetry {:.1e}, Lamb {lamb:.1}",
            &c[..5],
            imp.asymmetry
        );
        for (m, r) in reference.iter().enumerate() {
            assert!(
                (c[m] - r).abs() < 1.0,
                "{name} mode {m}: {} against {r}",
                c[m]
            );
        }
        assert!((c[0] / lamb - 1.0).abs() < 0.02, "{name}: Lamb wave");
        assert!(imp.asymmetry < 1e-12, "{name}: asymmetry {}", imp.asymmetry);
        assert!(c.iter().all(|&c| c > 0.0));
    }
}
