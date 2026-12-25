//! The cards of one field: which ones there are, where they sit, and how they
//! glide when the arrangement changes.

use std::collections::HashMap;
use std::rc::Rc;

use egui::{Pos2, Rect, Vec2, vec2};

use crate::camera::{Projection, Scene, lerp, smoothstep};
use crate::describe::{self, Card};
use crate::format::Clock;
use crate::layout::{Arrangement, View, arrange};
use crate::library::{self, Contents, Sort};
use crate::store::Store;
use crate::tree::{Field, Node, Place};

const GLIDE_SECONDS: f64 = 0.45;
/// Grid cards stop growing here, with room for a picture and three facts.
const LARGEST: Vec2 = vec2(300.0, 176.0);
const LARGEST_FEW: Vec2 = vec2(440.0, 320.0);
/// "3 min ago" is worked out again this often.
const REFRESH_WORDS_MS: i64 = 30_000;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Basis {
    revision: u64,
    view: View,
    sort: Sort,
    size: Vec2,
    words: i64,
}

pub struct Cards {
    pub contents: Contents,
    pub cards: Vec<Card>,
    pub arrangement: Arrangement,
    basis: Basis,
    /// Earlier positions of the same cards while they glide.
    before: Option<(Arrangement, f64)>,
}

impl Cards {
    /// Positions right now, part way through a glide if there is one.
    pub fn placed(&self, now: f64) -> Arrangement {
        let Some((before, since)) = &self.before else {
            return self.arrangement.clone();
        };
        let t = smoothstep(0.0, 1.0, ((now - since) / GLIDE_SECONDS) as f32);
        Arrangement {
            slot: before.slot + (self.arrangement.slot - before.slot) * t,
            centers: before
                .centers
                .iter()
                .zip(&self.arrangement.centers)
                .map(|(from, to)| *from + (*to - *from) * t)
                .collect(),
            labels: if t > 0.6 { self.arrangement.labels.clone() } else { Vec::new() },
        }
    }

    pub fn gliding(&self, now: f64) -> bool {
        self.before.as_ref().is_some_and(|(_, since)| now - since < GLIDE_SECONDS)
    }
}

#[derive(Default)]
pub struct Fields {
    cache: HashMap<Node, Rc<Cards>>,
    pub views: HashMap<Field, View>,
    pub sort: Sort,
    /// Jump instead of gliding.
    pub instant: bool,
}

impl Fields {
    pub fn view(&self, field: Field) -> View {
        let fallback = match field {
            Field::Places | Field::Files => View::Grid,
            Field::Events => View::List,
            _ => View::Cluster,
        };
        self.views.get(&field).copied().unwrap_or(fallback)
    }

    fn contents(&self, store: &Store, clock: &dyn Clock, node: &Node) -> Contents {
        let grouped = self.view(node.field()) == View::Cluster;
        match node {
            Node::Home => Contents::flat(Place::ALL.map(Node::Place).to_vec()),
            Node::Place(Place::Library) => {
                library::library(&store.games, self.sort, grouped, store.status.r2_configured)
            }
            Node::Place(Place::Ignored) => {
                Contents::flat(store.ignored.iter().map(|game| Node::Ignored(game.id.clone())).collect())
            }
            Node::Place(Place::Activity) => {
                library::events(&store.activity.events, store.activity.total, grouped, clock)
            }
            Node::Game(id) => {
                let backups = store.backups.get(id).map_or(&[][..], Vec::as_slice);
                library::backups(id, backups, grouped, clock)
            }
            Node::Backup { game, id } => store
                .file_list(game, id)
                .map_or_else(Contents::default, |list| library::files(game, id, "", &list.tree, &list.detail, grouped)),
            Node::Folder { game, backup, path } => {
                store.file_list(game, backup).map_or_else(Contents::default, |list| {
                    library::files(game, backup, path, &list.tree, &list.detail, grouped)
                })
            }
            _ => Contents::default(),
        }
    }

    /// The cards inside `node`, arranged for a field of `size`.
    pub fn cards(&mut self, store: &Store, clock: &dyn Clock, node: &Node, size: Vec2, now: f64) -> Rc<Cards> {
        let basis = Basis {
            revision: store.revision,
            view: self.view(node.field()),
            sort: self.sort,
            size,
            words: clock.now_ms() / REFRESH_WORDS_MS,
        };
        let old = self.cache.get(node).cloned();
        if let Some(old) = &old
            && old.basis == basis
        {
            return old.clone();
        }
        let contents = self.contents(store, clock, node);
        let cards = contents
            .nodes
            .iter()
            .map(|child| {
                let mut card = describe::card(store, clock, child);
                if matches!(child, Node::Folder { .. }) {
                    card.title = describe::crumb(store, clock, child, Some(node));
                }
                card
            })
            .collect();
        let same_cards = old.as_ref().is_some_and(|old| old.contents == contents);
        let arrangement = match &old {
            Some(old) if same_cards && old.basis.size == size && old.basis.view == basis.view => {
                old.arrangement.clone()
            }
            _ => {
                let sizes: Vec<usize> = contents.groups.iter().map(|(_, size)| *size).collect();
                let few = *node == Node::Home || contents.nodes.len() <= 4;
                let largest = if few { LARGEST_FEW } else { LARGEST };
                arrange(basis.view, &sizes, size, largest)
            }
        };
        let before = old.filter(|_| !self.instant).and_then(|old| glide(&old, &contents, &arrangement, size, now));
        let cards = Rc::new(Cards { contents, cards, arrangement, basis, before });
        self.cache.insert(node.clone(), cards.clone());
        cards
    }

    pub fn forget_all_but(&mut self, keep: impl Fn(&Node) -> bool) {
        if self.cache.len() > 64 {
            self.cache.retain(|node, _| keep(node));
        }
    }
}

/// Where each card starts its glide. New cards appear in place, and a resized
/// window moves everything at once instead.
fn glide(old: &Cards, contents: &Contents, target: &Arrangement, size: Vec2, now: f64) -> Option<(Arrangement, f64)> {
    if old.basis.size != size || old.contents.nodes.is_empty() {
        return None;
    }
    if old.arrangement == *target {
        return old.before.clone();
    }
    let placed = old.placed(now);
    let known: HashMap<&Node, Pos2> = old.contents.nodes.iter().zip(placed.centers.iter().copied()).collect();
    let centers = contents
        .nodes
        .iter()
        .zip(&target.centers)
        .map(|(node, center)| known.get(node).copied().unwrap_or(*center))
        .collect();
    Some((Arrangement { slot: placed.slot, centers, labels: Vec::new() }, now))
}

/// Where a node's own parts sit inside its rectangle.
#[derive(Clone, Copy, Debug)]
pub struct Parts {
    pub title: Pos2,
    pub title_size: f32,
    pub title_width: f32,
    pub column: Rect,
    pub region: Rect,
}

const COLUMN: f32 = 300.0;
pub const NARROW: f32 = 760.0;

/// The parts of a node that fills the stage.
fn page(rect: Rect, stage: Rect, column: f32) -> Parts {
    let pad = 22.0_f32.min(rect.width() * 0.04);
    let inner = rect.shrink(pad);
    let title = inner.min;
    if column <= 0.0 {
        let region = Rect::from_min_max(inner.min + vec2(0.0, (rect.height() * 0.12).min(64.0)), inner.max);
        return Parts { title, title_size: 26.0, title_width: inner.width(), column: Rect::NOTHING, region };
    }
    let below_title = (rect.height() * 0.1).min(44.0);
    if stage.width() < NARROW {
        let split = inner.min.y + inner.height() * 0.46;
        return Parts {
            title,
            title_size: 22.0,
            title_width: inner.width(),
            column: Rect::from_min_max(inner.min + vec2(0.0, below_title), Pos2::new(inner.max.x, split)),
            region: Rect::from_min_max(Pos2::new(inner.min.x, split + 14.0), inner.max),
        };
    }
    let column = column.min(rect.width() * 0.4);
    Parts {
        title,
        title_size: 26.0,
        title_width: column,
        column: Rect::from_min_max(inner.min + vec2(0.0, below_title), Pos2::new(inner.min.x + column, inner.max.y)),
        region: Rect::from_min_max(Pos2::new(inner.min.x + column + pad * 1.4, inner.min.y), inner.max),
    }
}

pub const CARD_PAD: f32 = 12.0;

/// The parts of a node shown as a card, before it opens.
fn small(rect: Rect) -> Parts {
    let inner = rect.shrink(CARD_PAD.min(rect.width() * 0.08));
    let split = inner.min.y + (inner.height() * 0.5).min(112.0);
    Parts {
        title: inner.min,
        title_size: 14.0,
        title_width: inner.width(),
        column: Rect::NOTHING,
        region: Rect::from_min_max(Pos2::new(inner.min.x, split), inner.max),
    }
}

/// Blends from the card's arrangement to the page's as `open` goes to 1.
pub fn parts(node: &Node, rect: Rect, stage: Rect, open: f32) -> Parts {
    // Pages without cards or a form have the whole width for their text.
    let column = match node {
        Node::Home => 0.0,
        Node::Place(Place::Cloud | Place::Device) => COLUMN,
        _ if node.field() == Field::Leaf => COLUMN * 1.9,
        _ => COLUMN,
    };
    let page = page(rect, stage, column);
    if open >= 1.0 {
        return page;
    }
    let small = small(rect);
    Parts {
        title: small.title + (page.title - small.title) * open,
        title_size: lerp(small.title_size, page.title_size, open),
        title_width: lerp(small.title_width, page.title_width, open),
        column: page.column,
        region: crate::camera::lerp_rect(small.region, page.region, open),
    }
}

/// The field the camera moves in this frame.
pub struct FieldScene {
    pub stage: Rect,
    pub region: Rect,
    pub cards: Rc<Cards>,
    pub placed: Arrangement,
    pub ready: bool,
}

impl Scene for FieldScene {
    fn stage(&self) -> Rect {
        self.stage
    }
    fn region(&self) -> Rect {
        self.region
    }
    fn slot(&self) -> Vec2 {
        self.placed.slot
    }
    fn children(&self) -> &[Node] {
        &self.cards.contents.nodes
    }
    fn center(&self, index: usize) -> Pos2 {
        self.placed.centers.get(index).copied().unwrap_or(Pos2::ZERO)
    }
    fn ready(&self) -> bool {
        self.ready
    }
}

/// Fits a field arranged for the stage into a smaller region.
pub fn fitted(region: Rect, full: Vec2) -> Projection {
    Projection {
        origin: region.min,
        focus: Pos2::ZERO,
        scale: region.size() / full.max(Vec2::splat(1.0)),
        clip: region,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::FixedClock;
    use crate::model::Game;
    use egui::pos2;

    const STAGE: Rect = Rect { min: pos2(0.0, 44.0), max: pos2(1400.0, 780.0) };
    const SIZE: Vec2 = vec2(1000.0, 680.0);

    fn store() -> Store {
        let mut store = Store::default();
        store.games = (0..12)
            .map(|index| Game { id: format!("g{index}"), display_name: format!("Game {index}"), ..Game::default() })
            .collect();
        store
    }

    #[test]
    fn an_open_card_has_the_parts_of_a_page() {
        let node = Node::Game("a".to_owned());
        let (almost, page) = (parts(&node, STAGE, STAGE, 0.9999), parts(&node, STAGE, STAGE, 1.0));
        assert!((almost.region.min - page.region.min).length() < 0.2);
        assert!((almost.title - page.title).length() < 0.2);
        assert!(page.region.min.x > page.column.max.x);
    }

    #[test]
    fn narrow_windows_stack_the_field_below_the_details() {
        let stage = Rect::from_min_size(pos2(0.0, 44.0), vec2(390.0, 700.0));
        let page = parts(&Node::Game("a".to_owned()), stage, stage, 1.0);
        assert!(page.region.min.y > page.column.max.y);
        assert!(page.region.width() > 340.0);
    }

    #[test]
    fn cards_glide_to_a_new_arrangement() {
        let (store, clock) = (store(), FixedClock(0));
        let node = Node::Place(Place::Library);
        let mut fields = Fields::default();
        let cluster = fields.cards(&store, &clock, &node, SIZE, 1.0);
        fields.views.insert(Field::Library, View::Grid);
        let grid = fields.cards(&store, &clock, &node, SIZE, 1.0);
        assert!(grid.gliding(1.1));
        assert_eq!(grid.placed(1.0).slot, cluster.arrangement.slot);
        assert_eq!(grid.placed(3.0).centers, grid.arrangement.centers);
        assert!(!grid.gliding(3.0));
    }

    #[test]
    fn unchanged_data_is_not_arranged_again() {
        let (store, clock) = (store(), FixedClock(0));
        let node = Node::Place(Place::Library);
        let mut fields = Fields::default();
        let first = fields.cards(&store, &clock, &node, SIZE, 1.0);
        assert!(Rc::ptr_eq(&first, &fields.cards(&store, &clock, &node, SIZE, 2.0)));
        // A changed window size moves cards without a glide.
        assert!(!fields.cards(&store, &clock, &node, SIZE * 0.8, 2.0).gliding(2.0));
    }
}
