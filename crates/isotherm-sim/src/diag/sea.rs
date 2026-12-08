//! The currents and their heat. The gyres of tier 2 give the currents from
//! the stress of the wind of each month. The heat of a current is relative
//! to its latitude: water keeps part of the zonal-mean temperature of the
//! latitude it comes from. An overturning carries heat to the sea poleward
//! of 40° in a hemisphere with no circumpolar channel, with the size of the
//! observed Atlantic overturning (Johns et al. 2011).

use std::collections::BinaryHeap;

use super::{Planet, Tune};
use crate::Circulation;
use crate::grid::{Vector, add, dot, normalize, scale};

/// The currents of each month, in m/s, and the upwelling, in 1/s of the
/// surface layer.
pub struct Currents {
    pub current: [Vec<Vector>; 12],
    pub upwelling: [Vec<f64>; 12],
}

/// Solves the gyres for the wind of each month.
pub fn currents(
    p: &Planet,
    t_k: &[Vec<f64>; 12],
    east: &[Vec<f64>; 12],
    north: &[Vec<f64>; 12],
) -> Currents {
    let mut c = Circulation::new(&p.grid, &p.setup, &t_k[0]);
    let mut current: [Vec<Vector>; 12] = Default::default();
    let mut upwelling: [Vec<f64>; 12] = Default::default();
    for m in 0..12 {
        let t_c: Vec<f64> = t_k[m].iter().map(|t| t - 273.15).collect();
        c.month_end(&p.grid, &p.setup, &t_c, &east[m], &north[m]);
        current[m] = c.current().to_vec();
        upwelling[m] = c.upwelling().to_vec();
    }
    Currents { current, upwelling }
}

/// The anomaly of the sea temperature that the currents carry, in K, for
/// the mean current `u` and the sea-level temperature `t`, in K.
pub fn current_anomaly(p: &Planet, tune: &Tune, u: &[Vector], t: &[f64]) -> Vec<f64> {
    let s = &p.setup;
    let cells = p.len();
    let sea_t: Vec<f64> = (0..cells)
        .map(|i| if s.land[i] { f64::NAN } else { t[i] })
        .collect();
    let z = zonal_sea(p, &sea_t);
    let step = 100e3 / s.radius_m;
    let steps = (tune.current_trace_m / 100e3).round() as usize;
    let mut anomaly = vec![0.0; cells];
    for i in 0..cells {
        if s.land[i] {
            continue;
        }
        let mut x = p.grid.center(i);
        let mut cell = i;
        let mut weight = 0.0;
        for _ in 0..steps {
            let v = u[cell];
            let speed = dot(v, v).sqrt();
            if speed < 1e-6 {
                break;
            }
            weight += (speed / tune.current_fade_m_s).min(1.0) / steps as f64;
            let back = normalize(add(x, scale(v, -step / speed)));
            let next = p.grid.cell_of(back);
            if s.land[next] {
                break;
            }
            x = back;
            cell = next;
        }
        let here = z.at(p.lat[i]);
        let there = z.at(p.grid.lat_lon(cell).0);
        anomaly[i] = weight * (there - here);
    }
    // Balanced in each band of latitude.
    let masked: Vec<f64> = (0..cells)
        .map(|i| if s.land[i] { f64::NAN } else { anomaly[i] })
        .collect();
    let mean = zonal_sea(p, &masked);
    (0..cells)
        .map(|i| {
            if s.land[i] {
                0.0
            } else {
                anomaly[i] - mean.at(p.lat[i])
            }
        })
        .collect()
}

/// Zonal means of the finite values in bands of 2°, filled across empty
/// bands.
pub struct Zonal(Vec<f64>);

impl Zonal {
    pub fn at(&self, lat: f64) -> f64 {
        let x = ((lat.to_degrees() + 90.0) / 2.0 - 0.5).clamp(0.0, (self.0.len() - 1) as f64);
        let k = (x as usize).min(self.0.len() - 2);
        let f = x - k as f64;
        self.0[k] * (1.0 - f) + self.0[k + 1] * f
    }
}

pub fn zonal_sea(p: &Planet, x: &[f64]) -> Zonal {
    const BANDS: usize = 90;
    let mut s = vec![[0.0f64; 2]; BANDS];
    for i in 0..p.len() {
        if x[i].is_finite() {
            let b = (((p.lat[i].to_degrees() + 90.0) / 2.0) as usize).min(BANDS - 1);
            s[b][0] += x[i] * p.grid.area(i);
            s[b][1] += p.grid.area(i);
        }
    }
    let mut v: Vec<Option<f64>> = s
        .iter()
        .map(|a| (a[1] > 0.0).then(|| a[0] / a[1]))
        .collect();
    // Fill the empty bands from the nearest band with a value.
    let known: Vec<usize> = (0..BANDS).filter(|&b| v[b].is_some()).collect();
    if known.is_empty() {
        return Zonal(vec![0.0; BANDS]);
    }
    for b in 0..BANDS {
        if v[b].is_none() {
            let k = *known.iter().min_by_key(|&&k| k.abs_diff(b)).unwrap();
            v[b] = v[k];
        }
    }
    Zonal(v.into_iter().map(Option::unwrap).collect())
}

/// The heat of the overturning of each cell, in W/m², with the global
/// removal that balances it.
pub fn overturning(p: &Planet, tune: &Tune) -> Vec<f64> {
    let s = &p.setup;
    let cells = p.len();
    let r = s.radius_m;
    let mut heat = vec![0.0; cells];
    let mut added = 0.0;
    for h in 0..2 {
        let sign = if h == 0 { 1.0 } else { -1.0 };
        if has_channel(p, sign) {
            continue;
        }
        // The distance by sea from the polar sea.
        let mut dist = vec![f64::INFINITY; cells];
        let mut heap = BinaryHeap::new();
        for i in 0..cells {
            if !s.land[i] && sign * p.lat[i] > tune.polar_sea_deg.to_radians() {
                dist[i] = 0.0;
                heap.push(Entry(0.0, i));
            }
        }
        while let Some(Entry(d, i)) = heap.pop() {
            let d = -d;
            if d > dist[i] {
                continue;
            }
            for e in p.grid.edges(i) {
                let j = e.neighbor as usize;
                let nd = d + e.distance * r;
                if !s.land[j] && nd < dist[j] {
                    dist[j] = nd;
                    heap.push(Entry(-nd, j));
                }
            }
        }
        let mut w = vec![0.0; cells];
        let mut total = 0.0;
        for i in 0..cells {
            let lat = sign * p.lat[i].to_degrees();
            if s.land[i] || !dist[i].is_finite() || lat < 40.0 {
                continue;
            }
            let ramp = ((lat - 40.0) / 15.0).clamp(0.0, 1.0);
            w[i] = (-dist[i] / tune.overturning_length_m).exp() * ramp;
            total += w[i] * p.grid.area(i) * r * r;
        }
        if total > 0.0 {
            for i in 0..cells {
                heat[i] += tune.overturning_w * w[i] / total;
            }
            added += tune.overturning_w;
        }
    }
    let removal = added / (4.0 * std::f64::consts::PI * r * r);
    heat.iter().map(|q| q - removal).collect()
}

/// A band of latitude between 35° and 75° of the hemisphere of `sign` that
/// is all sea.
fn has_channel(p: &Planet, sign: f64) -> bool {
    const BANDS: usize = 40;
    let mut land = [false; BANDS];
    let mut seen = [false; BANDS];
    for i in 0..p.len() {
        let lat = sign * p.lat[i].to_degrees();
        if (35.0..75.0).contains(&lat) {
            let b = ((lat - 35.0) as usize).min(BANDS - 1);
            seen[b] = true;
            land[b] |= p.setup.land[i];
        }
    }
    (0..BANDS).any(|b| seen[b] && !land[b])
}

#[derive(PartialEq)]
struct Entry(f64, usize);

impl Eq for Entry {}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Entry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0).then(self.1.cmp(&other.1))
    }
}

/// The yearly mean of the currents of each month.
pub fn mean_current(c: &Currents) -> Vec<Vector> {
    let cells = c.current[0].len();
    (0..cells)
        .map(|i| {
            let mut v = [0.0; 3];
            for m in 0..12 {
                v = add(v, scale(c.current[m][i], 1.0 / 12.0));
            }
            v
        })
        .collect()
}
