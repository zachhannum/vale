//! The profile of the ground at a shore: a low plain on the land side, and a
//! shallow shelf and a steep slope on the sea side.

/// The height of the ground next to the shore on both sides, in meters.
const SHORE_M: f64 = 2.0;
/// The distance over which the plain rises, in kilometers.
const PLAIN_KM: f64 = 60.0;
/// The largest width of the shelf, in kilometers.
const SHELF_KM: f64 = 80.0;
/// The depth of the edge of the shelf, in meters.
const SHELF_M: f64 = 130.0;
/// The slope below the edge of the widest shelf, in meters per kilometer.
const SLOPE: f64 = 70.0;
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
        self.shore_m(km) + top_m.max(0.0) * (1.0 - (-km.max(0.0) / PLAIN_KM).exp())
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
        let floor =
            self.shelf_m(km, shelf) - SLOPE / self.share() * bend(km - self.shelf_km * shelf.wide);
        higher(old_m, floor, BLEND * old_m.abs())
            .min(-self.shore_m(km))
            .max(old_m)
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
        self.shelf_km * wide + (1.0 + BLEND) * most_m * self.share() / SLOPE.min(RISE) + BEND_KM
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
