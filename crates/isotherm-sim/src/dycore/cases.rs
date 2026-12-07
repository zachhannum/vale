//! The initial conditions of the shallow-water tests of Williamson et al.
//! (1992) and Galewsky et al. (2004), at the cells and the edges of a
//! [`Mesh`]. The depth is at the cell centers, and the wind is the
//! covariant component along the geodesic of each edge.

use std::f64::consts::PI;

use crate::dycore::Mesh;
use crate::grid::{Vector, cross, dot, normalize, scale};

pub const RADIUS: f64 = 6.37122e6;
pub const OMEGA: f64 = 7.292e-5;
pub const GRAVITY: f64 = 9.80616;

/// A test case.
pub struct Case {
    /// The depth at the cell centers.
    pub h: Vec<f64>,
    /// The covariant wind at the edges.
    pub u: Vec<f64>,
    /// The height of the ground at the cell centers.
    pub hs: Vec<f64>,
    /// The axis of the rotation of the planet.
    pub axis: Vector,
}

/// The latitude and the longitude of a unit vector.
pub fn lat_lon(x: Vector) -> (f64, f64) {
    (x[2].clamp(-1.0, 1.0).asin(), x[1].atan2(x[0]))
}

/// The Coriolis parameter at the vertices.
pub fn coriolis(mesh: &Mesh, omega: f64, axis: Vector) -> Vec<f64> {
    mesh.vert_pos
        .iter()
        .map(|&p| 2.0 * omega * dot(p, axis))
        .collect()
}

/// The covariant wind of a vector field at the midpoints of the edges.
fn wind(mesh: &Mesh, field: impl Fn(Vector) -> Vector) -> Vec<f64> {
    (0..mesh.edges)
        .map(|e| dot(field(mesh.edge_mid[e]), mesh.edge_t[e]))
        .collect()
}

/// The vector of a wind with an eastward part `ue` and a northward part
/// `vn` at a unit vector.
fn east_north(x: Vector, ue: f64, vn: f64) -> Vector {
    let east = normalize(cross([0.0, 0.0, 1.0], x));
    let north = cross(x, east);
    [
        ue * east[0] + vn * north[0],
        ue * east[1] + vn * north[1],
        ue * east[2] + vn * north[2],
    ]
}

/// The axis of the solid-body rotation of tests 1 and 2 for an angle
/// `alpha` to the axis of the planet.
pub fn tilted_axis(alpha: f64) -> Vector {
    [-alpha.sin(), 0.0, alpha.cos()]
}

/// Test 1, the cosine bell. The tracer is `h`. The wind is a solid-body
/// rotation of 12 days about the axis at `alpha`, and the planet rotates
/// about the same axis. Returns the case.
pub fn williamson1(mesh: &Mesh, alpha: f64) -> Case {
    let w = tilted_axis(alpha);
    let u0 = 2.0 * PI * RADIUS / (12.0 * 86400.0);
    let (h0, r0) = (1000.0, RADIUS / 3.0);
    let (lc, tc) = (1.5 * PI, 0.0_f64);
    let h = mesh
        .cell_center
        .iter()
        .map(|&x| {
            let (lat, lon) = lat_lon(x);
            let r = RADIUS
                * (tc.sin() * lat.sin() + tc.cos() * lat.cos() * (lon - lc).cos())
                    .clamp(-1.0, 1.0)
                    .acos();
            if r < r0 {
                0.5 * h0 * (1.0 + (PI * r / r0).cos())
            } else {
                0.0
            }
        })
        .collect();
    Case {
        h,
        u: wind(mesh, |x| scale(cross(w, x), u0)),
        hs: vec![0.0; mesh.cells],
        axis: w,
    }
}

/// Test 2, the steady geostrophic flow, at the angle `alpha`.
pub fn williamson2(mesh: &Mesh, alpha: f64) -> Case {
    let w = tilted_axis(alpha);
    let u0 = 2.0 * PI * RADIUS / (12.0 * 86400.0);
    let gh0 = 2.94e4;
    let h = mesh
        .cell_center
        .iter()
        .map(|&x| (gh0 - (RADIUS * OMEGA * u0 + 0.5 * u0 * u0) * dot(x, w).powi(2)) / GRAVITY)
        .collect();
    Case {
        h,
        u: wind(mesh, |x| scale(cross(w, x), u0)),
        hs: vec![0.0; mesh.cells],
        axis: w,
    }
}

/// Test 5, the flow over an isolated mountain.
pub fn williamson5(mesh: &Mesh) -> Case {
    let (u0, h0, hs0) = (20.0, 5960.0, 2000.0);
    let (lc, pc, r0) = (1.5 * PI, PI / 6.0, PI / 9.0);
    let hs: Vec<f64> = mesh
        .cell_center
        .iter()
        .map(|&x| {
            let (lat, lon) = lat_lon(x);
            let r = (r0 * r0)
                .min((lon.rem_euclid(2.0 * PI) - lc).powi(2) + (lat - pc).powi(2))
                .sqrt();
            hs0 * (1.0 - r / r0)
        })
        .collect();
    let h = mesh
        .cell_center
        .iter()
        .zip(&hs)
        .map(|(&x, hs)| {
            let (lat, _) = lat_lon(x);
            h0 - (RADIUS * OMEGA * u0 + 0.5 * u0 * u0) * lat.sin().powi(2) / GRAVITY - hs
        })
        .collect();
    Case {
        h,
        u: wind(mesh, |x| scale(cross([0.0, 0.0, 1.0], x), u0)),
        hs,
        axis: [0.0, 0.0, 1.0],
    }
}

/// The depth of the Rossby–Haurwitz wave of test 6 at a latitude and a
/// longitude, in m.
pub fn rossby_haurwitz_depth(lat: f64, lon: f64) -> f64 {
    let (w, k, r) = (7.848e-6, 7.848e-6, 4.0_f64);
    let h0 = 8000.0;
    let a = RADIUS;
    let c = lat.cos();
    let aa = w / 2.0 * (2.0 * OMEGA + w) * c * c
        + k * k / 4.0
            * c.powf(2.0 * r)
            * ((r + 1.0) * c * c + (2.0 * r * r - r - 2.0) - 2.0 * r * r / (c * c));
    let bb = 2.0 * (OMEGA + w) * k / ((r + 1.0) * (r + 2.0))
        * c.powf(r)
        * ((r * r + 2.0 * r + 2.0) - (r + 1.0) * (r + 1.0) * c * c);
    let cc = k * k / 4.0 * c.powf(2.0 * r) * ((r + 1.0) * c * c - (r + 2.0));
    h0 + a * a / GRAVITY * (aa + bb * (r * lon).cos() + cc * (2.0 * r * lon).cos())
}

/// The angular speed of the pattern of test 6, in rad/s.
pub fn rossby_haurwitz_speed() -> f64 {
    let (w, r) = (7.848e-6, 4.0);
    (r * (3.0 + r) * w - 2.0 * OMEGA) / ((1.0 + r) * (2.0 + r))
}

/// Test 6, the Rossby–Haurwitz wave of wave number 4.
pub fn williamson6(mesh: &Mesh) -> Case {
    let (w, k, r) = (7.848e-6, 7.848e-6, 4.0_f64);
    let a = RADIUS;
    let h = mesh
        .cell_center
        .iter()
        .map(|&x| {
            let (lat, lon) = lat_lon(x);
            rossby_haurwitz_depth(lat, lon)
        })
        .collect();
    let u = wind(mesh, |x| {
        let (lat, lon) = lat_lon(x);
        let c = lat.cos();
        let ue =
            a * w * c + a * k * c.powf(r - 1.0) * (r * lat.sin().powi(2) - c * c) * (r * lon).cos();
        let vn = -a * k * r * c.powf(r - 1.0) * lat.sin() * (r * lon).sin();
        east_north(x, ue, vn)
    });
    Case {
        h,
        u,
        hs: vec![0.0; mesh.cells],
        axis: [0.0, 0.0, 1.0],
    }
}

/// The zonal wind of the jet of Galewsky et al. (2004).
fn jet(lat: f64) -> f64 {
    let (u_max, lat0) = (80.0, PI / 7.0);
    let lat1 = 0.5 * PI - lat0;
    let en = (-4.0 / (lat1 - lat0).powi(2)).exp();
    if lat > lat0 && lat < lat1 {
        u_max / en * (1.0 / ((lat - lat0) * (lat - lat1))).exp()
    } else {
        0.0
    }
}

/// The depth of the balanced jet of Galewsky et al. (2004) at a latitude, up
/// to a constant: `g h = −∫ a u (f + u tan φ / a) dφ`. The integral is by
/// Simpson's rule from the south edge of the jet.
fn jet_depth(lat: f64) -> f64 {
    let lat0 = PI / 7.0;
    if lat <= lat0 {
        return 0.0;
    }
    let steps = 2000;
    let dl = (lat - lat0) / steps as f64;
    let f = |p: f64| {
        let u = jet(p);
        RADIUS * u * (2.0 * OMEGA * p.sin() + u * p.tan() / RADIUS)
    };
    let mut sum = f(lat0) + f(lat);
    for i in 1..steps {
        sum += f(lat0 + i as f64 * dl) * if i % 2 == 1 { 4.0 } else { 2.0 };
    }
    -sum * dl / 3.0 / GRAVITY
}

/// The barotropic jet of Galewsky et al. (2004), with the perturbation of
/// the depth if `perturbed`. The mean depth is 10 km.
pub fn galewsky(mesh: &Mesh, perturbed: bool) -> Case {
    let mut h: Vec<f64> = mesh
        .cell_center
        .iter()
        .map(|&x| jet_depth(lat_lon(x).0))
        .collect();
    let total: f64 = mesh.cell_area.iter().sum();
    let mean: f64 = h
        .iter()
        .zip(&mesh.cell_area)
        .map(|(h, a)| h * a)
        .sum::<f64>()
        / total;
    let (hat, alpha, beta, lat2) = (120.0, 1.0 / 3.0, 1.0 / 15.0, PI / 4.0);
    for (h, &x) in h.iter_mut().zip(&mesh.cell_center) {
        *h += 10_000.0 - mean;
        if perturbed {
            let (lat, lon) = lat_lon(x);
            *h += hat
                * lat.cos()
                * (-(lon / alpha).powi(2)).exp()
                * (-((lat2 - lat) / beta).powi(2)).exp();
        }
    }
    Case {
        h,
        u: wind(mesh, |x| east_north(x, jet(lat_lon(x).0), 0.0)),
        hs: vec![0.0; mesh.cells],
        axis: [0.0, 0.0, 1.0],
    }
}

/// The mass-flux-free normal wind of the solid-body rotation of test 1 at
/// the angle `alpha`, per unit length, from the stream function
/// `ψ = −a u0 (w · x)` at the two vertices of each edge. Its divergence is
/// zero to rounding.
pub fn solid_body_normal_wind(mesh: &Mesh, alpha: f64) -> Vec<f64> {
    let w = tilted_axis(alpha);
    let u0 = 2.0 * PI * RADIUS / (12.0 * 86400.0);
    let psi = |p: Vector| -RADIUS * u0 * dot(p, w);
    (0..mesh.edges)
        .map(|e| {
            let [v1, v2] = mesh.edge_verts[e];
            let (p1, p2) = (mesh.vert_pos[v1 as usize], mesh.vert_pos[v2 as usize]);
            let along = dot(
                mesh.edge_s[e],
                [p2[0] - p1[0], p2[1] - p1[1], p2[2] - p1[2]],
            );
            let d = (psi(p2) - psi(p1)) * along.signum();
            -d / (mesh.edge_len[e] * RADIUS)
        })
        .collect()
}
