//! The continuous zoom.
//!
//! The camera is always between two places: the last node of `path`, and one of
//! the bodies orbiting it. `fraction` says how far it has gone, evenly in
//! octaves, so every turn of the wheel enlarges the picture by the same factor.
//! At fraction 1 the body fills the view, joins the path, and its own orbits
//! take over. Both descriptions of that moment draw the same picture.

use egui::{Pos2, Rect, Vec2};

use crate::tree::Node;

/// How much one wheel notch enlarges, as a natural logarithm.
const NOTCH: f32 = 0.19;
/// Wheel input ignored after reaching a place, so one flick stops there. A
/// longer scroll goes on after the second one.
const DETENT_SECONDS: f64 = 0.18;
const LONGEST_DETENT: f64 = 0.45;
const IDLE_SECONDS: f64 = 0.22;
/// A zoom that stops this close to a place goes the rest of the way.
const SNAP: f32 = 0.3;

pub fn smoothstep(low: f32, high: f32, value: f32) -> f32 {
    let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// A body as its parent sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    /// From the parent's center, while the parent fills the view.
    pub offset: Vec2,
    pub radius: f32,
}

/// What the camera needs to know about the bodies.
pub trait World {
    fn stage(&self) -> Rect;
    fn seat(&self, parent: &Node, child: &Node) -> Option<Seat>;
    /// The node's radius while it fills the view.
    fn page(&self, node: &Node) -> f32;
    /// How far past filling the view a node can grow, as a logarithm.
    fn extra(&self, node: &Node) -> f32;
    /// Whether what orbits the node is known. A trip waits here until it is.
    fn ready(&self, node: &Node) -> bool;
}

/// What the wheel is turned over.
#[derive(Clone, Debug, PartialEq)]
pub enum Aim {
    /// A body in orbit.
    Body(Node),
    /// The place that already fills the view.
    Here,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Arrival {
    Moving,
    Settled,
    /// The trip's next stop does not exist, for example a deleted backup.
    Missing(Node),
}

/// The body being zoomed into.
#[derive(Clone, Debug)]
struct Nearing {
    node: Node,
    /// Its center, from the middle of the stage.
    at: Vec2,
}

pub struct Camera {
    path: Vec<Node>,
    nearing: Option<Nearing>,
    fraction: f32,
    /// Enlargement beyond filling the view, as a logarithm.
    extra: f32,
    /// Zoom still to be carried out, as a logarithm.
    pending: f32,
    hold: Vec2,
    speed: f32,
    trip: Option<Vec<Node>>,
    last_wheel: f64,
    detent_until: f64,
    arrived_at: f64,
    pub instant: bool,
}

/// Where a system is on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub center: Pos2,
    pub zoom: f32,
}

impl View {
    pub fn child(&self, seat: Seat, page: f32) -> Self {
        Self { center: self.center + seat.offset * self.zoom, zoom: seat.radius * self.zoom / page }
    }

    fn parent(&self, seat: Seat, page: f32) -> Self {
        let zoom = self.zoom * page / seat.radius;
        Self { center: self.center - seat.offset * zoom, zoom }
    }
}

impl Camera {
    pub fn new(path: Vec<Node>) -> Self {
        Self {
            path,
            nearing: None,
            fraction: 0.0,
            extra: 0.0,
            pending: 0.0,
            hold: Vec2::ZERO,
            speed: 0.0,
            trip: None,
            last_wheel: f64::NEG_INFINITY,
            detent_until: 0.0,
            arrived_at: f64::NEG_INFINITY,
            instant: false,
        }
    }

    pub fn path(&self) -> &[Node] {
        &self.path
    }

    pub fn current(&self) -> &Node {
        self.path.last().unwrap_or(&Node::Home)
    }

    /// The node the picture is mostly about.
    pub fn focus(&self) -> &Node {
        match &self.nearing {
            Some(nearing) if self.fraction > 0.6 => &nearing.node,
            _ => self.current(),
        }
    }

    pub fn nearing(&self) -> Option<&Node> {
        self.nearing.as_ref().map(|nearing| &nearing.node)
    }

    pub fn fraction(&self) -> f32 {
        self.fraction
    }

    pub fn depth(&self) -> f32 {
        self.path.len() as f32 - 1.0 + self.fraction
    }

    /// Where a trip or a finished zoom ends, for the address bar.
    pub fn destination(&self) -> &[Node] {
        self.trip.as_deref().unwrap_or(&self.path)
    }

    pub fn traveling(&self) -> bool {
        self.trip.is_some()
    }

    pub fn moving(&self) -> bool {
        self.trip.is_some() || self.pending.abs() > 1e-3
    }

    /// Whether the view has been still long enough to fetch details for it.
    pub fn settled(&self, now: f64) -> bool {
        !self.moving() && now - self.last_wheel > IDLE_SECONDS
    }

    /// Octaves between seeing `child` in orbit and seeing it fill the view.
    fn span(world: &dyn World, child: &Node, seat: Seat) -> f32 {
        (world.page(child) / seat.radius).ln().max(0.05)
    }

    /// Where the current node's system is on screen.
    pub fn view(&self, world: &dyn World) -> View {
        let middle = world.stage().center();
        if let Some(nearing) = &self.nearing
            && let Some(seat) = world.seat(self.current(), &nearing.node)
        {
            let zoom = (self.fraction * Self::span(world, &nearing.node, seat)).exp();
            return View { center: middle + nearing.at - seat.offset * zoom, zoom };
        }
        View { center: middle, zoom: self.extra.exp() }
    }

    /// Where the system around the current node is on screen.
    pub fn outer_view(&self, world: &dyn World) -> Option<(Node, View)> {
        let [.., outer, current] = self.path.as_slice() else { return None };
        let seat = world.seat(outer, current)?;
        Some((outer.clone(), self.view(world).parent(seat, world.page(current))))
    }

    /// Starts nearing `node` from wherever the view is, without moving it.
    fn near(&mut self, world: &dyn World, node: &Node) -> bool {
        if self.nearing().is_some_and(|near| near == node) {
            return true;
        }
        let Some(seat) = world.seat(self.current(), node) else { return false };
        let view = self.view(world);
        self.fraction = (view.zoom.ln() / Self::span(world, node, seat)).clamp(0.0, 0.97);
        self.nearing =
            Some(Nearing { node: node.clone(), at: view.center + seat.offset * view.zoom - world.stage().center() });
        self.extra = 0.0;
        true
    }

    /// Zooms by wheel notches around the pointer. Positive zooms in.
    pub fn wheel(&mut self, world: &dyn World, notches: f32, pointer: Pos2, aim: &Aim, now: f64) {
        self.last_wheel = now;
        if now < self.detent_until {
            self.detent_until = (now + DETENT_SECONDS).min(self.arrived_at + LONGEST_DETENT);
            return;
        }
        self.trip = None;
        self.speed = 0.0;
        if self.pending * notches < 0.0 {
            self.pending = 0.0;
        }
        self.pending = (self.pending + notches * NOTCH).clamp(-1.6, 1.6);
        self.hold = pointer - world.stage().center();
        if notches > 0.0
            && let Aim::Body(node) = aim
        {
            self.near(world, node);
        }
    }

    pub fn pan(&mut self, delta: Vec2) {
        if let Some(nearing) = &mut self.nearing {
            nearing.at += delta;
            self.trip = None;
            self.pending = 0.0;
        }
    }

    pub fn fly_to(&mut self, path: Vec<Node>) {
        if !path.is_empty() {
            self.pending = 0.0;
            self.trip = Some(path);
        }
    }

    /// Zooms out to the next whole place.
    pub fn out(&mut self) {
        let mut path = self.destination().to_vec();
        if self.trip.is_some() || (self.nearing.is_none() && self.extra < 0.05) {
            if path.len() < 2 {
                return;
            }
            path.pop();
        }
        self.fly_to(path);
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

    pub fn step(&mut self, world: &dyn World, dt: f32, now: f64) -> Arrival {
        // Something removed while it was being zoomed into.
        if let Some(node) = self.nearing()
            && world.seat(self.current(), node).is_none()
        {
            self.nearing = None;
            self.fraction = 0.0;
        }
        if self.trip.is_some() {
            return self.travel(world, dt, now);
        }
        if self.pending == 0.0 && now - self.last_wheel > IDLE_SECONDS {
            self.pending = self.remainder(world);
            self.hold = self.nearing.as_ref().map_or(Vec2::ZERO, |nearing| nearing.at);
        }
        if self.pending != 0.0 {
            let share = if self.instant { 1.0 } else { 1.0 - (-15.0 * dt).exp() };
            let part = if self.pending.abs() < 0.004 { self.pending } else { self.pending * share };
            self.pending -= part;
            self.zoom(world, part, now);
        }
        if self.moving() { Arrival::Moving } else { Arrival::Settled }
    }

    /// The zoom that completes a movement that nearly reached a place.
    fn remainder(&self, world: &dyn World) -> f32 {
        let Some(nearing) = &self.nearing else {
            return if self.extra > 0.0 && self.extra < 0.08 { -self.extra } else { 0.0 };
        };
        let Some(seat) = world.seat(self.current(), &nearing.node) else { return 0.0 };
        let span = Self::span(world, &nearing.node, seat);
        let (behind, ahead) = (self.fraction * span, (1.0 - self.fraction) * span);
        let snap = SNAP.min(span * 0.3);
        if ahead < snap {
            ahead + 1e-3
        } else if behind < snap {
            -behind - 1e-3
        } else {
            0.0
        }
    }

    fn travel(&mut self, world: &dyn World, dt: f32, now: f64) -> Arrival {
        let Some(trip) = self.trip.clone() else { return Arrival::Settled };
        let shared = trip.iter().zip(&self.path).take_while(|(a, b)| a == b).count();
        let next = trip.get(self.path.len()).filter(|_| shared == self.path.len());
        let left = trip.len() + self.path.len() - 2 * shared;
        // Distance to the next turn or stop, and whether it is inward.
        let (mut distance, inward) = if let Some(next) = next {
            if self.nearing().is_some_and(|near| near != next) && self.fraction > 0.04 {
                // Leave the body that was being neared before the next one.
                (self.behind(world), false)
            } else if let Some(seat) = world.seat(self.current(), next) {
                self.near(world, next);
                ((1.0 - self.fraction) * Self::span(world, next, seat), true)
            } else if world.ready(self.current()) {
                self.trip = None;
                return Arrival::Missing(next.clone());
            } else {
                self.speed = 0.0;
                return Arrival::Moving;
            }
        } else {
            (self.behind(world), false)
        };
        if next.is_none() && shared == self.path.len() && distance < 1e-3 {
            self.trip = None;
            self.speed = 0.0;
            self.nearing = None;
            self.fraction = 0.0;
            return Arrival::Settled;
        }
        if next.is_none() && shared < self.path.len() {
            // On to the outer places without stopping at each.
            distance += 2.2 * (self.path.len() - shared) as f32;
        } else if inward {
            distance += 2.2 * left.saturating_sub(1) as f32;
        }
        let hurry = 1.0 + 0.35 * left.saturating_sub(1).min(4) as f32;
        let wanted = (distance * 4.6).clamp(0.7, 6.2 * hurry) * if inward { 1.0 } else { -1.0 };
        let limit = 26.0 * hurry * dt;
        self.speed += (wanted - self.speed).clamp(-limit * 1.6, limit * 1.6);
        if self.speed * wanted < 0.0 {
            self.speed = 0.0;
        }
        self.hold = self.nearing.as_ref().map_or(Vec2::ZERO, |nearing| nearing.at);
        self.zoom(world, if self.instant { wanted.signum() * 1e3 } else { self.speed * dt }, now);
        Arrival::Moving
    }

    /// Distance back to the current place filling the view.
    fn behind(&self, world: &dyn World) -> f32 {
        let span = self
            .nearing()
            .and_then(|node| world.seat(self.current(), node).map(|seat| Self::span(world, node, seat)))
            .unwrap_or(0.0);
        self.fraction * span + self.extra
    }

    /// Enlarges the picture by `amount` octaves, by at most one place.
    fn zoom(&mut self, world: &dyn World, amount: f32, now: f64) {
        if self.nearing.is_none() {
            if amount > 0.0 || self.extra > 0.0 {
                let limit = world.extra(self.current());
                self.extra = (self.extra + amount).min(limit);
                if self.extra >= limit || self.extra <= 0.0 {
                    self.extra = self.extra.clamp(0.0, limit);
                    self.pause(now);
                }
                return;
            }
            // Step out: the current node becomes a body of the one around it.
            if self.path.len() < 2 {
                self.pending = 0.0;
                return;
            }
            let node = self.path.pop().unwrap_or(Node::Home);
            self.nearing = Some(Nearing { node, at: Vec2::ZERO });
            self.fraction = 1.0;
        }
        let current = self.current().clone();
        let Some(nearing) = &mut self.nearing else { return };
        let Some(seat) = world.seat(&current, &nearing.node) else {
            if world.ready(&current) {
                self.nearing = None;
                self.fraction = 0.0;
            }
            return;
        };
        let next = self.fraction + amount / Self::span(world, &nearing.node, seat);
        if amount > 0.0 {
            if next >= 0.9995 {
                self.path.push(nearing.node.clone());
                self.nearing = None;
                self.fraction = 0.0;
                self.pause(now);
                return;
            }
            // Keep what is under the pointer there, while the body drifts to
            // the middle just in time to fill the view.
            let kept = self.hold + (nearing.at - self.hold) * amount.exp();
            nearing.at = kept * ((1.0 - next) / (1.0 - self.fraction));
        } else {
            if next <= 0.0005 {
                self.nearing = None;
                self.fraction = 0.0;
                self.pause(now);
                return;
            }
            // Return to its orbit just in time for the orbits to fit.
            nearing.at = seat.offset + (nearing.at - seat.offset) * (next / self.fraction);
        }
        self.fraction = next;
    }

    /// Stops the wheel at a place. Trips pass through.
    fn pause(&mut self, now: f64) {
        if self.trip.is_none() {
            self.pending = 0.0;
            self.detent_until = now + DETENT_SECONDS;
            self.arrived_at = now;
        }
    }

    /// Steps back when a node on the path no longer exists.
    pub fn retreat_from(&mut self, missing: &Node) {
        if let Some(index) = self.path.iter().position(|node| node == missing) {
            let keep = index.max(1);
            // Its orbit is gone too, so there is nothing to zoom out of.
            self.path.truncate(keep);
            self.nearing = None;
            self.fraction = 0.0;
            self.extra = 0.0;
            self.trip = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    /// Six bodies around every node, three levels of different sizes.
    struct TestWorld {
        ready: bool,
    }

    const STAGE: Rect = Rect { min: pos2(0.0, 40.0), max: pos2(1400.0, 780.0) };
    const PAGE: f32 = 220.0;

    fn node(name: &str) -> Node {
        Node::Game(name.to_owned())
    }

    impl World for TestWorld {
        fn stage(&self) -> Rect {
            STAGE
        }
        fn seat(&self, _: &Node, child: &Node) -> Option<Seat> {
            let Node::Game(name) = child else { return None };
            let number: f32 = name.strip_prefix('g')?.parse().ok()?;
            let angle = number * 1.05;
            self.ready
                .then(|| Seat { offset: vec2(500.0 * angle.cos(), 300.0 * angle.sin()), radius: 34.0 - number * 2.0 })
        }
        fn page(&self, _: &Node) -> f32 {
            PAGE
        }
        fn extra(&self, node: &Node) -> f32 {
            if *node == Node::Home { 0.0 } else { 0.4 }
        }
        fn ready(&self, _: &Node) -> bool {
            self.ready
        }
    }

    const WORLD: TestWorld = TestWorld { ready: true };

    fn body(camera: &Camera, name: &str) -> (Pos2, f32) {
        let seat = WORLD.seat(&Node::Home, &node(name)).unwrap();
        let view = camera.view(&WORLD).child(seat, PAGE);
        (view.center, view.zoom * PAGE)
    }

    fn run(camera: &mut Camera, seconds: f32, now: &mut f64) -> Arrival {
        let mut arrival = Arrival::Moving;
        for _ in 0..(seconds * 60.0) as usize {
            *now += 1.0 / 60.0;
            arrival = camera.step(&WORLD, 1.0 / 60.0, *now);
        }
        arrival
    }

    fn aim(name: &str) -> Aim {
        Aim::Body(node(name))
    }

    #[test]
    fn scrolling_grows_the_body_under_the_pointer_until_it_fills_the_view() {
        let mut camera = Camera::new(vec![Node::Home]);
        let mut now = 1.0;
        let mut last = body(&camera, "g2");
        for _ in 0..60 {
            let at = body(&camera, "g2").0;
            camera.wheel(&WORLD, 1.0, at, &aim("g2"), now);
            for _ in 0..3 {
                now += 1.0 / 60.0;
                camera.step(&WORLD, 1.0 / 60.0, now);
            }
            if camera.path().len() == 2 {
                break;
            }
            let next = body(&camera, "g2");
            assert!(next.1 >= last.1 && (next.0 - last.0).length() < 60.0, "{last:?} to {next:?}");
            last = next;
        }
        assert_eq!(camera.path(), [Node::Home, node("g2")]);
        assert!((last.0 - STAGE.center()).length() < 40.0 && last.1 > PAGE * 0.8, "{last:?}");
        // The rest of the same flick must not run on into the next level.
        for _ in 0..8 {
            now += 0.05;
            camera.wheel(&WORLD, 1.0, STAGE.center(), &aim("g1"), now);
            camera.step(&WORLD, 0.05, now);
        }
        assert_eq!((camera.path().len(), camera.fraction()), (2, 0.0));
    }

    #[test]
    fn stepping_between_places_never_cuts() {
        // Filling the view and orbiting the outer node are the same picture.
        let inside = Camera::new(vec![Node::Home, node("g3")]);
        let (outer, view) = inside.outer_view(&WORLD).unwrap();
        assert_eq!(outer, Node::Home);
        let mut leaving = Camera::new(vec![Node::Home, node("g3")]);
        leaving.zoom(&WORLD, -1e-4, 0.0);
        assert_eq!(leaving.path(), [Node::Home]);
        let after = leaving.view(&WORLD);
        assert!((view.center - after.center).length() < 1.0 && (view.zoom / after.zoom - 1.0).abs() < 0.001);
    }

    #[test]
    fn zooming_out_returns_every_body_to_its_orbit() {
        let mut camera = Camera::new(vec![Node::Home, node("g1"), node("g4")]);
        let mut now = 1.0;
        for _ in 0..80 {
            camera.wheel(&WORLD, -1.0, pos2(100.0, 100.0), &Aim::Here, now);
            now += 0.05;
            camera.step(&WORLD, 0.05, now);
        }
        assert_eq!(camera.path(), [Node::Home]);
        assert_eq!(camera.view(&WORLD), View { center: STAGE.center(), zoom: 1.0 });
    }

    #[test]
    fn changing_the_aim_mid_zoom_keeps_the_picture() {
        let mut camera = Camera::new(vec![Node::Home]);
        camera.wheel(&WORLD, 5.0, body(&camera, "g1").0, &aim("g1"), 1.0);
        let mut now = 1.0;
        run(&mut camera, 0.2, &mut now);
        assert!(camera.fraction() > 0.2, "{}", camera.fraction());
        let before = body(&camera, "g1");
        camera.near(&WORLD, &node("g4"));
        let after = body(&camera, "g1");
        assert!((before.0 - after.0).length() < 0.5 && (before.1 - after.1).abs() < 0.1, "{before:?} {after:?}");
    }

    #[test]
    fn the_page_itself_grows_a_little_further_and_then_stops() {
        let mut camera = Camera::new(vec![Node::Home, node("g1")]);
        let mut now = 1.0;
        for _ in 0..30 {
            camera.wheel(&WORLD, 1.0, STAGE.center(), &Aim::Here, now);
            now += 0.05;
            camera.step(&WORLD, 0.05, now);
        }
        assert!((camera.view(&WORLD).zoom.ln() - 0.4).abs() < 1e-3);
        // From there a body can still be neared without a jump.
        let before = camera.view(&WORLD);
        camera.near(&WORLD, &node("g3"));
        let after = camera.view(&WORLD);
        assert!((before.center - after.center).length() < 0.5 && (before.zoom - after.zoom).abs() < 0.01);
    }

    #[test]
    fn trips_go_through_the_shared_ancestor() {
        let mut camera = Camera::new(vec![Node::Home, node("g1"), node("g2")]);
        camera.fly_to(vec![Node::Home, node("g3")]);
        let (mut now, mut shortest) = (0.0, 3);
        while camera.step(&WORLD, 1.0 / 60.0, now) != Arrival::Settled {
            now += 1.0 / 60.0;
            shortest = shortest.min(camera.path().len());
            assert!(now < 4.0, "the trip takes too long");
        }
        assert_eq!(camera.path(), [Node::Home, node("g3")]);
        assert_eq!(shortest, 1);
        assert!(now > 0.6, "too fast to follow: {now}");
    }

    #[test]
    fn trips_wait_for_data_and_report_missing_stops() {
        let mut camera = Camera::new(vec![Node::Home]);
        camera.fly_to(vec![Node::Home, node("gone")]);
        let waiting = TestWorld { ready: false };
        for _ in 0..30 {
            assert_eq!(camera.step(&waiting, 0.05, 1.0), Arrival::Moving);
        }
        assert_eq!(camera.step(&WORLD, 0.05, 1.0), Arrival::Missing(node("gone")));
        assert_eq!(camera.step(&WORLD, 0.05, 2.0), Arrival::Settled);
    }

    #[test]
    fn reduced_motion_arrives_without_animation() {
        let mut camera = Camera::new(vec![Node::Home, node("g1")]);
        camera.instant = true;
        camera.fly_to(vec![Node::Home, node("g2"), node("g3")]);
        let mut now = 0.0;
        assert_eq!(run(&mut camera, 0.15, &mut now), Arrival::Settled);
        assert_eq!(camera.path(), [Node::Home, node("g2"), node("g3")]);
    }

    #[test]
    fn details_wait_until_the_view_is_still() {
        let mut camera = Camera::new(vec![Node::Home]);
        camera.wheel(&WORLD, 3.0, STAGE.center(), &aim("g1"), 10.0);
        assert!(!camera.settled(10.1));
        let mut now = 10.0;
        run(&mut camera, 3.0, &mut now);
        assert!(camera.settled(now));
        assert!(camera.fraction() > 0.0, "a zoom may rest anywhere");
    }

    #[test]
    fn dragging_moves_a_half_zoomed_view() {
        let mut camera = Camera::new(vec![Node::Home]);
        camera.wheel(&WORLD, 4.0, STAGE.center(), &aim("g1"), 1.0);
        let mut now = 1.0;
        run(&mut camera, 1.0, &mut now);
        let before = body(&camera, "g1").0;
        camera.pan(vec2(30.0, -12.0));
        assert!((body(&camera, "g1").0 - before - vec2(30.0, -12.0)).length() < 0.1);
    }

    #[test]
    fn escape_returns_one_place_at_a_time() {
        let mut camera = Camera::new(vec![Node::Home, node("g1"), node("g2")]);
        camera.instant = true;
        let mut now = 0.0;
        for expected in [2, 1, 1] {
            camera.out();
            run(&mut camera, 0.2, &mut now);
            assert_eq!(camera.path().len(), expected);
        }
    }
}
