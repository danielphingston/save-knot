//! Arranges any number of bodies on rings around a center.
//!
//! A few bodies get wide rings of large icons. As their number grows the icons
//! shrink, first all together and then ring by ring toward the rim. Because
//! each ring is a fixed fraction of the one before, the rings always end inside
//! the space they are given, however many bodies there are.

use std::f32::consts::TAU;

use egui::{Vec2, vec2};

/// Distance between neighbors on a ring, in body diameters.
const ALONG: f32 = 1.62;
/// Distance between rings, in body diameters. Leaves room for a name.
const ACROSS: f32 = 1.55;
/// Bodies never start smaller than this share of the largest size. Beyond that
/// the outer rings shrink instead, so the first ones stay easy to recognize.
const FIRST_RING: f32 = 0.6;
/// Revolutions per second of the innermost ring.
const PACE: f32 = 1.0 / 105.0;
const STEPS: usize = 48;

/// One elliptical path, measured so that bodies move and spread evenly.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub axes: Vec2,
    pub length: f32,
    /// Share of the length covered at each step of the angle.
    covered: [f32; STEPS + 1],
}

impl Path {
    pub fn new(axes: Vec2) -> Self {
        let point = |step: usize| {
            let (sin, cos) = (step as f32 / STEPS as f32 * TAU).sin_cos();
            vec2(axes.x * cos, axes.y * sin)
        };
        let mut covered = [0.0; STEPS + 1];
        for step in 1..=STEPS {
            covered[step] = covered[step - 1] + (point(step) - point(step - 1)).length();
        }
        let length = covered[STEPS];
        covered.iter_mut().for_each(|share| *share /= length.max(1e-6));
        Self { axes, length, covered }
    }

    /// The angle after traveling `share` of the way around.
    pub fn angle(&self, share: f32) -> f32 {
        let share = share.rem_euclid(1.0);
        let after = self.covered.partition_point(|covered| *covered <= share).clamp(1, STEPS);
        let (low, high) = (self.covered[after - 1], self.covered[after]);
        let within = (share - low) / (high - low).max(1e-6);
        (after as f32 - 1.0 + within) / STEPS as f32 * TAU
    }
}

pub fn on(axes: Vec2, angle: f32) -> Vec2 {
    vec2(axes.x * angle.cos(), axes.y * angle.sin())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    pub path: Path,
    pub count: usize,
    /// Radius of the bodies on this ring.
    pub radius: f32,
    /// Free distance to the next ring.
    pub gap: f32,
    /// Where the first body starts, as a share of the way around.
    pub start: f32,
    /// Revolutions per second.
    pub pace: f32,
}

impl Ring {
    pub fn new(axes: Vec2, count: usize, radius: f32, gap: f32) -> Self {
        Self { path: Path::new(axes), count, radius, gap, start: 0.0, pace: PACE }
    }

    /// Distance between neighbors along the ring.
    pub fn spacing(&self) -> f32 {
        self.path.length / self.count.max(1) as f32
    }

    pub fn angle(&self, index: usize, spin: f64) -> f32 {
        let turned = (f64::from(self.pace) * spin).rem_euclid(1.0) as f32;
        self.path.angle(self.start + index as f32 / self.count.max(1) as f32 + turned)
    }
}

/// The free space for rings, between two ellipses.
#[derive(Clone, Copy, Debug)]
pub struct Band {
    pub inner: Vec2,
    pub outer: Vec2,
}

impl Band {
    fn at(&self, share: f32) -> Vec2 {
        self.inner + (self.outer - self.inner) * share
    }

    /// Its thickness where it is thinnest.
    fn depth(&self) -> f32 {
        (self.outer - self.inner).min_elem().max(1.0)
    }
}

struct Trial {
    axes: Vec2,
    size: f32,
    capacity: usize,
}

/// Rings of bodies that start `size` wide and shrink by `ratio` per ring.
/// Returns nothing when `count` bodies do not fit.
fn trial(count: usize, band: Band, size: f32, ratio: f32) -> Option<(Vec<Trial>, f32)> {
    let mut rings = Vec::new();
    let (mut used, mut held, mut size) = (0.0, 0, size);
    while held < count {
        let row = size * ACROSS / band.depth();
        if used + row * 0.94 > 1.0 || rings.len() > 400 {
            return None;
        }
        let axes = band.at(used + row / 2.0);
        let capacity = ((Path::new(axes).length / (size * ALONG)) as usize).max(1);
        rings.push(Trial { axes, size, capacity });
        held += capacity;
        used += row;
        size *= ratio;
    }
    Some((rings, used))
}

/// The largest value between `low` and `high` that fits, or `low`.
fn largest(low: f32, high: f32, fits: impl Fn(f32) -> bool) -> f32 {
    if fits(high) {
        return high;
    }
    let (mut low, mut high) = (low, high);
    for _ in 0..14 {
        let middle = f32::midpoint(low, high);
        if fits(middle) { low = middle } else { high = middle }
    }
    low
}

/// Spreads `count` bodies, at most `size` wide, over rings inside `band`.
pub fn pack(count: usize, band: Band, size: f32) -> Vec<Ring> {
    if count == 0 {
        return Vec::new();
    }
    let size = size.min(band.depth() / ACROSS).max(1.0);
    let first = size * FIRST_RING;
    let (width, ratio) = if trial(count, band, first, 1.0).is_some() {
        (largest(first, size, |width| trial(count, band, width, 1.0).is_some()), 1.0)
    } else {
        // Small enough that endlessly many rings would still fit.
        let safe = (1.0 - first * ACROSS / band.depth() * 1.02).clamp(0.05, 1.0);
        (first, largest(safe, 1.0, |ratio| trial(count, band, first, ratio).is_some()))
    };
    let Some((rings, used)) = trial(count, band, width, ratio) else {
        return vec![Ring::new(band.at(0.5), count, width / 2.0, 0.0)];
    };
    // Leftover space goes mostly outside, so a short list stays near the center.
    let shift = (band.outer - band.inner) * ((1.0 - used).max(0.0) * 0.4);
    let capacity: usize = rings.iter().map(|ring| ring.capacity).sum();
    let innermost = (rings[0].axes + shift).min_elem();
    let beyond = (1.0 - used).max(0.0) * 0.6 * band.depth();
    let last = rings.len() - 1;
    let (mut placed, mut room) = (0, 0);
    rings
        .iter()
        .enumerate()
        .map(|(index, ring)| {
            // Every ring is filled to the same degree.
            room += ring.capacity;
            let through = if index + 1 == rings.len() { count } else { (count * room).div_ceil(capacity).min(count) };
            let own = through - placed;
            placed = through;
            let axes = ring.axes + shift;
            Ring {
                start: (index as f32 * 0.381_966).fract(),
                // Outer rings take longer, as planets do.
                pace: PACE * (innermost / axes.min_elem()).powf(1.5),
                ..Ring::new(
                    axes,
                    own,
                    ring.size / 2.0,
                    ring.size * (ACROSS - 1.0) + if index == last { beyond } else { 0.0 },
                )
            }
        })
        .filter(|ring| ring.count > 0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAND: Band = Band { inner: vec2(240.0, 170.0), outer: vec2(640.0, 370.0) };

    fn centers(rings: &[Ring], spin: f64) -> Vec<(Vec2, f32)> {
        let on_ring = |ring: &Ring| {
            (0..ring.count).map(|index| (on(ring.path.axes, ring.angle(index, spin)), ring.radius)).collect::<Vec<_>>()
        };
        rings.iter().flat_map(on_ring).collect()
    }

    #[test]
    fn any_number_of_bodies_fits_without_touching() {
        for count in [1, 2, 7, 22, 60, 150, 400, 1200, 5000] {
            let rings = pack(count, BAND, 84.0);
            assert_eq!(rings.iter().map(|ring| ring.count).sum::<usize>(), count);
            let bodies = centers(&rings, 12.0);
            for (index, (at, radius)) in bodies.iter().enumerate() {
                let edge = (at.x / (BAND.outer.x + 3.0)).powi(2) + (at.y / (BAND.outer.y + 3.0)).powi(2);
                assert!(edge <= 1.0, "{count}: {at:?} is outside");
                if count <= 400 {
                    for (other, size) in &bodies[..index] {
                        assert!((*at - *other).length() > radius + size, "{count} bodies overlap");
                    }
                }
            }
        }
    }

    #[test]
    fn the_first_ring_stays_recognizable_in_a_huge_library() {
        let few = pack(12, BAND, 84.0);
        let many = pack(3000, BAND, 84.0);
        assert!(few[0].radius > 38.0);
        assert!(many[0].radius >= 84.0 * FIRST_RING / 2.0 - 0.1);
        assert!(many.last().unwrap().radius < 4.0);
        assert!(many.windows(2).all(|pair| pair[1].radius <= pair[0].radius));
    }

    #[test]
    fn bodies_spread_evenly_along_a_flat_ring() {
        let ring = Ring::new(vec2(600.0, 200.0), 24, 10.0, 0.0);
        let points: Vec<Vec2> = (0..24).map(|index| on(ring.path.axes, ring.angle(index, 0.0))).collect();
        let steps: Vec<f32> = (0..24).map(|index| (points[(index + 1) % 24] - points[index]).length()).collect();
        let (low, high) = steps.iter().fold((f32::MAX, 0.0_f32), |(low, high), step| (low.min(*step), high.max(*step)));
        assert!(high / low < 1.12, "{low} to {high}");
    }

    #[test]
    fn spinning_moves_bodies_smoothly_and_returns() {
        let ring = &pack(9, BAND, 84.0)[0];
        let at = |spin: f64| on(ring.path.axes, ring.angle(0, spin));
        let step = (at(10.0) - at(10.0 + 1.0 / 60.0)).length();
        assert!(step > 0.01 && step < 1.0, "{step}");
        let round = 1.0 / f64::from(ring.pace);
        assert!((at(3.0) - at(3.0 + round * 40.0)).length() < 1.0);
    }
}
