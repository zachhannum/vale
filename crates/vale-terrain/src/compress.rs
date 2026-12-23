//! The compress brush.
//!
//! The user paints an area. The brush lowers the ground in the area so its
//! highest ground lands on a target height. Higher ground goes down more,
//! and the order of the heights stays the same. Ground at or below the base
//! does not change. The base is the lowest ground of the area, but not below
//! sea level, unless the target is below sea level.

use crate::area::{AreaGrid, Plane};
use crate::cube::{Elevation, FACES};
use crate::heightmap::{Heightmap, Limits, TexelRect};
use crate::line::smoothstep;
use crate::math::V3;
use crate::mountains::MOUNTAINS_HEIGHT_RANGE;

/// The range of the target height, in meters, and its default.
pub const COMPRESS_TARGET_RANGE: (f64, f64) = (-MOUNTAINS_HEIGHT_RANGE.1, MOUNTAINS_HEIGHT_RANGE.1);
pub const COMPRESS_TARGET_M: f64 = 2000.0;
/// The range of the curve, and its default.
pub const COMPRESS_CURVE_RANGE: (f64, f64) = (0.0, 1.0);
pub const COMPRESS_CURVE: f64 = 0.5;
/// The range of the feather, in kilometers, and its default.
pub const COMPRESS_FEATHER_KM_RANGE: (f64, f64) = (0.0, 500.0);
pub const COMPRESS_FEATHER_KM: f64 = 50.0;
/// The room around the area on its grid, in texels.
const PAD: f64 = 4.0;
const MOST_NODES: usize = 3_000_000;

/// The settings of a compress stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct CompressArea {
    /// The rings of the painted area, by the even-odd rule.
    pub rings: Vec<Vec<V3>>,
    /// A fixed place of the area, for example the first point of the paint.
    pub anchor: V3,
    /// The height of the highest ground after the change, in meters.
    pub target_m: f64,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    pub limits: Limits,
    /// 0 scales all ground above the base by one factor; 1 keeps low ground
    /// and lowers the high ground most.
    pub curve: f64,
    /// The width of the blend inside the painted edge, in kilometers.
    pub feather_km: f64,
}

/// The heights of the change, in meters.
#[derive(Clone, Copy, Debug)]
struct Span {
    base_m: f64,
    peak_m: f64,
    /// The new height of the peak above the base, as a part of the old.
    ratio: f64,
}

/// The change of a painted area, ready to lay.
#[derive(Clone, Debug)]
pub struct Compress {
    area: CompressArea,
    grid: AreaGrid,
    /// The width of the feather, in radians.
    feather: f64,
    /// `None` if the area changes nothing.
    span: Option<Span>,
    elevation: Elevation,
}

impl Compress {
    /// Builds the change of an area. `map` holds the ground from before
    /// the stroke.
    pub fn new(area: CompressArea, map: &Heightmap) -> Compress {
        let area = CompressArea {
            target_m: area
                .target_m
                .clamp(COMPRESS_TARGET_RANGE.0, COMPRESS_TARGET_RANGE.1),
            world_km: area.world_km.max(1.0),
            curve: area
                .curve
                .clamp(COMPRESS_CURVE_RANGE.0, COMPRESS_CURVE_RANGE.1),
            feather_km: area
                .feather_km
                .clamp(COMPRESS_FEATHER_KM_RANGE.0, COMPRESS_FEATHER_KM_RANGE.1),
            ..area
        };
        let texel = std::f64::consts::FRAC_PI_2 / map.face_size() as f64;
        let pad = PAD * texel;
        let grid = AreaGrid::new(
            Plane::new(area.anchor),
            &area.rings,
            pad,
            |[x0, y0, x1, y1]| {
                let mut cell = texel;
                while ((x1 - x0 + 2.0 * pad) / cell).ceil() * ((y1 - y0 + 2.0 * pad) / cell).ceil()
                    > MOST_NODES as f64
                {
                    cell *= 2.0;
                }
                cell
            },
        );
        let mut compress = Compress {
            feather: area.feather_km / area.world_km,
            area,
            grid,
            span: None,
            elevation: map.elevation(),
        };
        compress.span = compress.span_of(map);
        compress
    }

    /// The settings, inside their limits.
    pub fn area(&self) -> &CompressArea {
        &self.area
    }

    fn inside(&self, p: V3) -> f64 {
        self.grid.sample_at(&self.grid.signed, p)
    }

    /// The base and the peak of the ground of `map` in the area, from each
    /// texel, or `None` if the area changes nothing.
    fn span_of(&self, map: &Heightmap) -> Option<Span> {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let (mut low, mut high) = (u16::MAX, u16::MIN);
        for (face, &rect) in self.rects(map).iter().enumerate() {
            let Some(rect) = rect else { continue };
            let rows: Vec<usize> = (rect.y0..rect.y1).collect();
            let chunk = rows.len().div_ceil(threads).max(1);
            let parts: Vec<(u16, u16)> = std::thread::scope(|scope| {
                let handles: Vec<_> = (rows.chunks(chunk))
                    .map(|ys| {
                        scope.spawn(move || {
                            let (mut low, mut high) = (u16::MAX, u16::MIN);
                            for &y in ys {
                                for x in rect.x0..rect.x1 {
                                    if self.inside(map.texel_dir(face, x, y)) > 0.0 {
                                        let level = map.get(face, x as i64, y as i64);
                                        low = low.min(level);
                                        high = high.max(level);
                                    }
                                }
                            }
                            (low, high)
                        })
                    })
                    .collect();
                handles.into_iter().map(|h| h.join().unwrap()).collect()
            });
            for (l, h) in parts {
                low = low.min(l);
                high = high.max(h);
            }
        }
        if low > high {
            return None;
        }
        let low_m = self.elevation.meters(low);
        // A target on land keeps the sea floor and the coast.
        let base_m = if self.area.target_m < 0.0 {
            low_m
        } else {
            low_m.max(0.0)
        };
        let peak_m = self.elevation.meters(high);
        let target_m = self.area.target_m.max(base_m);
        (peak_m > self.area.target_m && peak_m > base_m).then(|| Span {
            base_m,
            peak_m,
            ratio: (target_m - base_m) / (peak_m - base_m),
        })
    }

    fn level_of(&self, start: u16, p: V3) -> u16 {
        let Some(span) = self.span else { return start };
        let limits = self.area.limits;
        if !limits.holds(f64::from(start)) {
            return start;
        }
        let d = self.inside(p);
        if d <= 0.0 {
            return start;
        }
        let old_m = self.elevation.meters(start);
        if old_m <= span.base_m {
            return start;
        }
        let w = if self.feather > 0.0 {
            smoothstep(0.0, self.feather, d)
        } else {
            1.0
        };
        let t = (old_m - span.base_m) / (span.peak_m - span.base_m);
        let full_m =
            span.base_m + curve(t, span.ratio, self.area.curve) * (span.peak_m - span.base_m);
        let new_m = old_m + w * (full_m - old_m);
        self.elevation
            .level(new_m)
            .min(start)
            .max(limits.floor.min(start))
    }

    /// The rectangle of each face that holds the texels of the area.
    pub fn rects(&self, map: &Heightmap) -> [Option<TexelRect>; FACES] {
        self.grid.rects(map)
    }
}

/// The new height above the base, as a part of the old peak above the
/// base, of ground at `t` of the old peak. The line and the saturating term
/// both rise with `t`, and both give `ratio` at `t = 1`.
fn curve(t: f64, ratio: f64, c: f64) -> f64 {
    if ratio <= 0.0 {
        return 0.0;
    }
    let k = 1.0 / ratio - 1.0;
    (1.0 - c) * ratio * t + c * t / (1.0 + k * t)
}

impl Heightmap {
    /// Lays a compress change on `ground`, or on the ground from before the
    /// stroke if `ground` is `None`. Returns the rectangle of each face that
    /// holds the texels that changed.
    pub fn compress(
        &mut self,
        compress: &Compress,
        ground: Option<&Heightmap>,
    ) -> [Option<TexelRect>; FACES] {
        self.compress_until(compress, ground, &|| false)
            .expect("the change does not stop")
    }

    /// Lays a compress change, as `compress` does, and stops when `stop`
    /// returns true. A change that stops gives `None`, and it can leave a
    /// part of its texels laid.
    pub fn compress_until(
        &mut self,
        compress: &Compress,
        ground: Option<&Heightmap>,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<[Option<TexelRect>; FACES]> {
        let rects = [compress.rects(self)];
        let level_of = |start, p| compress.level_of(start, p);
        self.lay_over_until(&rects, ground, level_of, stop)
            .map(|(_, touched)| touched)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::lonlat_to_dir;

    const KM: f64 = 6371.0;
    const N: usize = 128;

    /// A blob of about 2,000 by 1,500 km at the middle of face 0.
    fn area(target_m: f64, curve: f64, feather_km: f64) -> CompressArea {
        let ring: Vec<V3> = (0..24)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 24.0;
                let r = 1.0 + 0.2 * (3.0 * a).sin();
                lonlat_to_dir(9.0 * r * a.cos(), 6.5 * r * a.sin())
            })
            .collect();
        CompressArea {
            anchor: ring[0],
            rings: vec![ring],
            target_m,
            world_km: KM,
            limits: Limits::default(),
            curve,
            feather_km,
        }
    }

    /// Ground from below sea level to about 5,000 m.
    fn ground() -> Heightmap {
        let mut map = Heightmap::new(N, 0);
        let e = map.elevation();
        for face in 0..FACES {
            for y in 0..N {
                for x in 0..N {
                    let p = map.texel_dir(face, x, y);
                    let m =
                        1500.0 + 2500.0 * (40.0 * p[1]).sin() * (30.0 * p[2]).cos() - 800.0 * p[0];
                    map.set(face, x, y, e.level(m));
                }
            }
        }
        map
    }

    fn lay(area: CompressArea) -> (Compress, Heightmap, Heightmap) {
        let before = ground();
        let mut map = before.snapshot();
        let c = Compress::new(area, &map);
        map.begin_stroke();
        map.compress(&c, None);
        map.end_stroke();
        (c, before, map)
    }

    fn levels(map: &Heightmap) -> Vec<u16> {
        let n = map.face_size() as i64;
        (0..FACES)
            .flat_map(|face| (0..n).flat_map(move |y| (0..n).map(move |x| (face, x, y))))
            .map(|(face, x, y)| map.get(face, x, y))
            .collect()
    }

    /// Each texel: its signed distance to the edge, and its levels
    /// before and after.
    fn texels(c: &Compress, before: &Heightmap, after: &Heightmap) -> Vec<(f64, u16, u16)> {
        let mut out = Vec::new();
        for face in 0..FACES {
            for y in 0..N {
                for x in 0..N {
                    let p = before.texel_dir(face, x, y);
                    let (x, y) = (x as i64, y as i64);
                    out.push((
                        c.grid.signed_at(p),
                        before.get(face, x, y),
                        after.get(face, x, y),
                    ));
                }
            }
        }
        out
    }

    #[test]
    fn each_texel_inside_an_area_across_a_face_edge_goes_down() {
        let n = 1024;
        let mut map = Heightmap::new(n, 0);
        let e = map.elevation();
        let level = e.level(2000.0);
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    map.set(face, x, y, level);
                }
            }
        }
        // One low texel inside the area sets the base at sea level.
        let (face, x, y) = map.texel_of(lonlat_to_dir(45.0, 10.0));
        map.set(face, x, y, e.level(0.0));
        let ring: Vec<V3> = (0..48)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 48.0;
                lonlat_to_dir(45.0 + 12.0 * a.cos(), 12.0 * a.sin())
            })
            .collect();
        let c = Compress::new(
            CompressArea {
                anchor: ring[0],
                rings: vec![ring],
                target_m: 500.0,
                world_km: KM,
                limits: Limits::default(),
                curve: 0.0,
                feather_km: 0.0,
            },
            &map,
        );
        map.begin_stroke();
        map.compress(&c, None);
        map.end_stroke();
        let texel = std::f64::consts::FRAC_PI_2 / n as f64;
        let mut inside = 0;
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    let low = map.get(face, x as i64, y as i64) == e.level(0.0);
                    if c.grid.signed_at(map.texel_dir(face, x, y)) > 2.0 * texel && !low {
                        inside += 1;
                        assert!(map.get(face, x as i64, y as i64) < level, "{face} {x} {y}");
                    }
                }
            }
        }
        assert!(inside > 0);
    }

    #[test]
    fn equal_areas_and_settings_give_equal_results() {
        let a = lay(area(1500.0, 0.5, 100.0)).2;
        let b = lay(area(1500.0, 0.5, 100.0)).2;
        assert!(levels(&a) == levels(&b));
        let c = lay(area(1000.0, 0.5, 100.0)).2;
        assert!(levels(&a) != levels(&c));
    }

    #[test]
    fn the_highest_ground_in_the_area_lands_on_the_target() {
        for curve in [0.0, 1.0] {
            let (c, before, after) = lay(area(1500.0, curve, 0.0));
            assert!(c.span.unwrap().peak_m > 3000.0);
            let target = before.elevation().level(1500.0);
            let top = (texels(&c, &before, &after).into_iter())
                .filter(|t| t.0 > 0.0)
                .map(|t| t.2)
                .max()
                .unwrap();
            assert!(top.abs_diff(target) <= 1, "{curve}: {top} {target}");
        }
    }

    #[test]
    fn the_order_of_heights_inside_the_area_is_kept() {
        for curve in [0.0, 1.0] {
            let (c, before, after) = lay(area(1500.0, curve, 0.0));
            let mut inside: Vec<(u16, u16)> = (texels(&c, &before, &after).into_iter())
                .filter(|t| t.0 > 0.0)
                .map(|t| (t.1, t.2))
                .collect();
            inside.sort();
            assert!(inside.windows(2).all(|w| w[0].1 <= w[1].1), "{curve}");
        }
    }

    #[test]
    fn ground_outside_the_area_and_below_the_base_does_not_change_and_nothing_rises() {
        let (c, before, after) = lay(area(1500.0, 0.5, 100.0));
        let base = before.elevation().level(c.span.unwrap().base_m);
        let mut changed = 0;
        for (d, old, new) in texels(&c, &before, &after) {
            assert!(new <= old);
            if d <= 0.0 || old <= base {
                assert_eq!(old, new);
            }
            changed += usize::from(old != new);
        }
        assert!(changed > 0);
    }

    #[test]
    fn a_target_below_sea_level_lowers_the_sea_floor_from_its_lowest_ground() {
        let e = Heightmap::new(N, 0).elevation();
        for shift_m in [0.0, -4000.0] {
            for curve in [0.0, 1.0] {
                // The shift puts most of the ground below sea level.
                let mut before = ground();
                for face in 0..FACES {
                    for y in 0..N {
                        for x in 0..N {
                            let m = e.meters(before.get(face, x as i64, y as i64)) + shift_m;
                            before.set(face, x, y, e.level(m));
                        }
                    }
                }
                let mut after = before.snapshot();
                let c = Compress::new(area(-1500.0, curve, 0.0), &before);
                assert!(c.span.unwrap().peak_m > -1500.0);
                after.begin_stroke();
                after.compress(&c, None);
                after.end_stroke();
                let mut inside: Vec<(u16, u16)> = Vec::new();
                for (d, old, new) in texels(&c, &before, &after) {
                    assert!(new <= old);
                    if d > 0.0 {
                        inside.push((old, new));
                    } else {
                        assert_eq!(old, new);
                    }
                }
                inside.sort();
                assert!(inside.windows(2).all(|w| w[0].1 <= w[1].1));
                let (low, high) = (inside[0], inside[inside.len() - 1]);
                assert_eq!(low.0, low.1);
                assert!(e.meters(low.0) < -1500.0);
                assert!(high.1.abs_diff(e.level(-1500.0)) <= 1);
            }
        }
    }

    #[test]
    fn a_target_at_sea_level_does_not_change_the_sea_floor() {
        let (c, before, after) = lay(area(0.0, 0.5, 0.0));
        let sea = before.elevation().level(0.0);
        let (mut below, mut lowered) = (0, 0);
        for (d, old, new) in texels(&c, &before, &after) {
            if d > 0.0 && old < sea {
                assert_eq!(old, new);
                below += 1;
            }
            lowered += usize::from(new < old);
        }
        assert!(below > 0 && lowered > 0);
    }

    #[test]
    fn a_target_at_or_above_the_peak_changes_nothing() {
        let peak_m = lay(area(1500.0, 0.5, 0.0)).0.span.unwrap().peak_m;
        for target_m in [peak_m, peak_m + 100.0] {
            let (c, before, after) = lay(area(target_m, 0.5, 0.0));
            assert!(c.span.is_none());
            assert!(levels(&before) == levels(&after));
        }
    }

    #[test]
    fn with_a_feather_the_ground_near_the_edge_changes_less_than_deep_inside() {
        let feather_km = 200.0;
        let (c, before, sharp) = lay(area(1500.0, 0.5, 0.0));
        let soft = lay(area(1500.0, 0.5, feather_km)).2;
        let width = feather_km / KM;
        let (mut near, mut deep) = (0, 0);
        let pairs = texels(&c, &before, &sharp)
            .into_iter()
            .zip(texels(&c, &before, &soft));
        for ((d, old, sharp), (_, _, soft)) in pairs {
            if d <= 0.0 || old - sharp < 50 {
                continue;
            }
            if d >= width {
                assert!(soft.abs_diff(sharp) <= 1);
                deep += 1;
            } else if d < 0.5 * width {
                assert!(old - soft < old - sharp);
                near += 1;
            }
        }
        assert!(near > 0 && deep > 0, "{near} {deep}");
    }
}
