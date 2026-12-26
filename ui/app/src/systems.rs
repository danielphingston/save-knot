//! Which bodies orbit what, and where each one is right now.

use std::collections::HashMap;
use std::rc::Rc;

use egui::{Vec2, vec2};

use crate::camera::{Seat, lerp, smoothstep};
use crate::library::{self, Age, Filters, Sort, sorted_games};
use crate::orbit::{Band, EVEN, Ring, STEEP, on, pack};
use crate::store::Store;
use crate::tree::{Node, Place};

/// How long bodies take to move to a new orbit.
const GLIDE: f64 = 0.9;
/// A game that was just played takes longer, so its way in can be seen.
const RISE: f64 = 2.2;
/// Ages are looked at again this often, in milliseconds.
const AGING: i64 = 10 * crate::format::MINUTE;

/// Where a body belongs.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    /// The ring it is on, or none for the center.
    ring: Option<usize>,
    index: usize,
}

/// Where a body was when its orbit changed.
#[derive(Clone, Copy, Debug)]
struct Was {
    axes: Vec2,
    angle: f32,
    radius: f32,
}

#[derive(Clone, Debug, Default)]
pub struct System {
    pub nodes: Vec<Node>,
    pub rings: Vec<Ring>,
    /// How many of the first nodes pass the search and filters.
    pub lit: usize,
    /// What the games on some orbits have in common, by the first ring of each.
    pub marks: Vec<(usize, &'static str)>,
    spots: Vec<Spot>,
    index: HashMap<Node, usize>,
    center: f32,
    from: HashMap<Node, Was>,
    moved_at: f64,
    /// Games that became active and are on their way in.
    rising: Vec<Node>,
}

impl System {
    fn add(&mut self, nodes: impl IntoIterator<Item = Node>, rings: Vec<Ring>) {
        let first = self.rings.len();
        let mut nodes = nodes.into_iter();
        for (number, ring) in rings.iter().enumerate() {
            for (index, node) in nodes.by_ref().take(ring.count).enumerate() {
                self.index.insert(node.clone(), self.nodes.len());
                self.nodes.push(node);
                self.spots.push(Spot { ring: Some(first + number), index });
            }
        }
        self.rings.extend(rings);
    }

    pub fn position(&self, node: &Node) -> Option<usize> {
        self.index.get(node).copied()
    }

    pub fn ring(&self, index: usize) -> Option<&Ring> {
        self.spots.get(index).and_then(|spot| spot.ring).and_then(|ring| self.rings.get(ring))
    }

    pub fn gliding(&self, now: f64) -> bool {
        now - self.moved_at < if self.rising.is_empty() { GLIDE } else { RISE }
    }

    /// Games on their way to an inner orbit.
    pub fn rising(&self, now: f64) -> &[Node] {
        if now - self.moved_at < RISE { &self.rising } else { &[] }
    }

    fn polar(&self, index: usize, spin: f64) -> Was {
        let spot = self.spots[index];
        match spot.ring.map(|ring| &self.rings[ring]) {
            Some(ring) => Was { axes: ring.path.axes, angle: ring.angle(spot.index, spin), radius: ring.radius },
            None => Was { axes: Vec2::ZERO, angle: 0.0, radius: self.center },
        }
    }

    pub fn seat(&self, index: usize, spin: f64, now: f64) -> Seat {
        let mut at = self.polar(index, spin);
        if self.gliding(now) {
            let time = if self.rising.contains(&self.nodes[index]) { RISE } else { GLIDE };
            let share = smoothstep(0.0, 1.0, ((now - self.moved_at) / time) as f32);
            // New bodies come out of the center.
            let was = self.from.get(&self.nodes[index]).copied().unwrap_or(Was { axes: Vec2::ZERO, radius: 0.0, ..at });
            let turn =
                (at.angle - was.angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            at = Was {
                axes: was.axes + (at.axes - was.axes) * share,
                angle: was.angle + turn * share,
                radius: lerp(was.radius, at.radius, share),
            };
        }
        Seat { offset: on(at.axes, at.angle), radius: at.radius.max(0.01) }
    }
}

/// A node's radius while it fills the view. The rest of the space is for what
/// orbits it. The outermost node has no body of its own.
pub fn page_radius(node: &Node, stage: Vec2) -> f32 {
    let radius = match node {
        Node::Home => 1.0,
        _ if node.has_orbits() => (stage.y * 0.3).min(stage.x * 0.42),
        _ => (stage.y * 0.465).min(stage.x * 0.85),
    };
    radius.max(1.0)
}

/// Half the size of the space orbits may use.
fn reach(stage: Vec2) -> Vec2 {
    let half = vec2(stage.x / 2.0 - 40.0, stage.y / 2.0 - 30.0).max(Vec2::splat(20.0));
    vec2(half.x.min(half.y * 1.85), half.y.min(half.x * 1.7))
}

/// What a node's bodies are and where they go.
fn arrange(store: &Store, node: &Node, stage: Vec2, filters: &Filters, sort: Sort, clock: i64) -> System {
    let mut system = System::default();
    let outer = reach(stage);
    let stretch = |radius: f32, share: f32| {
        // Orbits near a round body are round and flatten toward the window.
        vec2(lerp(radius, outer.x, share), lerp(radius, outer.y, share)).min(outer)
    };
    if *node == Node::Home {
        let center = (stage.min_elem() * 0.086).clamp(8.0, 76.0);
        system.center = center;
        system.index.insert(Node::Place(Place::Library), 0);
        system.nodes.push(Node::Place(Place::Library));
        system.spots.push(Spot { ring: None, index: 0 });
        // The settings have the rim to themselves, so games can be close.
        let size = (center * 0.5).min(40.0);
        let rim = (outer - Vec2::splat(size / 2.0)).max(Vec2::splat(center));
        let settings = Ring { pace: crate::orbit::PACE * 0.3, ..Ring::new(rim, Place::ORBIT.len(), size / 2.0, 22.0) };
        system.add(Place::ORBIT.map(Node::Place), vec![settings]);
        let inner = (stretch(center, 0.03) + vec2(6.0, (center * 0.32).min(26.0))).min(rim - Vec2::splat(size));
        // The names of the settings hang below them.
        let outer = (rim - vec2(size * 0.75, size * 0.5 + 32.0)).max(inner + Vec2::splat(4.0));
        let connected = store.status.r2_configured;
        let sorted = sorted_games(&store.games, sort);
        let searching = filters.active();
        let (found, others): (Vec<_>, Vec<_>) =
            sorted.into_iter().partition(|game| !searching || filters.matches(game, connected));
        // Recent games come closer than others, and every age has its orbits.
        let ages = sort == Sort::Recent && !searching;
        let groups: Vec<usize> = if ages {
            Age::ALL.iter().map(|age| found.iter().filter(|game| Age::of(game, clock) == *age).count()).collect()
        } else {
            vec![found.len()]
        };
        let nodes = |games: Vec<&crate::model::Game>| {
            games.into_iter().map(|game| Node::Game(game.id.clone())).collect::<Vec<_>>()
        };
        let largest = (outer.min_elem() * 0.26).clamp(12.0, 92.0);
        // Games that do not match wait as dust near the rim.
        let edge = if others.is_empty() { outer } else { inner + (outer - inner) * 0.82 };
        let rings = pack(&groups, Band { inner, outer: edge }, largest, if ages { STEEP } else { EVEN });
        if ages {
            let first = |group: usize| rings.iter().position(|ring| ring.group == group).map(|ring| ring + 1);
            system.marks = Age::ALL
                .iter()
                .enumerate()
                .filter_map(|(group, age)| first(group).map(|ring| (ring, age.label())))
                .collect();
        }
        system.add(nodes(found), rings);
        system.lit = system.nodes.len();
        let rings = pack(&[others.len()], Band { inner: edge, outer }, 14.0, EVEN);
        system.add(nodes(others), rings);
        return system;
    }
    let body = page_radius(node, stage);
    let mut inner = stretch(body, 0.0) + vec2(14.0, 10.0);
    if let Node::Game(id) = node {
        let size = 34.0_f32.min(body * 0.2);
        let ring = stretch(body, 0.14) + Vec2::splat(size * 0.62);
        system
            .add([Node::Locations(id.clone()), Node::Skipped(id.clone())], vec![Ring::new(ring, 2, size / 2.0, 24.0)]);
        inner = ring + Vec2::splat(size * 0.6);
    }
    // On small windows the orbits may leave the screen rather than vanish.
    let outer = outer.max(inner + Vec2::splat(body * 0.36));
    let nodes: Vec<Node> = match node {
        Node::Game(id) => store
            .backups
            .get(id)
            .into_iter()
            .flatten()
            .map(|backup| Node::Backup { game: id.clone(), id: backup.id.clone() })
            .collect(),
        Node::Backup { game, id: backup } | Node::Folder { game, backup, .. } => {
            let folder = if let Node::Folder { path, .. } = node { path.as_str() } else { "" };
            store
                .file_list(game, backup)
                .map(|list| library::files(game, backup, folder, &list.tree, &list.detail))
                .unwrap_or_default()
        }
        Node::Place(Place::Activity) => {
            let events = store.activity.events.len();
            let more = (events < store.activity.total as usize).then_some(Node::OlderEvents);
            (0..events).map(Node::Event).chain(more).collect()
        }
        Node::Place(Place::Ignored) => store.ignored.iter().map(|game| Node::Ignored(game.id.clone())).collect(),
        _ => Vec::new(),
    };
    let rings = pack(&[nodes.len()], Band { inner, outer }, (body * 0.24).clamp(16.0, 52.0), EVEN);
    system.add(nodes, rings);
    system.lit = system.nodes.len();
    system
}

struct Held {
    system: Rc<System>,
    key: (u64, Vec2, Filters, Sort, i64),
    used_at: f64,
}

#[derive(Default)]
pub struct Systems {
    pub sort: Sort,
    pub filters: Filters,
    /// Moves bodies to new places without a glide.
    pub instant: bool,
    /// The time of day in milliseconds, for how long ago games were played.
    pub clock: i64,
    held: HashMap<Node, Held>,
    spins: HashMap<Node, Spin>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Spin {
    turned: f64,
    pace: f32,
}

impl Systems {
    pub fn get(&mut self, store: &Store, node: &Node, stage: Vec2, now: f64) -> Rc<System> {
        let filters = if *node == Node::Home { self.filters.clone() } else { Filters::default() };
        let aged = if *node == Node::Home { self.clock / AGING } else { 0 };
        let key = (store.revision, stage, filters, self.sort, aged);
        if let Some(held) = self.held.get_mut(node) {
            held.used_at = now;
            if held.key == key {
                return held.system.clone();
            }
        }
        let mut next = arrange(store, node, stage, &key.2, self.sort, self.clock);
        let spin = self.spin(node);
        next.moved_at = f64::NEG_INFINITY;
        if let Some(held) = self.held.get_mut(node) {
            let old = &held.system;
            let counts = |system: &System| system.rings.iter().map(|ring| ring.count).collect::<Vec<_>>();
            let same = old.nodes == next.nodes
                && counts(old) == counts(&next)
                && old.lit == next.lit
                && old.marks == next.marks;
            if held.key.1 != stage || self.instant {
                // A resized window or reduced motion moves bodies at once.
            } else if same {
                held.key = key;
                return old.clone();
            } else if old.nodes.len() > 1 {
                next.moved_at = now;
                if self.sort == Sort::Recent && held.key.2 == key.2 && held.key.3 == key.3 {
                    let ring = |system: &System, node: &Node| system.spots[*system.index.get(node)?].ring;
                    let inward = |node: &&Node| {
                        matches!(node, Node::Game(_))
                            && ring(old, node).is_some_and(|was| ring(&next, node) < Some(was))
                    };
                    // When many move at once, it is not about any one of them.
                    let rising: Vec<Node> = next.nodes.iter().filter(inward).take(5).cloned().collect();
                    next.rising = if rising.len() < 5 { rising } else { Vec::new() };
                }
                next.from = old
                    .nodes
                    .iter()
                    .enumerate()
                    .map(|(index, node)| {
                        let mut was = old.polar(index, spin);
                        if old.gliding(now) {
                            // Interrupted glides go on from where they are.
                            let place = old.seat(index, spin, now);
                            let angle = place.offset.y.atan2(place.offset.x);
                            was = Was { axes: Vec2::splat(place.offset.length()), angle, radius: place.radius };
                        }
                        (node.clone(), was)
                    })
                    .collect();
            } else {
                next.moved_at = now;
            }
        } else if next.nodes.len() > 1 && !self.instant && *node == Node::Home {
            next.moved_at = now;
        }
        let system = Rc::new(next);
        self.held.insert(node.clone(), Held { system: system.clone(), key, used_at: now });
        system
    }

    /// Drops systems that have not been shown for a while.
    pub fn forget(&mut self, now: f64) {
        self.held.retain(|_, held| now - held.used_at < 5.0);
        let held = &self.held;
        self.spins.retain(|node, _| held.contains_key(node));
    }

    pub fn spin(&self, node: &Node) -> f64 {
        self.spins.get(node).map_or(0.0, |spin| spin.turned)
    }

    /// Eases a system toward `pace`, where 1 is its normal speed.
    pub fn turn(&mut self, node: &Node, pace: f32, dt: f32) {
        let spin = self.spins.entry(node.clone()).or_insert(Spin { turned: 0.0, pace });
        spin.pace += (pace - spin.pace) * (1.0 - (-6.0 * dt).exp());
        if (spin.pace - pace).abs() < 0.002 {
            spin.pace = pace;
        }
        spin.turned += f64::from(spin.pace * dt);
    }

    /// Turns a system by hand. Returns the pace to coast on with.
    pub fn push(&mut self, node: &Node, seconds: f32, pace: f32) {
        let spin = self.spins.entry(node.clone()).or_default();
        spin.turned += f64::from(seconds);
        spin.pace = pace;
    }

    pub fn turning(&self, node: &Node) -> bool {
        self.spins.get(node).is_some_and(|spin| spin.pace.abs() > 0.001)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Game;

    const STAGE: Vec2 = vec2(1440.0, 790.0);

    fn store(count: usize) -> Store {
        let mut store = Store::default();
        store.games = (0..count)
            .map(|index| Game {
                id: format!("g{index}"),
                display_name: format!("Game {index}"),
                available_sources: 1,
                ..Game::default()
            })
            .collect();
        store
    }

    #[test]
    fn everything_orbits_inside_the_window() {
        for stage in [STAGE, vec2(420.0, 740.0), vec2(900.0, 420.0), vec2(2560.0, 1300.0)] {
            for count in [0, 1, 22, 300, 2000] {
                let system = arrange(&store(count), &Node::Home, stage, &Filters::default(), Sort::Name, 0);
                assert_eq!(system.nodes.len(), count + 8);
                for index in 0..system.nodes.len() {
                    let place = system.seat(index, 30.0, 100.0);
                    let edge = place.offset.abs() + Vec2::splat(place.radius);
                    assert!(edge.x <= stage.x / 2.0 && edge.y <= stage.y / 2.0, "{count} in {stage:?}: {edge:?}");
                }
            }
        }
    }

    #[test]
    fn matching_games_move_inward_and_grow() {
        let store = store(400);
        let mut systems = Systems::default();
        let all = systems.get(&store, &Node::Home, STAGE, 1.0);
        systems.filters.query = "game 39".to_owned();
        let found = systems.get(&store, &Node::Home, STAGE, 5.0);
        // The center, the settings and games 39 and 390 to 399.
        assert_eq!(found.lit, 8 + 11);
        let node = Node::Game("g390".to_owned());
        let radius = |system: &System, now| system.seat(system.position(&node).unwrap(), 0.0, now).radius;
        assert!(radius(&found, 10.0) > radius(&all, 10.0) * 2.0);
        // The glide starts exactly where the game was.
        assert!((radius(&found, 5.0) - radius(&all, 5.0)).abs() < 0.01);
        assert!(found.gliding(5.5) && !found.gliding(6.0));
    }

    #[test]
    fn a_game_that_was_just_played_moves_to_the_innermost_orbit() {
        let day = crate::format::DAY;
        let clock = crate::format::parse_time("2026-12-26T12:00:00Z").unwrap();
        let mut store = store(60);
        for (index, game) in store.games.iter_mut().enumerate() {
            let day = 25 - index as i64 / 4;
            game.last_change = Some(format!("2026-12-{day:02}T10:00:00Z"));
        }
        let mut systems = Systems { clock, ..Systems::default() };
        let before = systems.get(&store, &Node::Home, STAGE, 1.0);
        assert_eq!(before.marks.iter().map(|(_, name)| *name).collect::<Vec<_>>(), ["This week", "This month"]);
        let node = Node::Game("g59".to_owned());
        let distance = |system: &System, now| system.seat(system.position(&node).unwrap(), 0.0, now).offset.length();
        assert!(before.rising(9.0).is_empty(), "nothing is news at first");

        store.games[59].last_played = Some("2026-12-26T11:59:00Z".to_owned());
        store.revision += 1;
        let after = systems.get(&store, &Node::Home, STAGE, 10.0);
        assert_eq!(after.rising(10.5), std::slice::from_ref(&node));
        assert_eq!(after.ring(after.position(&node).unwrap()), after.rings.get(1), "first ring after the settings");
        assert!((distance(&after, 10.0) - distance(&before, 10.0)).abs() < 0.5, "starts where it was");
        assert!(distance(&after, 20.0) < distance(&before, 10.0));
        assert!(after.gliding(11.5) && !after.gliding(13.0));

        // Ages move on although nothing happens.
        systems.clock += 40 * day;
        let later = systems.get(&store, &Node::Home, STAGE, 30.0);
        assert_eq!(later.marks.iter().map(|(_, name)| *name).collect::<Vec<_>>(), ["Earlier"]);
    }

    #[test]
    fn unchanged_data_keeps_its_places() {
        let mut store = store(12);
        let mut systems = Systems::default();
        let first = systems.get(&store, &Node::Home, STAGE, 1.0);
        store.revision += 1;
        assert!(Rc::ptr_eq(&first, &systems.get(&store, &Node::Home, STAGE, 2.0)));
        assert!(!systems.get(&store, &Node::Home, STAGE * 0.8, 3.0).gliding(3.0), "resizing moves at once");
    }

    #[test]
    fn a_stopped_system_stays_put() {
        let mut systems = Systems::default();
        systems.turn(&Node::Home, 1.0, 0.5);
        assert!(systems.turning(&Node::Home) && systems.spin(&Node::Home) > 0.4);
        for _ in 0..300 {
            systems.turn(&Node::Home, 0.0, 1.0 / 60.0);
        }
        assert!(!systems.turning(&Node::Home));
    }
}
