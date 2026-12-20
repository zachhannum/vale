//! The ocean features, the range, the basin, and the levels between texels.

use super::*;

impl Heightmap {
    /// Lays the ocean ridge of a plan on the ground from before the stroke.
    /// A texel near the new part of the line gets the level of the ridge, and
    /// a texel that the ridge does not reach gets its level from before the
    /// stroke. Thus a second call with the same plan changes nothing. Call
    /// this in a stroke. Returns the number of texels that changed.
    pub fn ridge(&mut self, plan: &RidgePlan) -> usize {
        self.lay(&plan.line, |_, start, at, p| {
            plan.level(start, at, plan.noise(p))
        })
    }

    /// Lays the mountain range of a plan on the ground from before the
    /// stroke, as `ridge` lays an ocean ridge. Returns the number of texels
    /// that changed.
    pub fn range(&mut self, plan: &RangePlan) -> usize {
        self.lay(&plan.line, |_, start, at, _| plan.level(start, at))
    }

    /// Lays the trench of a plan on the ground from before the stroke, as
    /// `ridge` lays an ocean ridge. The relief of the ground from before the
    /// stroke on the incoming plate dents the inner wall. Returns the number
    /// of texels that changed.
    pub fn trench(&mut self, plan: &TrenchPlan) -> usize {
        self.lay(&plan.line, |map, start, at, p| {
            let bends = plan.bends(p, at);
            let relief = plan
                .dent_places(start, p, at, bends.axis)
                .map_or(0.0, |places| {
                    plan.relief_m(places.map(|q| map.level_before_between(q)))
                });
            plan.level(start, at, bends, relief)
        })
    }

    /// Grows the volcanoes of a plan on the ground from before the stroke.
    /// Call this in a stroke. Returns the number of texels that changed.
    pub fn seamounts(&mut self, plan: &SeamountPlan) -> usize {
        assert_eq!(plan.face_size, self.n, "the face size of the plan");
        const BLOCK: usize = 32;
        let mut changed = 0;
        let mut near = Vec::new();
        for (face, rect) in plan.rects.into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            for by in (rect.y0..rect.y1).step_by(BLOCK) {
                for bx in (rect.x0..rect.x1).step_by(BLOCK) {
                    let (x1, y1) = ((bx + BLOCK).min(rect.x1), (by + BLOCK).min(rect.y1));
                    // The volcanoes that reach the block. A texel that no
                    // grown volcano reaches keeps its level.
                    let middle = self.texel_dir(face, (bx + x1) / 2, (by + y1) / 2);
                    let corners = [(bx, by), (x1 - 1, y1 - 1), (bx, y1 - 1), (x1 - 1, by)];
                    let far = corners
                        .map(|(x, y)| angle(middle, self.texel_dir(face, x, y)))
                        .into_iter()
                        .fold(0.0, f64::max)
                        + 2.0 * FRAC_PI_2 / self.n as f64;
                    let reaches = |v: &Volcano| angle(v.center(), middle) < v.reach() + far;
                    if !plan.volcanoes[..plan.grown].iter().any(reaches) {
                        continue;
                    }
                    near.clear();
                    near.extend(plan.volcanoes.iter().filter(|v| reaches(v)));
                    for y in by..y1 {
                        for x in bx..x1 {
                            let p = self.texel_dir(face, x, y);
                            let new = plan.level_of(&near, self.level_before(face, x, y), p);
                            if new != self.texel(face, x, y) {
                                self.set(face, x, y, new);
                                changed += 1;
                            }
                        }
                    }
                }
            }
        }
        changed
    }

    /// Lays the abyssal hills of a plan on the ground from before the
    /// stroke, as `ridge` lays an ocean ridge. Call this in a stroke.
    /// Returns the number of texels that changed.
    pub fn abyssal(&mut self, plan: &AbyssalPlan) -> usize {
        self.lay(&plan.line, |_, start, at, p| plan.level(start, at, p))
    }

    /// Lays the scarp of a plan on the ground from before the stroke, as
    /// `abyssal` lays abyssal hills. Call this in a stroke. Returns the
    /// number of texels that changed.
    pub fn scarp(&mut self, plan: &ScarpPlan) -> usize {
        self.lay(&plan.line, |_, start, at, p| {
            plan.level(start, at, plan.bend(p), plan.drop(p), plan.width_at(p))
        })
    }

    /// Adds a margin stamp: each sea texel under the brush moves toward the
    /// margin profile, by the weight of the brush. The land does not change.
    /// Call this in a stroke. Returns the number of texels that changed.
    pub fn margin(&mut self, plan: &MarginPlan) -> usize {
        assert_eq!(plan.face_size, self.n, "the face size of the plan");
        let mut changed = 0;
        for (face, rect) in plan.rects.into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let p = self.texel_dir(face, x, y);
                    let now = self.texel(face, x, y);
                    let new = plan.level(self.level_before(face, x, y), now, p);
                    if new != now {
                        self.set(face, x, y, new);
                        changed += 1;
                    }
                }
            }
        }
        changed
    }

    /// The level at a direction, from the 4 texels around it.
    pub(crate) fn level_at(&self, d: V3) -> f64 {
        self.level_between(d, true)
    }

    /// Writes the texels of a basin. Returns the number of texels that it
    /// wrote.
    pub fn basin(&mut self, cut: &BasinCut) -> usize {
        let mut count = 0;
        for (face, rect, data) in &cut.rects {
            self.store_rect(*face, *rect, data);
            self.mark_dirty(*face, *rect);
            count += data.len();
        }
        count
    }

    /// Lays a line brush on the ground from before the stroke. A texel near
    /// the new part of the line gets `level` of its level from before the
    /// stroke, its place on the line, and its direction. A texel that the
    /// brush does not reach gets its level from before the stroke. Returns
    /// the number of texels that changed.
    fn lay(
        &mut self,
        line: &LinePlan,
        level: impl Fn(&Heightmap, u16, LinePoint, V3) -> u16,
    ) -> usize {
        assert_eq!(line.face_size, self.n, "the face size of the plan");
        let mut changed = 0;
        for (face, rect) in line.rects.into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let p = self.texel_dir(face, x, y);
                    let place = match line.place(p) {
                        LinePlace::Far => continue,
                        LinePlace::Off => None,
                        LinePlace::On(place) => Some(place),
                    };
                    let start = self.level_before(face, x, y);
                    let new = place.map_or(start, |place| level(self, start, place, p));
                    if new != self.texel(face, x, y) {
                        self.set(face, x, y, new);
                        changed += 1;
                    }
                }
            }
        }
        changed
    }

    /// The level at a direction, from the 4 texels around it on its face in
    /// the ratio of the distances to their centers. If `past` is true, the
    /// texel grid continues past the face edges, and the level of a texel
    /// there comes from this function without `past`. If not, the texels at
    /// the face edge continue.
    pub(crate) fn level_between(&self, d: V3, past: bool) -> f64 {
        let (face, a, b) = face_of(d);
        let at = |a: f64| (warp(a) + 1.0) * 0.5 * self.n as f64 - 0.5;
        self.level_on_face(face, at(a), at(b), past)
    }

    /// The level from before the stroke at a direction, from the 4 texels
    /// around it on its face in the ratio of the distances to their
    /// centers. The texels at the face edge continue.
    pub(crate) fn level_before_between(&self, d: V3) -> f64 {
        let (face, a, b) = face_of(d);
        let n = self.n as i64;
        let at = |a: f64| (warp(a) + 1.0) * 0.5 * self.n as f64 - 0.5;
        let (x, y) = (at(a), at(b));
        let (x0, y0) = (x.floor(), y.floor());
        let level = |i: f64, j: f64| {
            let xi = (x0 as i64 + i as i64).clamp(0, n - 1) as usize;
            let yi = (y0 as i64 + j as i64).clamp(0, n - 1) as usize;
            f64::from(self.level_before(face, xi, yi))
        };
        let (tx, ty) = (x - x0, y - y0);
        let top = level(0.0, 0.0) + (level(1.0, 0.0) - level(0.0, 0.0)) * tx;
        let bottom = level(0.0, 1.0) + (level(1.0, 1.0) - level(0.0, 1.0)) * tx;
        top + (bottom - top) * ty
    }

    /// `level_between` for a place on a face in texels. The center of texel
    /// `i` is at `i`.
    pub(crate) fn level_on_face(&self, face: usize, x: f64, y: f64, past: bool) -> f64 {
        let n = self.n as i64;
        let (x0, y0) = (x.floor(), y.floor());
        let (tx, ty) = (x - x0, y - y0);
        let (xi, yi) = (x0 as i64, y0 as i64);
        let mix = |l: [f64; 4]| {
            // With 4 equal levels, each step gives that level.
            let top = l[0] + (l[1] - l[0]) * tx;
            let bottom = l[2] + (l[3] - l[2]) * tx;
            top + (bottom - top) * ty
        };
        if xi >= 0 && yi >= 0 && xi + 1 < n && yi + 1 < n {
            let (x, y, t) = (xi as usize, yi as usize, self.tile);
            let (column, row) = (x / t, y / t);
            if (x + 1) / t == column && (y + 1) / t == row {
                // The 4 texels are in one tile.
                let index = (face * self.per_side + row) * self.per_side + column;
                let Some(tile) = &self.tiles[index] else {
                    return f64::from(self.base);
                };
                let at = (y - row * t) * t + (x - column * t);
                let level = |at: usize| f64::from(tile[at]);
                return mix([level(at), level(at + 1), level(at + t), level(at + t + 1)]);
            }
        }
        let level = |i: i64, j: i64| {
            let (x, y) = (xi + i, yi + j);
            let on_face = (x.clamp(0, n - 1), y.clamp(0, n - 1));
            if past && (x, y) != on_face {
                let flat =
                    |i: i64| unwarp(((i as f64 + 0.5) / n as f64 * 2.0 - 1.0).clamp(-1.99, 1.99));
                self.level_between(face_dir(face, flat(x), flat(y)), false)
            } else {
                f64::from(self.texel(face, on_face.0 as usize, on_face.1 as usize))
            }
        };
        mix([level(0, 0), level(1, 0), level(0, 1), level(1, 1)])
    }
}
