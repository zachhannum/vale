//! The profile of the ground at a shore: a low plain on the land side, and a
//! shallow shelf and a steep slope on the sea side.

use crate::line::smoothstep;

/// The height of the ground next to the shore on both sides, in meters.
const SHORE_M: f64 = 2.0;
/// The distance over which the plain rises, relative to the width of the
/// shelf.
const PLAIN: f64 = 0.75;
/// The largest width of the shelf, in kilometers.
const SHELF_KM: f64 = 80.0;
/// The depth of the edge of the shelf, in meters.
const SHELF_M: f64 = 130.0;
/// The half-width of the widest gulf that one stroke cuts and that stays
/// shallow, in kilometers, and the distance from its shore to the slope
/// relative to its half-width.
const GULF_KM: f64 = 100.0;
const GULF: f64 = 1.15;
/// The largest height of the old relief that stays on a deep floor, in
/// meters. Half of it is below the mean of the floor.
const KEEP_M: f64 = 300.0;
/// The slope below the edge of the widest shelf, in meters per kilometer.
const SLOPE: f64 = 70.0;
/// The distance from the edge of the paint over which the sea floor goes down
/// by the depth of a shelf, relative to the width of the shelf.
const EDGE: f64 = 0.35;
/// The slope of high land behind the lowland of a new shore, in meters per
/// kilometer.
const RISE: f64 = 80.0;
/// The distance over which a slope starts, in kilometers.
const BEND_KM: f64 = 8.0;
/// The part of the height of the old ground over which it blends with the
/// profile.
const BLEND: f64 = 0.25;

/// The shape of the shelf at one place.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shelf {
    /// The width relative to the width of the profile.
    pub wide: f64,
    /// The depth relative to the depth of the profile.
    pub deep: f64,
}

/// The heights at a distance from the shore.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CoastProfile {
    /// The width of the shelf, in kilometers.
    pub shelf_km: f64,
    /// The distance from the shore to the slope in a gulf, in kilometers.
    gulf_km: f64,
    /// The distance over which the ground rises or falls to `SHORE_M`, in
    /// kilometers.
    edge_km: f64,
}

impl CoastProfile {
    /// The profile at the shore of a feature of `size_km`, on texels of
    /// `texel_km`. A small feature has a narrow shelf.
    pub fn new(size_km: f64, texel_km: f64) -> CoastProfile {
        CoastProfile {
            shelf_km: (0.5 * size_km).clamp(1.0, SHELF_KM),
            gulf_km: GULF * size_km.min(GULF_KM),
            edge_km: texel_km,
        }
    }

    /// The height next to the shore on both sides, in meters.
    fn shore_m(&self, km: f64) -> f64 {
        SHORE_M * (km / self.edge_km).clamp(0.0, 1.0)
    }

    /// The height of the plain, in meters, `km` inland. `top_m` is its
    /// height far from the shore.
    pub fn plain_m(&self, km: f64, top_m: f64) -> f64 {
        self.shore_m(km) + top_m.max(0.0) * (1.0 - (-km.max(0.0) / self.plain_km()).exp())
    }

    /// The height of the shelf, in meters, `km` out to sea. It is below 0.
    pub fn shelf_m(&self, km: f64, shelf: Shelf) -> f64 {
        let t = (km.max(0.0) / (self.shelf_km * shelf.wide)).min(1.0);
        -self.shore_m(km) - (SHELF_M - SHORE_M) * t * (1.5 - 0.5 * t) * self.share() * shelf.deep
    }

    /// The part of the full profile that a small feature has. Its shelf is
    /// less deep, and the slopes on both sides are steeper.
    fn share(&self) -> f64 {
        (self.shelf_km / SHELF_KM).sqrt().max(0.2)
    }

    /// The height of the sea floor, in meters, `km` out to sea, where the
    /// old floor is at `old_m`. It is not below the old floor.
    pub fn floor_m(&self, km: f64, shelf: Shelf, old_m: f64) -> f64 {
        self.slope_m(km, shelf, self.shelf_km * shelf.wide, old_m)
    }

    /// The same, where the slope starts at the distance `from_km`.
    fn slope_m(&self, km: f64, shelf: Shelf, from_km: f64, old_m: f64) -> f64 {
        let floor = self.shelf_m(km, shelf) - SLOPE / self.share() * bend(km - from_km);
        higher(old_m, floor, BLEND * old_m.abs())
            .min(-self.shore_m(km))
            .max(old_m)
    }

    /// The height of the sea floor, in meters, where a brush takes land and
    /// its shelf away: `km` out to sea from the land that is left, `out_km`
    /// from the land that the brush took, and `edge_km` inside the edge of
    /// the paint. The ground was at `old_m`, and the deep floor is at
    /// `deep_m`.
    pub fn cleared_m(
        &self,
        km: f64,
        shelf: Shelf,
        old_m: f64,
        [out_km, edge_km]: [f64; 2],
        deep_m: f64,
    ) -> f64 {
        // The shallow water of the old shore goes down to the shelf of the
        // land that is left.
        let old_sea = old_m.min(0.0);
        let near = 1.0 - smoothstep(0.0, self.shelf_km * shelf.wide, out_km);
        let settled = old_sea + near * (self.shelf_m(km, shelf) - old_sea).min(0.0);
        // The floor goes down slowly from the edge of the paint, and then as
        // steeply as below a shelf.
        let start = smoothstep(0.0, EDGE * self.shelf_km, edge_km);
        let drop = SHELF_M * self.share() * start
            + SLOPE / self.share() * bend(edge_km - 0.5 * EDGE * self.shelf_km);
        // A floor that is deep already keeps most of its relief, and high
        // ground goes down to one level.
        let low_m = deep_m - 0.5 * KEEP_M;
        let deep_m = low_m + KEEP_M * (1.0 - (-(old_m - low_m).max(0.0) / KEEP_M).exp());
        // A narrow gulf stays shallow.
        let gulf_km = self.gulf_km * (1.0 + 0.3 * (shelf.wide - 1.0).max(0.0));
        let from_km = gulf_km.max(self.shelf_km * shelf.wide);
        self.slope_m(km, shelf, from_km, deep_m)
            .max(settled - drop)
            .min(-self.shore_m(km))
    }

    /// The height of old land, in meters, `km` inland, at the distance
    /// `out_km` from new land. The strip of low ground at the old shore
    /// goes up to the plain. `top_m` is that of `plain_m`.
    pub fn joined_m(&self, km: f64, top_m: f64, old_m: f64, out_km: f64) -> f64 {
        let near = 1.0 - smoothstep(0.0, 2.0 * self.plain_km(), out_km);
        old_m + near * (self.plain_m(km, top_m) - old_m).max(0.0)
    }

    /// The distance over which the plain rises, in kilometers.
    fn plain_km(&self) -> f64 {
        PLAIN * self.shelf_km
    }

    /// The height of old land, in meters, `km` inland from a new shore,
    /// where the land was at `old_m`. It is not above the old land.
    pub fn behind_m(&self, km: f64, old_m: f64) -> f64 {
        let top = self.shore_m(km) + 4.0 * km.clamp(0.0, BEND_KM) + RISE / self.share() * bend(km);
        -higher(-old_m, -top, BLEND * old_m.abs())
            .min(-self.shore_m(km))
            .max(-old_m)
    }

    /// The distance from the shore, in kilometers, past which no ground from
    /// `-most_m` to `most_m` changes, for a shelf up to `wide` times its
    /// width.
    pub fn reach_km(&self, most_m: f64, wide: f64) -> f64 {
        let gulf_km = self.gulf_km * (1.0 + 0.3 * (wide - 1.0).max(0.0));
        gulf_km.max(self.shelf_km * wide)
            + (1.0 + BLEND) * most_m * self.share() / SLOPE.min(RISE)
            + BEND_KM
    }
}

/// 0 below 0, and then a line of slope 1 after a bend of `BEND_KM`.
fn bend(x: f64) -> f64 {
    let x = x.max(0.0);
    x * x / (x + BEND_KM)
}

/// The larger of two heights, with a smooth change where they differ by less
/// than `k`.
fn higher(a: f64, b: f64, k: f64) -> f64 {
    let h = (k - (a - b).abs()).max(0.0);
    a.max(b) + if k > 0.0 { h * h / (4.0 * k) } else { 0.0 }
}
