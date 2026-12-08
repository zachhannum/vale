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
    pub downwelling: [Vec<f64>; 12],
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
    let mut downwelling: [Vec<f64>; 12] = Default::default();
    for m in 0..12 {
        let t_c: Vec<f64> = t_k[m].iter().map(|t| t - 273.15).collect();
        c.month_end(&p.grid, &p.setup, &t_c, &east[m], &north[m]);
        current[m] = c.current().to_vec();
        upwelling[m] = c.upwelling().to_vec();
        downwelling[m] = c.downwelling().to_vec();
    }
    Currents {
        current,
        upwelling,
        downwelling,
    }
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
    let gyre = std::env::var("DIAG_GYRE").is_ok();
    // The gyres: the current less the zonal mean of its meridional part,
    // which is the Ekman drift of the subtropical cells.
    let north: Vec<f64> = (0..cells)
        .map(|i| {
            if s.land[i] {
                f64::NAN
            } else {
                dot(u[i], p.north[i])
            }
        })
        .collect();
    let drift = zonal_sea(p, &north);
    let u: Vec<Vector> = (0..cells)
        .map(|i| {
            if gyre && !s.land[i] {
                add(u[i], scale(p.north[i], -drift.at(p.lat[i])))
            } else {
                u[i]
            }
        })
        .collect();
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
        let (here, there) = if gyre {
            (t[i], t[cell])
        } else {
            (z.at(p.lat[i]), z.at(p.grid.lat_lon(cell).0))
        };
        anomaly[i] = weight * (there - here);
    }
    // Balanced in each band of latitude.
    let masked: Vec<f64> = (0..cells)
        .map(|i| if s.land[i] { f64::NAN } else { anomaly[i] })
        .collect();
    let mean = zonal_sea(p, &masked);
    let half = hemisphere_sea(p, &masked);
    (0..cells)
        .map(|i| {
            if s.land[i] {
                0.0
            } else if gyre {
                anomaly[i] - half[usize::from(p.lat[i] < 0.0)]
            } else {
                anomaly[i] - mean.at(p.lat[i])
            }
        })
        .collect()
}

/// The mean of the finite values of each hemisphere, north first.
pub fn hemisphere_sea(p: &Planet, x: &[f64]) -> [f64; 2] {
    let mut s = [[0.0f64; 2]; 2];
    for i in 0..p.len() {
        if x[i].is_finite() {
            let h = usize::from(p.lat[i] < 0.0);
            s[h][0] += x[i] * p.grid.area(i);
            s[h][1] += p.grid.area(i);
        }
    }
    s.map(|a| if a[1] > 0.0 { a[0] / a[1] } else { 0.0 })
}

/// The heat of the upwelling of each sea cell, in W/m², from the yearly
/// sea-level temperature `t_year`, in K, and the yearly latitudes of the
/// subtropical highs `edges`. The upwelled water is the thermocline water
/// that the subtropical cells subduct under the highs (McCreary and Lu
/// 1994), so it has the yearly zonal-mean temperature of the sea there.
/// The cells give the heat back to the sea from 10° to the highs, where
/// their heat transport converges (Klinger and Marotzke 2000), in the
/// share of the Ekman downwelling where the surface water subducts.
pub fn upwelling_heat(p: &Planet, c: &Currents, t_year: &[f64], edges: [f64; 2]) -> Vec<f64> {
    let s = &p.setup;
    let cells = p.len();
    let sea_t: Vec<f64> = (0..cells)
        .map(|i| if s.land[i] { f64::NAN } else { t_year[i] })
        .collect();
    let z = zonal_sea(p, &sea_t);
    let sub = edges.map(|e| z.at(e));
    let mut heat = vec![0.0; cells];
    let mut gained = [0.0f64; 2];
    let mut release = [0.0f64; 2];
    let inner = 10f64.to_radians();
    let down: Vec<f64> = (0..cells)
        .map(|i| (0..12).map(|m| c.downwelling[m][i]).sum::<f64>() / 12.0)
        .collect();
    for i in 0..cells {
        if s.land[i] {
            continue;
        }
        let h = usize::from(p.lat[i] < 0.0);
        let w = (0..12).map(|m| c.upwelling[m][i]).sum::<f64>() / 12.0;
        heat[i] = s.params.ocean_capacity * w * (sub[h] - t_year[i]).min(0.0);
        gained[h] -= heat[i] * p.grid.area(i);
        if p.lat[i].abs() > inner && p.lat[i].abs() < edges[h].abs() {
            release[h] += down[i] * p.grid.area(i);
        }
    }
    for i in 0..cells {
        if s.land[i] {
            continue;
        }
        let h = usize::from(p.lat[i] < 0.0);
        if p.lat[i].abs() > inner && p.lat[i].abs() < edges[h].abs() && release[h] > 0.0 {
            heat[i] += gained[h] * down[i] / release[h];
        }
    }
    heat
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
/// removal that balances it, for the yearly share of sea ice `ice` of each
/// cell. The heat leaves the sea only where it is open, because under the
/// ice it melts ice (Wagner and Eisenman 2015).
pub fn overturning(p: &Planet, tune: &Tune, ice: &[f64]) -> Vec<f64> {
    let s = &p.setup;
    let cells = p.len();
    let r = s.radius_m;
    let mut heat = vec![0.0; cells];
    let mut added = 0.0;
    for w in sinking(p, tune, ice).into_iter().flatten() {
        let total: f64 = (0..cells).map(|i| w[i] * p.grid.area(i) * r * r).sum();
        if total > 0.0 {
            for i in 0..cells {
                heat[i] += tune.overturning_w * w[i] / total;
            }
            added += tune.overturning_w;
        }
    }
    // The open sea gives the heat, because the land has no ocean.
    let open: f64 = (0..cells)
        .filter(|&i| !s.land[i])
        .map(|i| (1.0 - ice[i]) * p.grid.area(i) * r * r)
        .sum();
    let removal = added / open;
    if std::env::var("DIAG_DEBUG").is_ok() {
        for (la, lo) in [
            (45.0f64, -35.0f64),
            (55.0, -20.0),
            (62.0, -25.0),
            (68.0, 5.0),
            (58.0, -55.0),
            (80.0, 0.0),
            (80.0, 150.0),
            (50.0, -160.0),
            (75.0, 40.0),
        ] {
            let d = normalize([
                la.to_radians().cos() * lo.to_radians().cos(),
                la.to_radians().cos() * lo.to_radians().sin(),
                la.to_radians().sin(),
            ]);
            let i = p.grid.cell_of(d);
            eprintln!(
                "overturning {la},{lo} land {} heat {:.1} W/m2",
                s.land[i], heat[i]
            );
        }
    }
    (0..cells)
        .map(|i| {
            if s.land[i] {
                0.0
            } else {
                heat[i] - removal * (1.0 - ice[i])
            }
        })
        .collect()
}

/// The weight of each cell in the heat that the overturning of each
/// hemisphere gives up, north first, or none for a hemisphere with a
/// circumpolar channel.
fn sinking(p: &Planet, tune: &Tune, ice: &[f64]) -> [Option<Vec<f64>>; 2] {
    let s = &p.setup;
    let cells = p.len();
    let mut out = [None, None];
    for (h, slot) in out.iter_mut().enumerate() {
        let sign = if h == 0 { 1.0 } else { -1.0 };
        if has_channel(p, sign) {
            continue;
        }
        // The distance by sea from the polar sea, and of the polar sea
        // from its gateways.
        let polar = |i: usize| sign * p.lat[i] > tune.polar_sea_deg.to_radians();
        let dist = sea_distance(p, |i| polar(i));
        let gate = gateways(p, tune, sign);
        let inside = sea_distance(p, |i| {
            !polar(i) && sign * p.lat[i].to_degrees() >= 40.0 && gate[i] > 0.0
        });
        let mut w = vec![0.0; cells];
        for i in 0..cells {
            let lat = sign * p.lat[i].to_degrees();
            if s.land[i] || !dist[i].is_finite() || lat < 40.0 {
                continue;
            }
            let ramp = ((lat - 40.0) / 15.0).clamp(0.0, 1.0);
            // The warm water gives its heat on the way to the gateway, and
            // less of it farther into the polar sea.
            let d = if polar(i) { inside[i] } else { dist[i] };
            w[i] = (-d / tune.overturning_length_m).exp() * ramp * gate[i] * (1.0 - ice[i]);
        }
        *slot = Some(w);
    }
    out
}

/// The temperature of the deep water, in K, from the coldest monthly
/// temperature `coldest` of each sea cell: the winter surface of the sea
/// where the overturning gives up its heat and sinks. None with no
/// overturning.
pub fn deep_water(p: &Planet, tune: &Tune, ice: &[f64], coldest: &[f64]) -> Option<f64> {
    let (mut sum, mut weight) = (0.0, 0.0);
    for w in sinking(p, tune, ice).into_iter().flatten() {
        for i in 0..p.len() {
            sum += w[i] * p.grid.area(i) * coldest[i];
            weight += w[i] * p.grid.area(i);
        }
    }
    (weight > 0.0).then(|| sum / weight)
}

/// The distance by sea of each cell from the sea cells where `source` is
/// true, in m.
fn sea_distance(p: &Planet, source: impl Fn(usize) -> bool) -> Vec<f64> {
    let s = &p.setup;
    let r = s.radius_m;
    let cells = p.len();
    let mut dist = vec![f64::INFINITY; cells];
    let mut heap = BinaryHeap::new();
    for i in 0..cells {
        if !s.land[i] && source(i) {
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
    dist
}

/// The share of the overturning of each sea cell of the hemisphere of
/// `sign`. The warm water reaches the polar sea through the gateways, and
/// the deep water forms in the basin with the open gateway (Ferreira et al.
/// 2010). Each basin between 40° and the polar sea gets the width of its
/// gateway to the polar sea, relative to the widest gateway. The polar sea
/// gets 1.
fn gateways(p: &Planet, tune: &Tune, sign: f64) -> Vec<f64> {
    let s = &p.setup;
    let cells = p.len();
    let polar = tune.polar_sea_deg;
    let lat = |i: usize| sign * p.lat[i].to_degrees();
    let in_band = |i: usize| !s.land[i] && lat(i) >= 40.0 && lat(i) < polar;
    let mut basin = vec![usize::MAX; cells];
    let mut widths: Vec<f64> = Vec::new();
    for start in 0..cells {
        if !in_band(start) || basin[start] != usize::MAX {
            continue;
        }
        let id = widths.len();
        let mut width = 0.0;
        let mut stack = vec![start];
        basin[start] = id;
        while let Some(i) = stack.pop() {
            for e in p.grid.edges(i) {
                let j = e.neighbor as usize;
                if !s.land[j] && lat(j) >= polar {
                    width += e.length;
                } else if in_band(j) && basin[j] == usize::MAX {
                    basin[j] = id;
                    stack.push(j);
                }
            }
        }
        widths.push(width);
    }
    let widest = widths.iter().copied().fold(0.0, f64::max);
    if std::env::var("DIAG_DEBUG").is_ok() {
        eprintln!("gateways {sign}: {widths:?}");
    }
    (0..cells)
        .map(|i| {
            if s.land[i] {
                0.0
            } else if lat(i) >= polar || widest <= 0.0 {
                1.0
            } else if basin[i] != usize::MAX {
                widths[basin[i]] / widest
            } else {
                1.0
            }
        })
        .collect()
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
