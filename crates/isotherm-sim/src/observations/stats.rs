//! Statistics of fields on the cells of a grid. Each function takes a
//! weight for each cell. A weight of zero leaves the cell out, and so does
//! a value that is NaN.

/// The weighted RMS of the errors, or `None` with no cell.
pub fn rms(weights: &[f64], errors: &[f64]) -> Option<f64> {
    let (sum, weight) = weights
        .iter()
        .zip(errors)
        .filter(|(w, e)| **w > 0.0 && e.is_finite())
        .fold((0.0, 0.0), |(s, t), (w, e)| (s + w * e * e, t + w));
    (weight > 0.0).then(|| (sum / weight).sqrt())
}

/// The weighted mean, or `None` with no cell.
pub fn mean(weights: &[f64], values: &[f64]) -> Option<f64> {
    let (sum, weight) = weights
        .iter()
        .zip(values)
        .filter(|(w, v)| **w > 0.0 && v.is_finite())
        .fold((0.0, 0.0), |(s, t), (w, v)| (s + w * v, t + w));
    (weight > 0.0).then(|| sum / weight)
}

/// One band of latitude of a zonal mean.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// The latitude of the middle of the band, in degrees.
    pub lat: f64,
    /// The weight of the cells of the band. 0 for a band with no cell.
    pub weight: f64,
    /// The weighted mean of the cells. NaN for a band with no cell.
    pub mean: f64,
}

/// The zonal means in bands of `band_deg` from the south pole. `lat` is
/// the latitude of each cell, in degrees.
pub fn zonal_means(lat: &[f64], weights: &[f64], values: &[f64], band_deg: f64) -> Vec<Band> {
    let count = (180.0 / band_deg).ceil() as usize;
    let mut sums = vec![(0.0, 0.0); count];
    for ((l, w), v) in lat.iter().zip(weights).zip(values) {
        if *w > 0.0 && v.is_finite() {
            let b = (((l + 90.0) / band_deg) as usize).min(count - 1);
            sums[b].0 += w * v;
            sums[b].1 += w;
        }
    }
    sums.iter()
        .enumerate()
        .map(|(b, &(s, w))| Band {
            lat: -90.0 + (b as f64 + 0.5) * band_deg,
            weight: w,
            mean: if w > 0.0 { s / w } else { f64::NAN },
        })
        .collect()
}

/// The RMS error of the zonal means of the cells where both the model and
/// the observations have a value. The RMS weights each band by the weight
/// of its cells.
pub fn zonal_rms(
    lat: &[f64],
    weights: &[f64],
    model: &[f64],
    obs: &[f64],
    band_deg: f64,
) -> Option<f64> {
    let both: Vec<f64> = weights
        .iter()
        .zip(model.iter().zip(obs))
        .map(|(w, (m, o))| {
            if m.is_finite() && o.is_finite() {
                *w
            } else {
                0.0
            }
        })
        .collect();
    let m = zonal_means(lat, &both, model, band_deg);
    let o = zonal_means(lat, &both, obs, band_deg);
    let w: Vec<f64> = m.iter().map(|b| b.weight).collect();
    let e: Vec<f64> = m.iter().zip(&o).map(|(a, b)| a.mean - b.mean).collect();
    rms(&w, &e)
}

/// The weighted centered pattern correlation (Pearson) of two fields.
pub fn pattern_correlation(weights: &[f64], a: &[f64], b: &[f64]) -> Option<f64> {
    let both: Vec<f64> = weights
        .iter()
        .zip(a.iter().zip(b))
        .map(|(w, (x, y))| {
            if x.is_finite() && y.is_finite() {
                *w
            } else {
                0.0
            }
        })
        .collect();
    let (ma, mb) = (mean(&both, a)?, mean(&both, b)?);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for ((w, x), y) in both.iter().zip(a).zip(b) {
        if *w > 0.0 {
            ab += w * (x - ma) * (y - mb);
            aa += w * (x - ma) * (x - ma);
            bb += w * (y - mb) * (y - mb);
        }
    }
    (aa > 0.0 && bb > 0.0).then(|| ab / (aa * bb).sqrt())
}

/// The weighted uncentered pattern correlation of two vector fields:
/// Σw(u·u' + v·v') / √(Σw|V|² · Σw|V'|²).
pub fn vector_correlation(
    weights: &[f64],
    model: (&[f64], &[f64]),
    obs: (&[f64], &[f64]),
) -> Option<f64> {
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (i, &w) in weights.iter().enumerate() {
        let (u, v, uo, vo) = (model.0[i], model.1[i], obs.0[i], obs.1[i]);
        if w > 0.0 && [u, v, uo, vo].iter().all(|x| x.is_finite()) {
            ab += w * (u * uo + v * vo);
            aa += w * (u * u + v * v);
            bb += w * (uo * uo + vo * vo);
        }
    }
    (aa > 0.0 && bb > 0.0).then(|| ab / (aa * bb).sqrt())
}

/// The latitude of the largest zonal mean among the bands whose middle is
/// from `lo` to `hi` degrees. A parabola through the peak band and its two
/// neighbors places the peak inside its band.
pub fn peak_latitude(bands: &[Band], lo: f64, hi: f64) -> Option<f64> {
    let (k, peak) = bands
        .iter()
        .enumerate()
        .filter(|(_, b)| b.weight > 0.0 && (lo..=hi).contains(&b.lat))
        .max_by(|a, b| a.1.mean.total_cmp(&b.1.mean))?;
    let width = bands.get(1).map_or(180.0, |b| b.lat - bands[0].lat);
    let near = |j: Option<usize>| j.and_then(|j| bands.get(j)).filter(|b| b.weight > 0.0);
    let offset = match (near(k.checked_sub(1)), near(Some(k + 1))) {
        (Some(a), Some(c)) => {
            let curve = a.mean - 2.0 * peak.mean + c.mean;
            if curve < 0.0 {
                (0.5 * (a.mean - c.mean) / curve).clamp(-0.5, 0.5)
            } else {
                0.0
            }
        }
        _ => 0.0,
    };
    Some(peak.lat + offset * width)
}

/// The latitude where the zonal mean changes from negative to zero or
/// more, from `from` toward `to` degrees, between the middles of the two
/// bands. With no change, the latitude of the band nearest to zero.
pub fn sign_change_latitude(bands: &[Band], from: f64, to: f64) -> Option<f64> {
    let (lo, hi) = (from.min(to), from.max(to));
    let mut inside: Vec<&Band> = bands
        .iter()
        .filter(|b| b.weight > 0.0 && (lo..=hi).contains(&b.lat))
        .collect();
    if to < from {
        inside.reverse();
    }
    for pair in inside.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a.mean < 0.0 && b.mean >= 0.0 {
            return Some(a.lat + (b.lat - a.lat) * (-a.mean) / (b.mean - a.mean));
        }
    }
    inside
        .iter()
        .min_by(|a, b| a.mean.abs().total_cmp(&b.mean.abs()))
        .map(|b| b.lat)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rms_and_mean_skip_empty_cells() {
        let w = [1.0, 3.0, 0.0, 1.0];
        assert_eq!(rms(&w, &[1.0, 1.0, 9.0, f64::NAN]), Some(1.0));
        assert_eq!(mean(&w, &[2.0, 6.0, 100.0, f64::NAN]), Some(5.0));
        assert_eq!(rms(&[0.0], &[1.0]), None);
    }

    #[test]
    fn zonal_means_fill_the_bands() {
        let lat = [-85.0, -80.0, 5.0, 85.0];
        let bands = zonal_means(&lat, &[1.0, 1.0, 2.0, 1.0], &[1.0, 3.0, 4.0, 7.0], 10.0);
        assert_eq!(bands.len(), 18);
        assert_eq!(bands[0].mean, 1.0);
        assert_eq!(bands[1].mean, 3.0);
        assert_eq!(bands[9].lat, 5.0);
        assert_eq!(bands[9].weight, 2.0);
        assert_eq!(bands[17].mean, 7.0);
        assert!(bands[5].mean.is_nan());
    }

    #[test]
    fn zonal_rms_compares_band_means() {
        let lat = [5.0, 6.0, 25.0];
        let w = [1.0, 1.0, 2.0];
        let obs = [1.0, 3.0, 0.0];
        assert_eq!(zonal_rms(&lat, &w, &obs, &obs, 10.0), Some(0.0));
        // The first band has the same mean; only the second differs by 3.
        let model = [2.0, 2.0, 3.0];
        let e = zonal_rms(&lat, &w, &model, &obs, 10.0).unwrap();
        assert!((e - (9.0f64 * 2.0 / 4.0).sqrt()).abs() < 1e-12);
    }

    #[test]
    fn pattern_correlation_is_one_for_a_scaled_field_and_minus_one_for_a_flipped_one() {
        let w = [1.0, 2.0, 1.0, 0.5];
        let a = [1.0, 2.0, 4.0, 0.0];
        let b: Vec<f64> = a.iter().map(|x| 3.0 * x + 1.0).collect();
        let c: Vec<f64> = a.iter().map(|x| -x).collect();
        assert!((pattern_correlation(&w, &a, &b).unwrap() - 1.0).abs() < 1e-12);
        assert!((pattern_correlation(&w, &a, &c).unwrap() + 1.0).abs() < 1e-12);
        assert_eq!(pattern_correlation(&w, &a, &[1.0; 4]), None);
    }

    #[test]
    fn vector_correlation_sees_a_turn() {
        let w = [1.0, 1.0];
        let (u, v) = ([1.0, 0.0], [0.0, 2.0]);
        assert!((vector_correlation(&w, (&u, &v), (&u, &v)).unwrap() - 1.0).abs() < 1e-12);
        // Each vector turned by 90°.
        let (u2, v2) = ([0.0, -2.0], [1.0, 0.0]);
        assert!(vector_correlation(&w, (&u, &v), (&u2, &v2)).unwrap().abs() < 1e-12);
    }

    fn bands_of(f: impl Fn(f64) -> f64, width: f64) -> Vec<Band> {
        let count = (180.0 / width) as usize;
        (0..count)
            .map(|b| {
                let lat = -90.0 + (b as f64 + 0.5) * width;
                Band {
                    lat,
                    weight: 1.0,
                    mean: f(lat),
                }
            })
            .collect()
    }

    #[test]
    fn the_peak_of_a_parabola_is_found_inside_its_band() {
        let bands = bands_of(|lat| 10.0 - (lat - 6.3).powi(2), 2.0);
        let peak = peak_latitude(&bands, -30.0, 30.0).unwrap();
        assert!((peak - 6.3).abs() < 1e-9, "{peak}");
        // Outside the search range, the edge band wins.
        let edge = peak_latitude(&bands, -30.0, -10.0).unwrap();
        assert!(edge > -11.5 && edge < -9.0, "{edge}");
    }

    #[test]
    fn the_sign_change_is_interpolated_in_each_direction() {
        // Easterlies equatorward of 30°, westerlies poleward, in both halves.
        let bands = bands_of(|lat| lat.abs() - 30.0, 2.0);
        let north = sign_change_latitude(&bands, 15.0, 50.0).unwrap();
        let south = sign_change_latitude(&bands, -15.0, -50.0).unwrap();
        assert!((north - 30.0).abs() < 1e-9, "{north}");
        assert!((south + 30.0).abs() < 1e-9, "{south}");
        // With no change, the band nearest to zero.
        let flat = bands_of(|lat| lat.abs() - 60.0, 2.0);
        assert_eq!(sign_change_latitude(&flat, 15.0, 50.0), Some(49.0));
    }
}
