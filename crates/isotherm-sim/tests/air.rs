//! The air model: the flux operator of the damped mode, the solve, the
//! zonal model, and the mode D on the grids.

use isotherm_sim::grid::{cross, dot, scale, sub};
use isotherm_sim::ops::Stencil;
use isotherm_sim::{Grid, Vector};

/// A smooth field that is not an eigenfunction of the Laplacian.
fn smooth(grid: &Grid) -> Vec<f64> {
    (0..grid.len())
        .map(|i| {
            let [x, y, z] = grid.center(i);
            (2.0 * x + 0.5).sin() * y + z * z * z - 0.3 * x * y * z
        })
        .collect()
}

/// A field that is not smooth, from a fixed generator.
fn random(grid: &Grid) -> Vec<f64> {
    let mut s = 12345_u64;
    (0..grid.len())
        .map(|_| {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (s >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        })
        .collect()
}

fn coefficients(grid: &Grid) -> (Vec<f64>, Vec<f64>) {
    let a = (0..grid.len())
        .map(|i| 2.0 + grid.center(i)[2] * grid.center(i)[0])
        .collect();
    let b = (0..grid.len())
        .map(|i| 3.0 * grid.center(i)[2] - grid.center(i)[1])
        .collect();
    (a, b)
}

#[test]
fn the_rows_of_the_flux_operator_sum_to_zero() {
    for n in [8, 16] {
        let grid = Grid::new(n);
        let (a, b) = coefficients(&grid);
        let stencil = Stencil::damped(&grid, &a, &b, 1.0);
        let ones = vec![1.0; grid.len()];
        let mut out = vec![0.0; grid.len()];
        stencil.apply(&ones, &mut out);
        let worst = out.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        assert!(worst < 1e-12, "n {n}: {worst}");
    }
}

#[test]
fn the_flux_operator_conserves_the_sum_of_its_field() {
    for n in [8, 16] {
        let grid = Grid::new(n);
        let (a, b) = coefficients(&grid);
        let stencil = Stencil::damped(&grid, &a, &b, 1.0);
        let q = random(&grid);
        let mut out = vec![0.0; grid.len()];
        stencil.apply(&q, &mut out);
        let sum: f64 = (0..grid.len()).map(|i| grid.area(i) * out[i]).sum();
        let size: f64 = (0..grid.len()).map(|i| grid.area(i) * out[i].abs()).sum();
        assert!(sum.abs() < 1e-12 * size, "n {n}: {}", sum / size);
    }
}

#[test]
fn a_constant_b_gives_no_divergence_of_the_rotated_gradient() {
    for n in [8, 16, 32, 64] {
        let grid = Grid::new(n);
        let ones = vec![1.0; grid.len()];
        let zeros = vec![0.0; grid.len()];
        let q = smooth(&grid);
        let (mut rotated, mut plain) = (vec![0.0; grid.len()], vec![0.0; grid.len()]);
        Stencil::damped(&grid, &zeros, &ones, 1.0).apply(&q, &mut rotated);
        Stencil::damped(&grid, &ones, &zeros, 1.0).apply(&q, &mut plain);
        let size = plain.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        let worst = rotated.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        assert!(worst < 1e-10 * size, "n {n}: {}", worst / size);
    }
}

/// The gradient of the field of `smooth`, as a tangent vector.
fn smooth_gradient([x, y, z]: Vector) -> Vector {
    let g = [
        2.0 * (2.0 * x + 0.5).cos() * y - 0.3 * y * z,
        (2.0 * x + 0.5).sin() - 0.3 * x * z,
        3.0 * z * z - 0.3 * x * y,
    ];
    sub(g, scale([x, y, z], dot(g, [x, y, z])))
}

#[test]
fn the_b_part_of_a_varying_coefficient_converges_to_the_advective_form() {
    // ∇·(B k×∇q) = (k×∇q)·∇B, with B = z, so ∇B is the tangent part of
    // the unit vector up. The cells on the edge of a face are left out:
    // there, the mean of the cells at a cube corner is first order.
    let mut errors = Vec::new();
    for n in [16, 32, 64] {
        let grid = Grid::new(n);
        let b: Vec<f64> = (0..grid.len()).map(|i| grid.center(i)[2]).collect();
        let zeros = vec![0.0; grid.len()];
        let q = smooth(&grid);
        let mut out = vec![0.0; grid.len()];
        Stencil::damped(&grid, &zeros, &b, 1.0).apply(&q, &mut out);
        let (mut worst, mut size) = (0.0_f64, 0.0_f64);
        for (i, &got) in out.iter().enumerate() {
            let c = grid.center(i);
            let grad_b = sub([0.0, 0.0, 1.0], scale(c, c[2]));
            let exact = dot(cross(c, smooth_gradient(c)), grad_b);
            size = size.max(exact.abs());
            let (_, x, y) = grid.face_xy(i);
            if x.min(y).min(n - 1 - x).min(n - 1 - y) > 0 {
                worst = worst.max((got - exact).abs());
            }
        }
        errors.push(worst / size);
    }
    assert!(
        errors[2] < 0.01 && errors[2] < errors[0] / 8.0,
        "{errors:?}"
    );
}
