use super::*;

fn list(layers: &[(f64, f64)], strength: f64) -> Option<RockList> {
    let layer = |&(thickness, hardness)| RockLayer {
        thickness,
        hardness,
    };
    let variation = Variation { seed: 1, strength };
    RockList::new(layers.iter().map(layer).collect(), variation)
}

#[test]
fn a_list_refuses_wrong_values() {
    let last = (0.0, 1.0);
    for layers in [
        &[][..],
        &[(0.0, 1.0), last],
        &[(-1.0, 1.0), last],
        &[(f64::NAN, 1.0), last],
        &[(f64::INFINITY, 1.0), last],
        &[(1e9, 1.0), last],
        &[(10.0, 1.5)],
        &[(10.0, f64::NAN), last],
        &[last; MAX_ROCK_LAYERS + 1],
        &[(1.0, 0.5); MAX_ROCK_LAYERS + 1],
    ] {
        assert!(list(layers, 0.0).is_none(), "{layers:?}");
    }
    for strength in [-0.1, f64::NAN, f64::INFINITY, MAX_VARIATION + 0.1] {
        assert!(list(&[last], strength).is_none(), "{strength}");
    }
    assert!(list(&[(1.0, 0.5); MAX_ROCK_LAYERS], 1.0).is_some());
}

#[test]
fn a_depth_gives_its_layer_and_a_mean_hardness() {
    let list = list(&[(1000.0, 0.0), (2000.0, 1.0), (5.0, 0.2)], 0.0).unwrap();
    let layers = [-5.0, 999.0, 1000.0, 2999.0, 3000.0, 1e6].map(|depth| list.layer(depth));
    assert_eq!(layers, [0, 0, 1, 1, 2, 2]);
    for (depth, hardness) in [(-1e6, 0.0), (500.0, 0.0), (2000.0, 1.0), (1e6, 0.2)] {
        assert!((list.hardness(depth) - hardness).abs() < 1e-6, "{depth}");
    }
    let edge = list.hardness(1000.0);
    assert!(0.4 < edge && edge < 0.7, "{edge}");
}

/// A saved project holds the list, but not the generator. This test fails if
/// a change of the generator gives other lists for new layers.
#[test]
fn a_seed_gives_a_fixed_list() {
    let list = RockList::mixed(77);
    let first: Vec<_> = (list.layers()[..4].iter())
        .map(|l| (l.thickness, l.hardness))
        .collect();
    assert_eq!(
        first,
        [(327.0, 0.12), (281.0, 0.84), (731.0, 0.13), (447.0, 0.92)]
    );
    assert_eq!(list.layers().len(), 63);
    assert_eq!(list.variation().seed, 77);
    for seed in 0..200 {
        let list = RockList::mixed(seed);
        let depth: f64 = list.layers().iter().map(|l| l.thickness).sum();
        assert!(depth > 29_000.0, "{depth}");
        let again = RockList::new(list.layers().to_vec(), list.variation());
        assert_eq!(again, Some(list));
    }
    assert!(RockList::mixed(1) != RockList::mixed(2));
}

/// Another formula moves the layers of each saved project.
#[test]
fn the_variation_of_the_thickness_has_a_fixed_formula() {
    let list = list(&[(0.0, 1.0)], 1.2).unwrap();
    for (dir, want) in [
        ([1.0, 0.0, 0.0], 1.3697939982851863),
        ([0.0, -1.0, 0.0], 1.6595496460860724),
        ([0.6, 0.48, 0.64], 1.1251818955973163),
        ([-0.36, 0.48, -0.8], 0.7789112982088103),
    ] {
        let got = list.stretch(dir);
        assert!((got - want).abs() < 1e-9, "{dir:?}: {got}");
    }
}
