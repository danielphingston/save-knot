//! The focus lens: the card under the pointer opens in place and its
//! neighbors step aside instead of being covered.

use egui::{Pos2, Rect, Vec2, vec2};

/// How far the push reaches, in units of the opened card's half size.
const REACH: f32 = 1.75;

/// Size of the opened card. Cards that already show their details stay as they
/// are, so a grid of them does not shuffle around under the pointer.
pub fn preview_size(card: Vec2, stage: Rect) -> Vec2 {
    if card.x >= 170.0 && card.y >= 96.0 {
        return card;
    }
    vec2(320.0, 178.0).min(stage.size() * 0.8).max(card)
}

/// The opened card's rectangle, kept on the stage. `amount` runs from 0 to 1.
pub fn opened(card: Rect, stage: Rect, amount: f32) -> Rect {
    let size = card.size() + (preview_size(card.size(), stage) - card.size()) * amount;
    let inside = stage.shrink(6.0);
    let half = size / 2.0;
    let axis = |value: f32, low: f32, high: f32| if low > high { (low + high) / 2.0 } else { value.clamp(low, high) };
    let center = Pos2::new(
        axis(card.center().x, inside.min.x + half.x, inside.max.x - half.x),
        axis(card.center().y, inside.min.y + half.y, inside.max.y - half.y),
    );
    Rect::from_center_size(card.center() + (center - card.center()) * amount, size)
}

/// Where a neighbor goes while `open` is on screen. Distance is measured in
/// boxes, so cards next to the opened one land just outside its edge and cards
/// beyond the reach do not move at all.
pub fn part(neighbor: Rect, open: Rect, amount: f32) -> Rect {
    let clear = (open.size() + neighbor.size()) / 2.0 + Vec2::splat(6.0);
    let delta = neighbor.center() - open.center();
    let distance = (delta.x.abs() / clear.x).max(delta.y.abs() / clear.y);
    if distance >= REACH || amount <= 0.0 {
        return neighbor;
    }
    let (direction, distance) = if distance < 1e-3 { (vec2(0.0, clear.y), 0.0) } else { (delta / distance, distance) };
    let pushed = 1.0 + distance * (REACH - 1.0) / REACH;
    let moved = distance + (pushed - distance) * amount;
    neighbor.translate(direction * moved - direction * distance)
}

/// Moves cards that ended up on top of each other apart again, and back onto
/// the field. Nothing changes while no two cards overlap, so the result follows
/// the lens smoothly as it opens.
pub fn settle(cards: &mut [Rect], open: Rect, field: Rect) {
    const ROUNDS: usize = 10;
    for _ in 0..ROUNDS {
        let mut moved = false;
        for first in 0..cards.len() {
            for second in first + 1..cards.len() {
                let push = way_out(cards[first], cards[second]) * 0.5;
                if push != Vec2::ZERO {
                    cards[first] = cards[first].translate(-push);
                    cards[second] = cards[second].translate(push);
                    moved = true;
                }
            }
        }
        for card in cards.iter_mut() {
            let inside = keep_inside(*card, field);
            let clear = clear_of(open, inside, field);
            moved |= clear != *card;
            *card = clear;
        }
        if !moved {
            return;
        }
    }
}

/// Sideways and up or down moves that take `other` off `card`, shortest first.
fn ways_out(card: Rect, other: Rect) -> Option<[Vec2; 2]> {
    let delta = other.center() - card.center();
    let overlap = (card.size() + other.size()) / 2.0 - delta.abs();
    if overlap.x <= 0.0 || overlap.y <= 0.0 {
        return None;
    }
    let sign = |value: f32| if value < 0.0 { -1.0 } else { 1.0 };
    let (across, along) = (vec2(overlap.x * sign(delta.x), 0.0), vec2(0.0, overlap.y * sign(delta.y)));
    Some(if overlap.x < overlap.y { [across, along] } else { [along, across] })
}

fn way_out(card: Rect, other: Rect) -> Vec2 {
    ways_out(card, other).map_or(Vec2::ZERO, |[shortest, _]| shortest)
}

/// Takes a card off the opened one, preferring a way that stays on the field.
fn clear_of(open: Rect, card: Rect, field: Rect) -> Rect {
    let Some(ways) = ways_out(open, card) else { return card };
    let moved = ways.map(|way| card.translate(way));
    moved.into_iter().find(|card| field.expand(0.5).contains_rect(*card)).unwrap_or(moved[0])
}

fn keep_inside(card: Rect, field: Rect) -> Rect {
    let low = (field.min - card.min).max(Vec2::ZERO);
    let high = (field.max - card.max).min(Vec2::ZERO);
    card.translate(low + high)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    const STAGE: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1200.0, 700.0) };

    fn chip(x: f32, y: f32) -> Rect {
        Rect::from_center_size(pos2(x, y), vec2(150.0, 34.0))
    }

    #[test]
    fn neighbors_never_end_up_under_the_opened_card() {
        let open = opened(chip(600.0, 350.0), STAGE, 1.0);
        for x in (300..900).step_by(17) {
            for y in (150..550).step_by(13) {
                let moved = part(chip(x as f32, y as f32), open, 1.0);
                assert!(!moved.intersects(open), "{x} {y}");
            }
        }
    }

    #[test]
    fn distant_cards_stay_put_and_the_edge_is_smooth() {
        let open = opened(chip(600.0, 350.0), STAGE, 1.0);
        assert_eq!(part(chip(100.0, 40.0), open, 1.0), chip(100.0, 40.0));
        let mut last = part(chip(600.0, 350.0), open, 1.0).center().y;
        for step in 0..600 {
            let y = 350.0 + step as f32 * 0.5;
            let moved = part(chip(600.0, y), open, 1.0).center().y;
            assert!((moved - last).abs() < 2.0 && moved >= y - 0.01, "{y}: {last} to {moved}");
            last = moved;
        }
    }

    #[test]
    fn opened_cards_stay_on_the_stage() {
        for center in [(10.0, 10.0), (1190.0, 690.0), (600.0, 5.0)] {
            assert!(STAGE.contains_rect(opened(chip(center.0, center.1), STAGE, 1.0)));
        }
        let large = Rect::from_center_size(pos2(600.0, 350.0), vec2(500.0, 400.0));
        assert_eq!(opened(large, STAGE, 1.0), large);
    }

    #[test]
    fn detailed_cards_stay_where_they_are() {
        let card = Rect::from_center_size(pos2(600.0, 350.0), vec2(200.0, 140.0));
        assert_eq!(opened(card, STAGE, 1.0), card);
    }

    #[test]
    fn pushed_cards_stay_on_the_field_and_apart() {
        let open = opened(chip(300.0, 300.0), STAGE, 1.0);
        let mut cards: Vec<Rect> = [(120.0, 280.0), (120.0, 320.0), (300.0, 340.0), (300.0, 262.0), (460.0, 300.0)]
            .map(|(x, y)| part(chip(x, y), open, 1.0))
            .to_vec();
        settle(&mut cards, open, STAGE);
        for (index, card) in cards.iter().enumerate() {
            assert!(STAGE.expand(0.5).contains_rect(*card), "{card:?}");
            assert!(!card.shrink(0.5).intersects(open), "{card:?} is under the lens");
            for other in &cards[index + 1..] {
                assert!(!card.shrink(1.0).intersects(other.shrink(1.0)), "{card:?} covers {other:?}");
            }
        }
        let mut still = vec![chip(100.0, 100.0), chip(900.0, 600.0)];
        settle(&mut still, open, STAGE);
        assert_eq!(still, [chip(100.0, 100.0), chip(900.0, 600.0)]);
    }

    #[test]
    fn a_closed_lens_changes_nothing() {
        let card = chip(600.0, 350.0);
        assert_eq!(opened(card, STAGE, 0.0), card);
        assert_eq!(part(chip(620.0, 360.0), card, 0.0), chip(620.0, 360.0));
    }
}
