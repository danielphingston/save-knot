//! The continuous zoom.
//!
//! The camera's position is a path of nodes and a fraction. At fraction 0 the
//! last node of the path fills the stage and shows its children as cards. As
//! the fraction grows to 1, one child grows until it fills the stage itself,
//! at which point it joins the path and the fraction starts again at 0. Both
//! descriptions of that moment draw the same picture, so there is no cut.

use egui::{Pos2, Rect, Vec2, pos2, vec2};

use crate::tree::Node;

/// Zoom fraction per wheel notch: about nine notches from a card to full size.
const NOTCH: f32 = 0.115;
/// Wheel input ignored after reaching a level, so one flick stops there.
const DETENT_SECONDS: f64 = 0.16;
const SETTLE_SECONDS: f64 = 0.2;

pub fn smoothstep(low: f32, high: f32, value: f32) -> f32 {
    let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

pub fn lerp_rect(from: Rect, to: Rect, t: f32) -> Rect {
    Rect::from_min_max(from.min + (to.min - from.min) * t, from.max + (to.max - from.max) * t)
}

/// How one field of cards maps to the screen at a zoom fraction.
#[derive(Clone, Copy, Debug)]
pub struct Projection {
    pub origin: Pos2,
    pub focus: Pos2,
    pub scale: Vec2,
    pub clip: Rect,
}

impl Projection {
    pub fn point(&self, point: Pos2) -> Pos2 {
        self.origin + (point - self.focus) * self.scale
    }

    pub fn invert(&self, screen: Pos2) -> Pos2 {
        self.focus + (screen - self.origin) / self.scale
    }

    pub fn card(&self, center: Pos2, slot: Vec2) -> Rect {
        Rect::from_center_size(self.point(center), slot * self.scale)
    }
}

/// The geometry the camera needs to know about the field it is in.
pub trait Scene {
    fn stage(&self) -> Rect;
    /// Where the field sits while its node fills the stage.
    fn region(&self) -> Rect;
    fn slot(&self) -> Vec2;
    fn children(&self) -> &[Node];
    fn center(&self, index: usize) -> Pos2;
    /// Whether the children are known. A trip waits here until they are.
    fn ready(&self) -> bool;
}

/// Keeps a card under the pointer while zooming, then brings it to the center.
#[derive(Clone, Debug)]
struct Anchor {
    child: Node,
    /// Screen position of `held`, a fixed point of the field.
    screen: Pos2,
    held: Pos2,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Arrival {
    Moving,
    Settled,
    /// The trip's next stop does not exist, for example a deleted backup.
    Missing(Node),
}

pub struct Camera {
    path: Vec<Node>,
    fraction: f32,
    /// Where the zoom is heading, counted in levels from the root.
    target: f32,
    focus: Option<Pos2>,
    anchor: Option<Anchor>,
    trip: Option<Vec<Node>>,
    last_wheel: f64,
    detent_until: f64,
    pub instant: bool,
}

impl Camera {
    pub fn new(path: Vec<Node>) -> Self {
        let target = path.len() as f32;
        Self {
            path,
            fraction: 0.0,
            target,
            focus: None,
            anchor: None,
            trip: None,
            last_wheel: f64::NEG_INFINITY,
            detent_until: 0.0,
            instant: false,
        }
    }

    pub fn path(&self) -> &[Node] {
        &self.path
    }

    pub fn current(&self) -> &Node {
        self.path.last().unwrap_or(&Node::Home)
    }

    pub fn fraction(&self) -> f32 {
        self.fraction
    }

    /// Where a trip or a finished zoom ends, for the address bar.
    pub fn destination(&self) -> &[Node] {
        self.trip.as_deref().unwrap_or(&self.path)
    }

    /// The child that is growing toward full size.
    pub fn growing(&self) -> Option<&Node> {
        (self.fraction > 0.0).then_some(self.anchor.as_ref()).flatten().map(|anchor| &anchor.child)
    }

    pub fn moving(&self) -> bool {
        self.trip.is_some() || (self.depth() - self.target).abs() > 1e-4
    }

    /// Whether the view has been still long enough to fetch details for it.
    pub fn settled(&self, now: f64) -> bool {
        !self.moving() && now - self.last_wheel > SETTLE_SECONDS
    }

    fn depth(&self) -> f32 {
        self.path.len() as f32 + self.fraction
    }

    pub fn projection(&self, scene: &dyn Scene) -> Projection {
        self.projection_at(scene, self.fraction)
    }

    fn projection_at(&self, scene: &dyn Scene, fraction: f32) -> Projection {
        let (stage, region, slot) = (scene.stage(), scene.region(), scene.slot());
        let full = stage.size() / slot.max(Vec2::splat(0.5));
        let scale = vec2(full.x.powf(fraction), full.y.powf(fraction));
        let spread = smoothstep(0.0, 0.7, fraction);
        let origin = region.center() + (stage.center() - region.center()) * spread;
        let clip = lerp_rect(region, stage, spread);
        let base = Projection { origin, focus: (region.size() / 2.0).to_pos2(), scale, clip };
        let focus = self
            .anchor
            .as_ref()
            .and_then(|anchor| self.anchored(scene, anchor, &base, fraction))
            .or(self.focus)
            .unwrap_or(base.focus);
        Projection { focus: clamp_focus(focus, region.size(), &base, fraction), ..base }
    }

    fn anchored(&self, scene: &dyn Scene, anchor: &Anchor, base: &Projection, fraction: f32) -> Option<Pos2> {
        let index = scene.children().iter().position(|child| *child == anchor.child)?;
        let center = scene.center(index);
        let held = anchor.screen + (center - anchor.held) * base.scale;
        let wanted = held + (scene.stage().center() - held) * pull(fraction);
        Some(center - (wanted - base.origin) / base.scale)
    }

    /// Re-expresses the current view as holding `child` at `screen`, without
    /// moving anything on screen.
    fn hold(&mut self, scene: &dyn Scene, child: usize, screen: Pos2) {
        let projection = self.projection(scene);
        let center = scene.center(child);
        let pull = pull(self.fraction).min(0.98);
        let shown = projection.point(center);
        let held = shown + (shown - scene.stage().center()) * (pull / (1.0 - pull));
        self.anchor = Some(Anchor {
            child: scene.children()[child].clone(),
            screen,
            held: center - (held - screen) / projection.scale,
        });
        self.focus = None;
    }

    /// Zooms by wheel notches around the pointer. Positive zooms in.
    pub fn wheel(&mut self, scene: &dyn Scene, notches: f32, pointer: Pos2, hovered: Option<usize>, now: f64) {
        self.last_wheel = now;
        if now < self.detent_until {
            self.detent_until = now + DETENT_SECONDS;
            return;
        }
        self.trip = None;
        let floor = self.path.len() as f32;
        if notches > 0.0 {
            if scene.children().is_empty() {
                return;
            }
            let growing = self.growing().and_then(|node| scene.children().iter().position(|child| child == node));
            // Once a card dominates the view, keep zooming into that card.
            let child = match growing {
                Some(index) if self.fraction > 0.45 => Some(index),
                _ => hovered.or_else(|| self.nearest(scene, pointer)),
            };
            if let Some(child) = child {
                // Beside the cards, hold the nearest card instead of the empty
                // space under the pointer, which would push every card away.
                let on_card = hovered == Some(child);
                let shown = self.projection(scene).point(scene.center(child));
                self.hold(scene, child, if on_card { pointer } else { shown });
            }
            self.target = self.target.max(floor - 0.2);
        }
        let step = (notches * NOTCH).clamp(-0.5, 0.5);
        self.target = (self.target + step).clamp((floor - 1.0).max(1.0), floor + 1.0);
    }

    pub fn nearest(&self, scene: &dyn Scene, screen: Pos2) -> Option<usize> {
        let point = self.projection(scene).invert(screen);
        let slot = scene.slot();
        let distance = |index: usize| ((scene.center(index) - point) / slot).length_sq();
        (0..scene.children().len()).min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
    }

    pub fn pan(&mut self, scene: &dyn Scene, delta: Vec2) {
        if self.fraction < 0.02 {
            return;
        }
        let projection = self.projection(scene);
        self.trip = None;
        self.focus = Some(projection.focus - delta / projection.scale);
        self.anchor = None;
        self.target = self.depth();
        self.focus = Some(self.projection(scene).focus);
        // Remember what is in the middle, so zooming goes on from there.
        if let Some(child) = self.nearest(scene, scene.stage().center()) {
            self.hold(scene, child, scene.stage().center());
        }
    }

    pub fn fly_to(&mut self, path: Vec<Node>) {
        if !path.is_empty() {
            self.trip = Some(path);
        }
    }

    /// Zooms out to the next whole level.
    pub fn out(&mut self) {
        let mut path = self.destination().to_vec();
        if self.trip.is_some() || self.fraction < 0.05 {
            if path.len() < 2 {
                return;
            }
            path.pop();
        }
        self.fly_to(path);
    }

    /// Levels still to cross on the current trip, at least one.
    fn levels_left(&self) -> usize {
        let Some(trip) = &self.trip else { return 1 };
        let common = trip.iter().zip(&self.path).take_while(|(a, b)| a == b).count();
        (self.path.len() - common + trip.len() - common).max(1)
    }

    /// The next stop of a trip that lies below the current place.
    pub fn next_stop(&self) -> Option<&Node> {
        let trip = self.trip.as_ref()?;
        trip.starts_with(&self.path).then(|| trip.get(self.path.len())).flatten()
    }

    /// Adds stops before the next one, for folders found on the way to a file.
    pub fn insert_stops(&mut self, stops: Vec<Node>) {
        let at = self.path.len();
        if let Some(trip) = &mut self.trip {
            trip.splice(at..at, stops);
        }
    }

    pub fn step(&mut self, scene: &dyn Scene, dt: f32, now: f64) -> Arrival {
        if let Some(arrival) = self.follow_trip(scene) {
            return arrival;
        }
        if self.trip.is_none() && now - self.last_wheel > SETTLE_SECONDS {
            // Finish a zoom that nearly reached a level.
            let part = self.target.fract();
            if part > 0.78 {
                self.target = self.target.ceil();
            } else if part < 0.1 {
                self.target = self.target.floor();
            }
        }
        let distance = self.target - self.depth();
        let moved = if self.instant || distance.abs() < 0.002 {
            distance
        } else {
            // Longer trips move faster, so crossing five levels stays quick.
            let hurry = self.levels_left() as f32 * 0.45 + 0.55;
            let (rate, slowest) = if self.trip.is_some() { (7.0 * hurry, 0.7 * hurry) } else { (16.0, 0.12) };
            let eased = distance * (1.0 - (-rate * dt).exp());
            let least = (slowest * dt).min(distance.abs()) * distance.signum();
            if eased.abs() > least.abs() { eased.clamp(-3.4 * hurry * dt, 3.4 * hurry * dt) } else { least }
        };
        self.advance(scene, moved, now);
        if self.moving() { Arrival::Moving } else { Arrival::Settled }
    }

    /// Points the target at the trip's next stop.
    fn follow_trip(&mut self, scene: &dyn Scene) -> Option<Arrival> {
        let trip = self.trip.clone()?;
        let common = trip.iter().zip(&self.path).take_while(|(a, b)| a == b).count();
        if common < self.path.len() {
            self.target = (self.path.len() - 1) as f32 + if self.fraction > 0.0 { 1.0 } else { 0.0 };
            if self.fraction <= 0.0 {
                self.target = (self.path.len() - 1) as f32;
            }
            return None;
        }
        let Some(next) = trip.get(self.path.len()) else {
            self.target = self.path.len() as f32;
            if self.fraction <= 0.0 {
                self.trip = None;
                return Some(Arrival::Settled);
            }
            return None;
        };
        if self.growing().is_some_and(|child| child != next) && self.fraction > 0.02 {
            // Leave the card that was growing before heading to another one.
            self.target = self.path.len() as f32;
            return None;
        }
        match scene.children().iter().position(|child| child == next) {
            Some(index) => {
                if self.anchor.as_ref().is_none_or(|anchor| anchor.child != *next) {
                    let screen = self.projection(scene).point(scene.center(index));
                    self.hold(scene, index, screen);
                }
                self.target = (self.path.len() + 1) as f32;
                None
            }
            None if scene.ready() => {
                self.trip = None;
                self.target = self.path.len() as f32;
                Some(Arrival::Missing(next.clone()))
            }
            None => Some(Arrival::Moving),
        }
    }

    /// Moves by at most one level, changing the path at whole levels.
    fn advance(&mut self, scene: &dyn Scene, moved: f32, now: f64) {
        let next = self.fraction + moved;
        if next >= 0.9995 {
            let Some(child) = self.anchor.take().map(|anchor| anchor.child) else {
                self.fraction = 0.0;
                self.target = self.path.len() as f32;
                return;
            };
            self.path.push(child);
            self.arrive(now);
        } else if next < -0.0005 && self.path.len() > 1 {
            let child = self.path.pop().unwrap_or(Node::Home);
            self.fraction = (1.0 + next).clamp(0.0, 0.999);
            // The scene still describes the level being left, and the stage
            // center is the only point needed: the child fills the stage.
            self.focus = None;
            self.anchor = Some(Anchor { child, screen: scene.stage().center(), held: Pos2::new(f32::NAN, 0.0) });
        } else {
            self.fraction = next.max(0.0);
            if self.fraction <= 0.0005 {
                self.fraction = 0.0;
                if (self.target - self.path.len() as f32).abs() < 1e-3 {
                    self.focus = None;
                    self.anchor = None;
                }
            }
        }
    }

    fn arrive(&mut self, now: f64) {
        self.fraction = 0.0;
        self.focus = None;
        self.anchor = None;
        if self.trip.is_none() {
            self.target = self.path.len() as f32;
            self.detent_until = now + DETENT_SECONDS;
        }
    }

    /// Completes the switch to an outer level once its scene is available.
    pub fn enter_scene(&mut self, scene: &dyn Scene) {
        if let Some(anchor) = &mut self.anchor
            && anchor.held.x.is_nan()
        {
            match scene.children().iter().position(|child| *child == anchor.child) {
                Some(index) => anchor.held = scene.center(index),
                None => self.anchor = None,
            }
        }
    }

    /// Steps back when the node on screen no longer exists.
    pub fn retreat_from(&mut self, missing: &Node) {
        if let Some(index) = self.path.iter().position(|node| node == missing) {
            let keep = index.max(1);
            self.fly_to(self.path[..keep].to_vec());
        }
    }
}

/// How strongly the growing card is drawn to the center of the stage.
fn pull(fraction: f32) -> f32 {
    smoothstep(0.25, 1.0, fraction)
}

/// Keeps the field on screen: centered at rest, free to reach any card later.
fn clamp_focus(focus: Pos2, field: Vec2, projection: &Projection, fraction: f32) -> Pos2 {
    let free = smoothstep(0.35, 0.8, fraction);
    let axis = |value: f32, size: f32, visible: f32| {
        let half = (visible / 2.0).min(size / 2.0) * (1.0 - free);
        value.clamp(half, (size - half).max(half))
    };
    let visible = projection.clip.size() / projection.scale;
    pos2(axis(focus.x, field.x, visible.x), axis(focus.y, field.y, visible.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Arrangement, View, arrange};

    struct TestScene {
        children: Vec<Node>,
        arrangement: Arrangement,
        ready: bool,
    }

    const STAGE: Rect = Rect { min: pos2(0.0, 40.0), max: pos2(1400.0, 780.0) };
    const REGION: Rect = Rect { min: pos2(320.0, 90.0), max: pos2(1380.0, 760.0) };

    fn node(name: &str) -> Node {
        Node::Game(name.to_owned())
    }

    fn scene(count: usize) -> TestScene {
        TestScene {
            children: (0..count).map(|index| node(&format!("g{index}"))).collect(),
            arrangement: arrange(View::Cluster, &[count], REGION.size(), vec2(240.0, 150.0)),
            ready: true,
        }
    }

    impl Scene for TestScene {
        fn stage(&self) -> Rect {
            STAGE
        }
        fn region(&self) -> Rect {
            REGION
        }
        fn slot(&self) -> Vec2 {
            self.arrangement.slot
        }
        fn children(&self) -> &[Node] {
            &self.children
        }
        fn center(&self, index: usize) -> Pos2 {
            self.arrangement.centers[index]
        }
        fn ready(&self) -> bool {
            self.ready
        }
    }

    fn camera() -> Camera {
        Camera::new(vec![Node::Home, node("root")])
    }

    fn run(camera: &mut Camera, scene: &TestScene, seconds: f32, now: &mut f64) -> Arrival {
        let mut arrival = Arrival::Moving;
        for _ in 0..(seconds * 60.0) as usize {
            *now += 1.0 / 60.0;
            camera.enter_scene(scene);
            arrival = camera.step(scene, 1.0 / 60.0, *now);
            if arrival != Arrival::Moving {
                break;
            }
        }
        arrival
    }

    fn card(camera: &Camera, scene: &TestScene, index: usize) -> Rect {
        camera.projection(scene).card(scene.center(index), scene.slot())
    }

    #[test]
    fn a_card_fills_the_stage_exactly_when_it_opens() {
        let scene = scene(12);
        let mut camera = camera();
        camera.hold(&scene, 7, pos2(500.0, 300.0));
        camera.fraction = 1.0;
        let rect = card(&camera, &scene, 7);
        assert!((rect.min - STAGE.min).length() < 0.5 && (rect.max - STAGE.max).length() < 0.5, "{rect:?}");
    }

    #[test]
    fn at_rest_the_field_sits_in_its_region() {
        let scene = scene(12);
        let camera = camera();
        let projection = camera.projection(&scene);
        assert!((projection.point(Pos2::ZERO) - REGION.min).length() < 0.01);
        assert_eq!(projection.clip, REGION);
    }

    #[test]
    fn scrolling_opens_the_card_under_the_pointer_and_stops_there() {
        let scene = scene(12);
        let mut camera = camera();
        let pointer = card(&camera, &scene, 5).center();
        let mut now = 1.0;
        let mut widths = vec![card(&camera, &scene, 5).width()];
        for _ in 0..40 {
            camera.wheel(&scene, 1.0, pointer, Some(5), now);
            for _ in 0..3 {
                now += 1.0 / 60.0;
                camera.step(&scene, 1.0 / 60.0, now);
            }
            if camera.path().len() == 3 {
                break;
            }
            widths.push(card(&camera, &scene, 5).width());
        }
        assert_eq!(camera.path(), [Node::Home, node("root"), node("g5")]);
        assert_eq!(camera.fraction(), 0.0);
        assert!(widths.windows(2).all(|pair| pair[1] >= pair[0]), "{widths:?}");
        // The rest of the same flick must not run on into the next level.
        for _ in 0..10 {
            now += 0.05;
            camera.wheel(&scene, 1.0, pointer, Some(0), now);
            camera.step(&scene, 0.05, now);
        }
        assert_eq!(camera.path().len(), 3);
        assert_eq!(camera.fraction(), 0.0);
    }

    #[test]
    fn zooming_beside_the_cards_keeps_one_in_view() {
        let scene = scene(1);
        let mut camera = camera();
        let mut now = 1.0;
        while camera.path().len() == 2 {
            camera.wheel(&scene, 0.5, REGION.max - vec2(20.0, 20.0), None, now);
            now += 1.0 / 60.0;
            camera.step(&scene, 1.0 / 60.0, now);
            assert!(camera.path().len() == 3 || STAGE.contains(card(&camera, &scene, 0).center()));
        }
    }

    #[test]
    fn zooming_never_jumps() {
        let scene = scene(26);
        let mut camera = Camera::new(vec![Node::Home]);
        let mut now = 1.0;
        let mut last = card(&camera, &scene, 3);
        let frame = |camera: &mut Camera, last: &mut Rect, now: &mut f64| {
            *now += 1.0 / 60.0;
            camera.step(&scene, 1.0 / 60.0, *now);
            let rect = card(camera, &scene, 3);
            let limit = 40.0 + last.width() * 0.25;
            assert!((rect.center() - last.center()).length() < limit, "{last:?} to {rect:?}");
            assert!(rect.width() / last.width() < 1.2 && last.width() / rect.width() < 1.2);
            *last = rect;
        };
        // Zoom toward one card, wander to another, then back out.
        for (target, notches, steps) in [(3, 1.0, 3), (9, 1.0, 1), (3, 0.6, 3), (3, -1.0, 9)] {
            for _ in 0..steps {
                let pointer = card(&camera, &scene, target).center();
                camera.wheel(&scene, notches, pointer, Some(target), now);
                for _ in 0..4 {
                    frame(&mut camera, &mut last, &mut now);
                }
            }
        }
    }

    #[test]
    fn moving_the_pointer_mid_zoom_keeps_the_picture() {
        let scene = scene(26);
        let mut camera = camera();
        camera.wheel(&scene, 4.0, card(&camera, &scene, 3).center(), Some(3), 1.0);
        for frame in 0..60 {
            camera.step(&scene, 1.0 / 60.0, 1.0 + f64::from(frame) / 60.0);
        }
        let before = card(&camera, &scene, 3);
        camera.hold(&scene, 11, pos2(900.0, 500.0));
        let after = card(&camera, &scene, 3);
        assert!((before.center() - after.center()).length() < 1.0, "{before:?} {after:?}");
    }

    #[test]
    fn scrolling_out_returns_to_the_parent_and_ends_at_home() {
        let scene = scene(4);
        let mut camera = Camera::new(vec![Node::Home, node("g1")]);
        let mut now = 1.0;
        for _ in 0..60 {
            camera.wheel(&scene, -1.0, STAGE.center(), None, now);
            now += 0.05;
            camera.enter_scene(&scene);
            camera.step(&scene, 0.05, now);
        }
        assert_eq!(camera.path(), [Node::Home]);
        assert_eq!(camera.fraction(), 0.0);
        let projection = camera.projection(&scene);
        assert!((projection.point(Pos2::ZERO) - REGION.min).length() < 0.5);
    }

    #[test]
    fn trips_go_through_the_shared_ancestor() {
        let scene = scene(4);
        let mut camera = Camera::new(vec![Node::Home, node("root"), node("g1")]);
        camera.fly_to(vec![Node::Home, node("root"), node("g2")]);
        let mut now = 0.0;
        let mut shortest = 3;
        for _ in 0..600 {
            now += 1.0 / 60.0;
            camera.enter_scene(&scene);
            let arrival = camera.step(&scene, 1.0 / 60.0, now);
            shortest = shortest.min(camera.path().len());
            if arrival == Arrival::Settled {
                break;
            }
        }
        assert_eq!(camera.path().last(), Some(&node("g2")));
        assert_eq!(shortest, 2);
        assert!(now < 2.0, "the trip took {now} seconds");
    }

    #[test]
    fn trips_wait_for_data_and_report_missing_stops() {
        let mut scene = scene(4);
        scene.ready = false;
        let mut camera = camera();
        let mut now = 0.0;
        camera.fly_to(vec![Node::Home, node("root"), node("gone")]);
        assert_eq!(run(&mut camera, &scene, 0.5, &mut now), Arrival::Moving);
        scene.ready = true;
        assert_eq!(run(&mut camera, &scene, 0.5, &mut now), Arrival::Missing(node("gone")));
        assert_eq!(run(&mut camera, &scene, 0.5, &mut now), Arrival::Settled);
        assert_eq!(camera.path().len(), 2);
    }

    #[test]
    fn reduced_motion_arrives_without_animation() {
        let scene = scene(4);
        let mut camera = camera();
        camera.instant = true;
        camera.fly_to(vec![Node::Home, node("root"), node("g2")]);
        let mut now = 0.0;
        assert_eq!(run(&mut camera, &scene, 0.1, &mut now), Arrival::Settled);
        assert_eq!(camera.path().last(), Some(&node("g2")));
    }

    #[test]
    fn details_wait_until_the_view_is_still() {
        let scene = scene(4);
        let mut camera = camera();
        camera.wheel(&scene, 2.0, STAGE.center(), Some(1), 10.0);
        assert!(!camera.settled(10.1));
        let mut now = 10.0;
        run(&mut camera, &scene, 3.0, &mut now);
        assert!(camera.settled(now + 0.3));
    }

    #[test]
    fn escape_returns_one_level_at_a_time() {
        let scene = scene(4);
        let mut camera = Camera::new(vec![Node::Home, node("root"), node("g1")]);
        camera.instant = true;
        let mut now = 0.0;
        camera.out();
        run(&mut camera, &scene, 0.5, &mut now);
        assert_eq!(camera.path().len(), 2);
        camera.out();
        run(&mut camera, &scene, 0.5, &mut now);
        camera.out();
        run(&mut camera, &scene, 0.5, &mut now);
        assert_eq!(camera.path(), [Node::Home]);
    }
}
