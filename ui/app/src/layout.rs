//! Places cards for each arrangement. All cards in a field share one size, so
//! a single zoom maps any of them onto the whole stage.

use egui::{Pos2, Rect, Vec2, pos2, vec2};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum View {
    #[default]
    Cluster,
    Ring,
    Grid,
    List,
}

impl View {
    pub const ALL: [Self; 4] = [Self::Cluster, Self::Ring, Self::Grid, Self::List];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cluster => "Cluster",
            Self::Ring => "Ring",
            Self::Grid => "Grid",
            Self::List => "List",
        }
    }

    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|view| *view == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|view| view.label() == value)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arrangement {
    pub slot: Vec2,
    pub centers: Vec<Pos2>,
    /// Group index and the point its label hangs from (bottom center).
    pub labels: Vec<(usize, Pos2)>,
}

/// Largest card a field shows before anyone zooms in.
const CHIP: Vec2 = vec2(156.0, 36.0);
const GAP: f32 = 8.0;
const LABEL: f32 = 20.0;
/// Relaxing overlaps compares every pair, so very large fields skip it.
const RELAX_LIMIT: usize = 400;

/// Arranges cards inside a region whose top left corner is the origin.
/// `groups` holds the number of cards per group and `largest` caps grid cells.
pub fn arrange(view: View, groups: &[usize], region: Vec2, largest: Vec2) -> Arrangement {
    let count = groups.iter().sum();
    let region = region.max(Vec2::splat(40.0));
    if count == 0 {
        return Arrangement { slot: CHIP, ..Arrangement::default() };
    }
    match view {
        View::Grid => grid(count, region, largest),
        View::List => list(count, region),
        View::Ring => ring(count, region),
        View::Cluster => cluster(groups, count, region),
    }
}

fn grid(count: usize, region: Vec2, largest: Vec2) -> Arrangement {
    let gap = if count > 200 { 3.0 } else { GAP };
    let aspect = largest.x / largest.y;
    // Take the column count that gives the largest card of roughly the wanted
    // shape. Few enough candidates to try them all.
    let mut best = (0.0, 1, Vec2::ZERO);
    for columns in 1..=count {
        let rows = count.div_ceil(columns);
        let cell = vec2(
            (region.x - gap * (columns - 1) as f32) / columns as f32,
            (region.y - gap * (rows - 1) as f32) / rows as f32,
        )
        .min(largest);
        if cell.x < 1.0 || cell.y < 1.0 {
            continue;
        }
        let shape = (cell.x / cell.y / aspect).ln().abs();
        let score = cell.x * cell.y / (1.0 + 0.6 * shape);
        if score > best.0 {
            best = (score, columns, cell);
        }
    }
    let (_, columns, slot) = best;
    let slot = slot.max(Vec2::splat(1.0));
    let rows = count.div_ceil(columns);
    let step = slot + Vec2::splat(gap);
    let used = vec2(columns as f32, rows as f32) * step - Vec2::splat(gap);
    let origin = (region - used) / 2.0 + slot / 2.0;
    let centers = (0..count)
        .map(|index| (origin + vec2((index % columns) as f32, (index / columns) as f32) * step).to_pos2())
        .collect();
    Arrangement { slot, centers, labels: Vec::new() }
}

fn list(count: usize, region: Vec2) -> Arrangement {
    const ROW: f32 = 40.0;
    const READABLE_ROW: f32 = 24.0;
    let widest = ((region.x + GAP) / (260.0 + GAP)).floor().max(1.0) as usize;
    let columns = ((count as f32 * READABLE_ROW / region.y).ceil() as usize).clamp(1, widest);
    let rows = count.div_ceil(columns);
    let step_y = (region.y / rows as f32).min(ROW + 6.0);
    let gap = (step_y * 0.15).min(6.0);
    let slot = vec2(((region.x - GAP * (columns - 1) as f32) / columns as f32).min(980.0), (step_y - gap).max(1.0));
    let used_x = columns as f32 * (slot.x + GAP) - GAP;
    let origin = pos2((region.x - used_x) / 2.0 + slot.x / 2.0, slot.y / 2.0);
    // Columns read top to bottom, like a list that continues beside itself.
    let centers = (0..count)
        .map(|index| origin + vec2((index / rows) as f32 * (slot.x + GAP), (index % rows) as f32 * step_y))
        .collect();
    Arrangement { slot, centers, labels: Vec::new() }
}

fn chip_for(count: usize, region: Vec2, coverage: f32) -> Vec2 {
    let area = region.x * region.y * coverage / count as f32;
    let aspect = CHIP.x / CHIP.y;
    let width = (area * aspect).sqrt().min(CHIP.x).min(region.x * 0.45);
    vec2(width, (width / aspect).max(1.0))
}

fn ring(count: usize, region: Vec2) -> Arrangement {
    let mut slot = chip_for(count, region, 0.4);
    loop {
        if let Some(centers) = rings(count, region, slot) {
            return finish(slot, centers, region, Vec::new());
        }
        slot *= 0.9;
        if slot.x < 3.0 {
            return grid(count, region, slot.max(Vec2::splat(1.0)));
        }
    }
}

/// Fills concentric ellipses from the outside in, clockwise from the top.
fn rings(count: usize, region: Vec2, slot: Vec2) -> Option<Vec<Pos2>> {
    let middle = (region / 2.0).to_pos2();
    let mut radius = (region - slot) / 2.0;
    let mut centers = Vec::with_capacity(count);
    let clear = slot + Vec2::splat(GAP.min(slot.y * 0.4));
    while centers.len() < count {
        if radius.x < clear.x * 0.8 || radius.y < clear.y * 0.8 {
            // One card fits in the very center.
            if centers.len() + 1 == count {
                centers.push(middle);
                return Some(centers);
            }
            return None;
        }
        let at = |angle: f32| middle + vec2(angle.sin() * radius.x, -angle.cos() * radius.y);
        let apart = |a: Pos2, b: Pos2| (a.x - b.x).abs() >= clear.x || (a.y - b.y).abs() >= clear.y;
        let mut angles: Vec<f32> = vec![0.0];
        let mut angle = 0.0;
        while angle < std::f32::consts::TAU {
            angle += 0.01;
            let candidate = at(angle);
            let previous = at(*angles.last().unwrap_or(&0.0));
            if apart(candidate, previous) && apart(candidate, at(0.0)) && angle < std::f32::consts::TAU - 0.01 {
                angles.push(angle);
            }
        }
        let remaining = count - centers.len();
        if remaining < angles.len() {
            // Spread a partly filled ring evenly along its own positions.
            let stride = angles.len() as f32 / remaining as f32;
            angles = (0..remaining).map(|index| angles[(index as f32 * stride) as usize]).collect();
        }
        centers.extend(angles.into_iter().map(at));
        radius -= vec2(clear.x * 1.15, clear.y * 1.6);
    }
    Some(centers)
}

fn cluster(groups: &[usize], count: usize, region: Vec2) -> Arrangement {
    let mut slot = chip_for(count, region, 0.42);
    loop {
        let arrangement = spirals(groups, slot, region);
        // Very large fields use tiny cards, where overlaps do not matter.
        if count > RELAX_LIMIT || !overlapping(&arrangement) || slot.x < 12.0 {
            return arrangement;
        }
        slot *= 0.88;
    }
}

fn overlapping(arrangement: &Arrangement) -> bool {
    let Arrangement { slot, centers, .. } = arrangement;
    centers.iter().enumerate().any(|(index, first)| {
        centers[index + 1..].iter().any(|second| {
            let delta = (*second - *first).abs();
            delta.x < slot.x - 0.5 && delta.y < slot.y - 0.5
        })
    })
}

fn spirals(groups: &[usize], slot: Vec2, region: Vec2) -> Arrangement {
    let weights: Vec<f32> = groups.iter().map(|size| (*size as f32).sqrt() + 0.6).collect();
    let areas = split(Rect::from_min_size(Pos2::ZERO, region), &weights);
    let mut centers = Vec::with_capacity(groups.iter().sum());
    for (size, area) in groups.iter().zip(&areas) {
        let middle = area.center() + vec2(0.0, LABEL / 2.0);
        // A sunflower spiral stretched to the card's shape and the area.
        let reach = ((area.size() - slot) / 2.0).max(Vec2::splat(1.0));
        let spacing = slot * vec2(0.62, 1.05);
        let outer = (*size as f32).sqrt().max(1.0);
        let step = spacing.min(reach / outer);
        for index in 0..*size {
            let radius = (index as f32 + if *size > 1 { 0.5 } else { 0.0 }).sqrt();
            let angle = index as f32 * 2.399_963 - std::f32::consts::FRAC_PI_2;
            centers.push(middle + vec2(angle.cos() * step.x, angle.sin() * step.y) * radius * 1.35);
        }
    }
    finish(slot, centers, region, groups.to_vec())
}

/// Splits an area along its longer side so groups get room by their weight.
fn split(area: Rect, weights: &[f32]) -> Vec<Rect> {
    match weights.len() {
        0 => Vec::new(),
        1 => vec![area],
        length => {
            let half = length / 2;
            let total: f32 = weights.iter().sum();
            let share = weights[..half].iter().sum::<f32>() / total;
            // Cards are wide, so side by side only pays off in wide areas.
            let (first, second) = if area.width() > area.height() * 1.5 {
                area.split_left_right_at_fraction(share)
            } else {
                area.split_top_bottom_at_fraction(share)
            };
            let mut areas = split(first, &weights[..half]);
            areas.extend(split(second, &weights[half..]));
            areas
        }
    }
}

fn finish(slot: Vec2, mut centers: Vec<Pos2>, region: Vec2, groups: Vec<usize>) -> Arrangement {
    let top = if groups.is_empty() { 0.0 } else { LABEL };
    relax(&mut centers, slot, region, top);
    let mut labels = Vec::new();
    let mut start = 0;
    for (index, size) in groups.iter().enumerate() {
        let members = &centers[start..start + size];
        start += size;
        if let Some(highest) = members.iter().map(|center| center.y).reduce(f32::min) {
            let middle = members.iter().map(|center| center.x).sum::<f32>() / *size as f32;
            labels.push((index, pos2(middle, highest - slot.y / 2.0 - 5.0)));
        }
    }
    Arrangement { slot, centers, labels }
}

/// Pushes overlapping cards apart along the shorter way out.
fn relax(centers: &mut [Pos2], slot: Vec2, region: Vec2, top: f32) {
    let low = slot / 2.0 + vec2(0.0, top);
    let high = (region - slot / 2.0).max(low);
    let clamp = |center: Pos2| center.clamp(low.to_pos2(), high.to_pos2());
    let clear = slot + Vec2::splat((slot.y * 0.3).min(GAP));
    let passes = if centers.len() > RELAX_LIMIT { 0 } else { 120 };
    for _ in 0..passes {
        let mut moved = false;
        for first in 0..centers.len() {
            for second in first + 1..centers.len() {
                let delta = centers[second] - centers[first];
                let overlap = clear - delta.abs();
                if overlap.x <= 0.01 || overlap.y <= 0.01 {
                    continue;
                }
                moved = true;
                let sign = |value: f32| if value < 0.0 { -1.0 } else { 1.0 };
                let push = if overlap.x / clear.x < overlap.y / clear.y {
                    vec2(overlap.x * sign(delta.x), 0.0)
                } else {
                    vec2(0.0, overlap.y * sign(delta.y))
                } * 0.52;
                centers[first] = clamp(centers[first] - push);
                centers[second] = clamp(centers[second] + push);
            }
        }
        if !moved {
            break;
        }
    }
    for center in centers {
        *center = clamp(*center);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAGE: Vec2 = vec2(1360.0, 680.0);
    const CELL: Vec2 = vec2(240.0, 150.0);

    fn rects(arrangement: &Arrangement) -> Vec<Rect> {
        arrangement.centers.iter().map(|center| Rect::from_center_size(*center, arrangement.slot)).collect()
    }

    fn overlaps(rects: &[Rect]) -> usize {
        let mut found = 0;
        for (index, first) in rects.iter().enumerate() {
            found +=
                rects[index + 1..].iter().filter(|second| first.shrink(0.6).intersects(second.shrink(0.6))).count();
        }
        found
    }

    #[test]
    fn every_view_keeps_cards_inside_and_apart() {
        for region in [STAGE, vec2(420.0, 700.0), vec2(900.0, 420.0)] {
            for groups in [vec![1], vec![2, 1], vec![5, 9, 12], vec![26], vec![40, 3, 60]] {
                for view in View::ALL {
                    let arrangement = arrange(view, &groups, region, CELL);
                    let rects = rects(&arrangement);
                    assert_eq!(rects.len(), groups.iter().sum::<usize>(), "{view:?}");
                    let bounds = Rect::from_min_size(Pos2::ZERO, region).expand(0.5);
                    assert!(
                        rects.iter().all(|rect| bounds.contains_rect(*rect)),
                        "{view:?} {groups:?} leaves {region:?}"
                    );
                    assert_eq!(overlaps(&rects), 0, "{view:?} {groups:?} in {region:?}");
                }
            }
        }
    }

    #[test]
    fn thousands_of_cards_still_fit() {
        for view in View::ALL {
            let arrangement = arrange(view, &[10_000], STAGE, CELL);
            assert_eq!(arrangement.centers.len(), 10_000);
            assert!(arrangement.slot.x >= 1.0 && arrangement.slot.y >= 1.0);
            let bounds = Rect::from_min_size(Pos2::ZERO, STAGE).expand(1.0);
            assert!(arrangement.centers.iter().all(|center| bounds.contains(*center)), "{view:?}");
        }
    }

    #[test]
    fn small_grids_use_large_cards() {
        let arrangement = arrange(View::Grid, &[6], STAGE, CELL);
        assert!(arrangement.slot.x > 200.0 && arrangement.slot.y > 130.0, "{:?}", arrangement.slot);
    }

    #[test]
    fn clusters_label_each_group() {
        let arrangement = arrange(View::Cluster, &[3, 0, 4], STAGE, CELL);
        assert_eq!(arrangement.labels.iter().map(|(group, _)| *group).collect::<Vec<_>>(), [0, 2]);
    }

    #[test]
    fn empty_fields_are_fine() {
        assert!(arrange(View::Cluster, &[], STAGE, CELL).centers.is_empty());
    }
}
