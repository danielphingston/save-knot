//! Puts the universe together: input, camera, data and one frame of drawing.

use std::collections::HashMap;
use std::rc::Rc;

use egui::{Id, Key as Press, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};

use crate::camera::{Aim, Arrival, Camera, Seat, View, World};
use crate::command::Command;
use crate::describe::{self, Act, Dialog, Filter};
use crate::forms::{self, Ask, Drafts, Extra};
use crate::platform::Platform;
use crate::store::{Key, Link, Outcome, Store};
use crate::systems::{System, Systems, page_radius};
use crate::theme::{self, Accent};
use crate::tree::{self, Node, Place, parse_route, route};

pub const TOP: f32 = 46.0;
pub const BOTTOM: f32 = 30.0;
const ACCENT_KEY: &str = "saveknot.accent";
const SPIN_KEY: &str = "saveknot.spin";
/// Orbits come to rest when nobody has touched anything for this long.
const REST_AFTER: f64 = 90.0;
/// A wheel gesture keeps its target for this long between notches.
const GESTURE: f64 = 0.3;

pub struct Toast {
    pub text: String,
    pub bad: bool,
    pub until: f64,
}

/// A body as it was drawn last, for the pointer.
#[derive(Clone, Debug)]
pub struct Hit {
    pub node: Node,
    pub center: Pos2,
    pub radius: f32,
    /// Orbits the body being zoomed into, not the current place.
    pub inner: bool,
}

/// Contents longer than the page they are on.
#[derive(Clone, Copy, Debug)]
pub struct Overflow {
    pub area: Rect,
    pub above: bool,
    pub below: bool,
}

/// The systems on the camera's path at one moment.
pub struct Sky {
    pub stage: Rect,
    pub now: f64,
    systems: HashMap<Node, (Rc<System>, f64)>,
    waiting: Vec<Node>,
}

impl Sky {
    pub fn system(&self, node: &Node) -> Option<(&System, f64)> {
        self.systems.get(node).map(|(system, spin)| (&**system, *spin))
    }
}

impl World for Sky {
    fn stage(&self) -> Rect {
        self.stage
    }
    fn seat(&self, parent: &Node, child: &Node) -> Option<Seat> {
        let (system, spin) = self.system(parent)?;
        system.position(child).map(|index| system.seat(index, spin, self.now))
    }
    fn page(&self, node: &Node) -> f32 {
        page_radius(node, self.stage.size())
    }
    fn extra(&self, node: &Node) -> f32 {
        if *node == Node::Home || !node.has_orbits() {
            return 0.0;
        }
        (self.stage.height().min(self.stage.width() * 1.7) * 0.465 / self.page(node)).ln().max(0.0)
    }
    fn ready(&self, node: &Node) -> bool {
        !self.waiting.contains(node)
    }
}

pub struct App {
    pub store: Store,
    pub camera: Camera,
    pub(crate) systems: Systems,
    pub(crate) accent: Accent,
    pub(crate) spinning: bool,
    pub(crate) drafts: Drafts,
    pub(crate) dialog: Option<(Dialog, Extra)>,
    pub(crate) toasts: Vec<Toast>,
    pub(crate) hits: Vec<Hit>,
    /// The disc of the place that fills the view.
    pub(crate) here: Option<(Pos2, f32)>,
    /// How far each body has swelled under the pointer.
    pub(crate) swell: HashMap<Node, f32>,
    pub(crate) selected: Option<Node>,
    pub(crate) hovered: Option<Node>,
    pub(crate) overflow: Option<Overflow>,
    pointer: Option<Pos2>,
    aim: Option<(Aim, f64)>,
    scrolled_at: f64,
    touched_at: f64,
    shown: Option<Vec<Node>>,
    checked_revision: u64,
    pub(crate) focus_search: bool,
    ready: bool,
    pub(crate) asks: Vec<Ask>,
}

impl App {
    pub fn new(ctx: &egui::Context, address: &str, platform: &dyn Platform) -> Self {
        let accent = platform.recall(ACCENT_KEY).and_then(|value| Accent::parse(&value)).unwrap_or_default();
        theme::install_fonts(ctx);
        theme::apply(ctx, accent);
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        // Every address is reached by zooming in from the outside.
        let target = parse_route(address);
        let mut camera = Camera::new(tree::home());
        if target.len() > 1 {
            camera.fly_to(target);
        }
        Self {
            store: Store::default(),
            camera,
            systems: Systems::default(),
            accent,
            spinning: platform.recall(SPIN_KEY).as_deref() != Some("off"),
            drafts: Drafts::default(),
            dialog: None,
            toasts: Vec::new(),
            hits: Vec::new(),
            here: None,
            swell: HashMap::new(),
            selected: None,
            hovered: None,
            overflow: None,
            pointer: None,
            aim: None,
            scrolled_at: f64::NEG_INFINITY,
            touched_at: 0.0,
            shown: None,
            checked_revision: u64::MAX,
            focus_search: false,
            ready: false,
            asks: Vec::new(),
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, platform: &mut dyn Platform) {
        let ctx = ui.ctx().clone();
        let (now, dt) = ctx.input(|input| (input.time, input.stable_dt.min(0.05)));
        let window = ui.max_rect();
        let stage = Rect::from_min_max(
            window.min + vec2(0.0, TOP.min(window.height() * 0.2)),
            window.max - vec2(0.0, BOTTOM.min(window.height() * 0.1)),
        );
        self.camera.instant = platform.reduced_motion();
        self.systems.instant = self.camera.instant;
        self.systems.clock = platform.clock().now_ms();
        if let Some(address) = platform.navigated() {
            let path = parse_route(&address);
            if route(self.camera.destination()) != route(&path) {
                self.camera.fly_to(path);
            }
        }
        if let Some(file) = platform.picked()
            && let Some((dialog, _)) = &mut self.dialog
        {
            dialog.picture_picked(file);
        }

        let sky = self.sky(stage, now);
        // The orbits are behind every button, so they are registered first.
        let canvas = ui.interact(window, Id::unique("canvas"), Sense::click_and_drag());
        if self.dialog.is_none() {
            self.input(&ctx, &canvas, &sky, now);
        }
        self.extend_trip();
        let before = self.camera.path().to_vec();
        let arrival = self.camera.step(&sky, dt, now);
        if self.camera.path() != before {
            self.selected = None;
            self.aim = None;
            self.overflow = None;
        }
        if let Arrival::Missing(_) = arrival {
            self.toast("That is no longer here.", true, now, platform);
        }

        for key in [Key::Status, Key::Games, Key::Ignored] {
            self.store.want(key, true);
        }
        self.turn(&ctx, dt, now);
        let sky = self.sky(stage, now);
        ui.painter().rect_filled(window, 0.0, theme::BACKGROUND);
        self.universe(ui, &sky, window, dt, platform);
        self.top_bar(ui, Rect::from_min_max(window.min, pos2(window.max.x, stage.min.y)), platform);
        self.bottom_bar(ui, Rect::from_min_max(pos2(window.min.x, stage.max.y), window.max), now);
        self.show_dialog(&ctx);
        self.show_toasts(&ctx, stage, now);

        for ask in std::mem::take(&mut self.asks) {
            self.answer(&ctx, ask, now, platform);
        }
        let settled = self.camera.settled(now);
        for outcome in self.store.update(now, settled, &ctx, platform) {
            self.finished(outcome, now, platform);
        }
        self.leave_missing_places(stage, now);
        self.systems.forget(now);
        self.show_address(platform);
        self.schedule(&ctx, &sky, settled, now);
    }

    fn sky(&mut self, stage: Rect, now: f64) -> Sky {
        let nodes: Vec<Node> = self.camera.path().iter().chain(self.camera.nearing()).cloned().collect();
        let mut systems = HashMap::new();
        let mut waiting = Vec::new();
        for node in nodes {
            let known = describe::children_key(&node).is_none_or(|key| {
                self.store.loaded(&key) || self.store.failure(&key).is_some_and(|failure| failure.status >= 400)
            });
            if !known {
                waiting.push(node.clone());
            }
            let system = self.systems.get(&self.store, &node, stage.size(), now);
            let spin = self.systems.spin(&node);
            systems.insert(node, (system, spin));
        }
        Sky { stage, now, systems, waiting }
    }

    /// Keeps the orbits turning, except where that would be in the way.
    fn turn(&mut self, ctx: &egui::Context, dt: f32, now: f64) {
        let dragging = ctx.input(|input| input.pointer.is_decidedly_dragging());
        let awake = self.spinning && !self.systems.instant && now - self.touched_at < REST_AFTER;
        // Holding still makes a small body easy to hit.
        let holding = self.hovered.is_some() || self.selected.is_some() || dragging || self.dialog.is_some();
        let current = self.camera.current().clone();
        let nearing = self.camera.nearing().cloned();
        let near = nearing.is_some();
        self.systems.turn(&current, if awake && !holding && !near { 1.0 } else { 0.0 }, dt);
        if let Some(nearing) = nearing {
            self.systems.turn(&nearing, if awake && !holding { 1.0 } else { 0.0 }, dt);
        }
    }

    fn input(&mut self, ctx: &egui::Context, canvas: &egui::Response, sky: &Sky, now: f64) {
        let position = ctx.pointer_hover_pos().filter(|at| sky.stage.contains(*at));
        if ctx.input(|input| !input.events.is_empty()) {
            self.touched_at = now;
        }
        if position != self.pointer {
            if position.is_some() && self.pointer.is_some() {
                self.selected = None;
            }
            self.pointer = position;
        }
        let over = position.filter(|_| canvas.hovered());
        self.hovered = over.and_then(|at| self.hit(at)).map(|hit| hit.node.clone());

        let anchor = position.unwrap_or_else(|| sky.stage.center());
        let mut notches = ctx.input(|input| {
            let turned = input.events.iter().map(|event| match event {
                egui::Event::MouseWheel { unit, delta, modifiers, .. } if !modifiers.command && !modifiers.ctrl => {
                    match unit {
                        egui::MouseWheelUnit::Point => delta.y / 100.0,
                        egui::MouseWheelUnit::Line => delta.y / 3.0,
                        egui::MouseWheelUnit::Page => delta.y * 3.0,
                    }
                }
                _ => 0.0,
            });
            turned.sum::<f32>()
        });
        // A page longer than the view scrolls first, and zooms from its ends.
        let scrolls = |overflow: Overflow| {
            position.is_some_and(|at| overflow.area.contains(at))
                && ((notches > 0.0 && overflow.above) || (notches < 0.0 && overflow.below))
        };
        if notches != 0.0 && (self.overflow.is_some_and(scrolls) || now - self.scrolled_at < GESTURE) {
            self.scrolled_at = now;
            notches = 0.0;
        }
        // Pinching, and scrolling with Ctrl held, zoom from anywhere.
        notches += ctx.input(egui::InputState::zoom_delta).max(0.01).ln() * 5.3;
        let inside = ctx.pointer_hover_pos().is_none_or(|at| sky.stage.contains(at));
        if notches.abs() > 1e-4 && inside {
            let aim = self.aim(anchor, now);
            self.camera.wheel(sky, notches, anchor, &aim, now);
        }
        if canvas.dragged() {
            self.drag(sky, canvas.interact_pointer_pos().unwrap_or(anchor), canvas.drag_delta(), ctx);
        }
        if canvas.clicked()
            && let Some(hit) = canvas.interact_pointer_pos().and_then(|at| self.hit(at)).cloned()
        {
            self.open(hit.node, hit.inner);
        }
        if ctx.text_edit_focused() {
            return;
        }
        self.keys(ctx, sky, now);
    }

    /// The smallest body under a point, with some room around tiny ones.
    fn hit(&self, at: Pos2) -> Option<&Hit> {
        let covers = |hit: &&Hit| hit.center.distance(at) <= (hit.radius + 3.0).max(11.0);
        self.hits.iter().filter(covers).min_by(|a, b| {
            let distance = |hit: &Hit| hit.center.distance(at) + hit.radius;
            distance(a).total_cmp(&distance(b))
        })
    }

    /// What turning the wheel at a point is about.
    fn aim(&mut self, at: Pos2, now: f64) -> Aim {
        if let Some((aim, since)) = &mut self.aim
            && now - *since < GESTURE
        {
            *since = now;
            return aim.clone();
        }
        let nearing = self.camera.nearing().cloned();
        let aim = match (self.hit(at), &nearing) {
            (Some(hit), _) if !hit.inner => Aim::Body(hit.node.clone()),
            (_, Some(nearing)) if self.camera.fraction() > 0.3 => Aim::Body(nearing.clone()),
            _ if self.here.is_some_and(|(center, radius)| center.distance(at) < radius) => Aim::Here,
            // Beside the bodies, go for the nearest one.
            _ => {
                let distance = |hit: &Hit| hit.center.distance(at) - hit.radius;
                let nearest = self
                    .hits
                    .iter()
                    .filter(|hit| !hit.inner)
                    .min_by(|a, b| distance(a).total_cmp(&distance(b)))
                    .map(|hit| hit.node.clone());
                nearest.or(nearing).map_or(Aim::Here, Aim::Body)
            }
        };
        self.aim = Some((aim.clone(), now));
        aim
    }

    /// Turns the orbits by hand, or moves the view while between places.
    fn drag(&mut self, sky: &Sky, at: Pos2, delta: Vec2, ctx: &egui::Context) {
        if self.camera.nearing().is_some() {
            self.camera.pan(delta);
            return;
        }
        let node = self.camera.current().clone();
        let Some((system, _)) = sky.system(&node) else { return };
        let View { center, zoom } = self.camera.view(sky);
        let distance = |ring: &crate::orbit::Ring| {
            let reached = (at - center) / (ring.path.axes * zoom);
            (reached.length() - 1.0).abs()
        };
        let Some(ring) = system.rings.iter().min_by(|a, b| distance(a).total_cmp(&distance(b))) else { return };
        let angle = |at: Pos2| {
            let reached = (at - center) / ring.path.axes;
            reached.y.atan2(reached.x)
        };
        use std::f32::consts::{PI, TAU};
        let turned = (angle(at) - angle(at - delta) + PI).rem_euclid(TAU) - PI;
        let seconds = turned / TAU / ring.pace;
        let dt = ctx.input(|input| input.stable_dt).clamp(0.004, 0.05);
        self.systems.push(&node, seconds, (seconds / dt).clamp(-90.0, 90.0));
    }

    fn keys(&mut self, ctx: &egui::Context, sky: &Sky, now: f64) {
        let pressed = |key| ctx.input(|input| input.key_pressed(key) && !input.modifiers.any());
        let command_k = ctx.input(|input| input.modifiers.command && input.key_pressed(Press::K));
        // A focused button keeps Enter, and Tab moves between buttons.
        let on_button = ctx.memory(|memory| memory.focused().is_some());
        for (key, direction) in [
            (Press::ArrowLeft, vec2(-1.0, 0.0)),
            (Press::ArrowRight, vec2(1.0, 0.0)),
            (Press::ArrowUp, vec2(0.0, -1.0)),
            (Press::ArrowDown, vec2(0.0, 1.0)),
        ] {
            if pressed(key) {
                ctx.memory_mut(|memory| memory.stop_text_input());
                self.selected = self.neighbor(direction, sky);
            }
        }
        for (key, step) in [(Press::PageUp, -1), (Press::PageDown, 1)] {
            if pressed(key) {
                self.go_beside(step, sky);
            }
        }
        if pressed(Press::Enter)
            && !on_button
            && let Some(node) = self.selected.clone()
        {
            self.open(node, false);
        }
        if pressed(Press::Escape) || pressed(Press::Backspace) {
            self.camera.out();
        }
        let grow = ctx.input(|input| input.key_pressed(Press::Plus) || input.key_pressed(Press::Equals));
        if grow || pressed(Press::Minus) {
            let chosen = self.selected.clone().and_then(|node| {
                let hit = self.hits.iter().find(|hit| hit.node == node)?;
                Some((hit.center, Aim::Body(node)))
            });
            let (at, aim) = chosen.unwrap_or_else(|| {
                let at = self.pointer.unwrap_or_else(|| sky.stage.center());
                (at, self.aim(at, now))
            });
            self.camera.wheel(sky, if grow { 1.5 } else { -1.5 }, at, &aim, now);
        }
        if pressed(Press::Space) && !on_button {
            self.asks.push(Ask::Act(Act::Spin(!self.spinning)));
        }
        if pressed(Press::S) {
            self.systems.sort = self.systems.sort.next();
        }
        if pressed(Press::Slash) || command_k {
            self.focus_search = true;
        }
        if ctx.input(|input| input.key_pressed(Press::Questionmark)) {
            self.dialog = Some((Dialog::Keys, Extra::default()));
        }
    }

    /// The nearest body in a direction, preferring ones straight ahead.
    fn neighbor(&self, direction: Vec2, sky: &Sky) -> Option<Node> {
        let node = self.camera.current();
        let (system, spin) = sky.system(node)?;
        let lit = system.lit.min(system.nodes.len());
        let at = |index: usize| system.seat(index, spin, sky.now).offset;
        let from = self.selected.as_ref().and_then(|node| system.position(node));
        let start = from.map_or(Vec2::ZERO, at);
        let distance = |index: usize| {
            let delta = at(index) - start;
            let ahead = delta.dot(direction);
            let aside = (delta - direction * ahead).length();
            (ahead > 2.0).then_some(ahead + aside * 1.8)
        };
        (0..lit)
            .filter(|index| Some(*index) != from)
            .filter_map(|index| distance(index).map(|distance| (distance, index)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or_else(|| self.selected.clone(), |(_, index)| Some(system.nodes[index].clone()))
    }

    /// Goes to the next or previous body on the same orbit.
    fn go_beside(&mut self, step: isize, sky: &Sky) {
        let [outer @ .., current] = self.camera.destination() else { return };
        let Some((system, _)) = outer.last().and_then(|node| sky.system(node)) else { return };
        let Some(index) = system.position(current) else { return };
        let same = |node: &&Node| std::mem::discriminant(*node) == std::mem::discriminant(current);
        let nodes: Vec<&Node> = system.nodes.iter().filter(same).collect();
        let Some(own) = nodes.iter().position(|node| **node == system.nodes[index]) else { return };
        let next = nodes[(own as isize + step).rem_euclid(nodes.len() as isize) as usize].clone();
        let path = [outer, &[next]].concat();
        self.camera.fly_to(path);
    }

    pub(crate) fn open(&mut self, node: Node, inner: bool) {
        if node == Node::OlderEvents {
            let activity = &self.store.activity;
            let command = Command::OlderActivity { offset: activity.events.len(), until: activity.until.clone() };
            self.asks.push(Ask::Act(Act::Run(command)));
            return;
        }
        let mut path = self.camera.path().to_vec();
        if inner {
            path.extend(self.camera.nearing().cloned());
        }
        path.push(node);
        self.camera.fly_to(path);
    }

    /// Adds the folders between a backup and a file someone linked to.
    fn extend_trip(&mut self) {
        let Some(Node::File { game, backup, path }) = self.camera.next_stop().cloned() else { return };
        let inside = match self.camera.current() {
            Node::Folder { path, .. } => path.clone(),
            _ => String::new(),
        };
        let Some(list) = self.store.file_list(&game, &backup) else { return };
        let stops: Vec<Node> = list
            .tree
            .ancestors(&path)
            .into_iter()
            .filter(|folder| folder.len() > inside.len())
            .map(|path| Node::Folder { game: game.clone(), backup: backup.clone(), path })
            .collect();
        if !stops.is_empty() {
            self.camera.insert_stops(stops);
        }
    }

    /// Steps out of anything that was deleted, removed or never existed.
    fn leave_missing_places(&mut self, stage: Rect, now: f64) {
        if self.checked_revision == self.store.revision {
            return;
        }
        self.checked_revision = self.store.revision;
        let path = self.camera.path().to_vec();
        let sky = self.sky(stage, now);
        for pair in path.windows(2) {
            let [outer, inner] = pair else { continue };
            if !sky.ready(outer) {
                break;
            }
            if sky.seat(outer, inner).is_none() {
                self.camera.retreat_from(inner);
                break;
            }
        }
    }

    fn show_address(&mut self, platform: &mut dyn Platform) {
        if self.camera.moving() || self.shown.as_deref() == Some(self.camera.path()) {
            return;
        }
        let path = self.camera.path().to_vec();
        let node = self.camera.current().clone();
        // A linked game's name arrives with the library.
        if !self.ready && !self.store.loaded(&Key::Games) {
            return;
        }
        self.ready = true;
        let title = describe::title(&self.store, platform.clock(), &node);
        platform.show_address(&route(&path), &title);
        let card = describe::card(&self.store, platform.clock(), &node);
        let status = if card.status.is_empty() { String::new() } else { format!(", {}", card.status) };
        platform.announce(&format!("{title}{status}"));
        self.shown = Some(path);
    }

    fn schedule(&self, ctx: &egui::Context, sky: &Sky, settled: bool, now: f64) {
        let waiting = self.store.syncing() && self.store.link == Link::Live;
        let current = self.camera.current();
        let ready = sky.ready(current);
        let gliding = sky.systems.values().any(|(system, _)| system.gliding(now));
        let swelling = self.swell.values().any(|amount| *amount < 1.0);
        let news = self.store.news.last().is_some_and(|(_, at)| now - at < crate::universe::WAVE);
        let turning =
            self.systems.turning(current) || self.camera.nearing().is_some_and(|node| self.systems.turning(node));
        if (self.camera.moving() && ready) || gliding || swelling || news || !settled && ready {
            ctx.request_repaint();
        } else if turning || waiting {
            // Full speed while someone is watching closely, less after that.
            if now - self.touched_at < 6.0 {
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after_secs(1.0 / 32.0);
            }
        }
        if let Some(next) = self.store.next_due(now) {
            ctx.request_repaint_after_secs(next as f32);
        }
        if let Some(next) = self.toasts.iter().map(|toast| toast.until - now).reduce(f64::min) {
            ctx.request_repaint_after_secs(next.max(0.02) as f32);
        }
        // Keeps "3 min ago" true.
        ctx.request_repaint_after_secs(30.0);
    }

    pub(crate) fn toast(&mut self, text: &str, bad: bool, now: f64, platform: &mut dyn Platform) {
        platform.announce(text);
        if self.toasts.len() >= 3 {
            self.toasts.remove(0);
        }
        self.toasts.push(Toast { text: text.to_owned(), bad, until: now + if bad { 9.0 } else { 4.5 } });
    }

    fn answer(&mut self, ctx: &egui::Context, ask: Ask, now: f64, platform: &mut dyn Platform) {
        let act = match ask {
            Ask::PickPicture => return platform.pick_picture(),
            Ask::Act(act) => act,
        };
        let filters = &mut self.systems.filters;
        match act {
            Act::Run(command) => self.store.run(command, platform),
            Act::Go(path) => self.camera.fly_to(path),
            Act::Open(dialog) => self.dialog = Some((dialog, Extra::default())),
            Act::EditGame(id) => {
                if let Some(detail) = self.store.details.get(&id) {
                    self.dialog = Some((forms::edit_game(detail), Extra::default()));
                }
            }
            Act::Filter(filter, choice) => match filter {
                Filter::Watched => filters.watched = choice,
                Filter::Pending => filters.pending = choice,
                Filter::Backups => filters.backups = choice,
            },
            Act::RefreshActivity => self.store.refresh_activity(now),
            Act::Retry => self.store.retry(now),
            Act::Accent(accent) => {
                self.accent = accent;
                theme::apply(ctx, accent);
                platform.remember(ACCENT_KEY, &accent.key());
            }
            Act::Spin(on) => {
                self.spinning = on;
                platform.remember(SPIN_KEY, if on { "on" } else { "off" });
            }
        }
    }

    fn finished(&mut self, outcome: Outcome, now: f64, platform: &mut dyn Platform) {
        let Outcome { command, result } = outcome;
        if let Some((bad, text)) = describe::outcome(&command, &result) {
            self.toast(&text, bad, now, platform);
        }
        let Ok(response) = result else { return };
        self.drafts.saved(&command);
        if self.dialog.as_ref().is_some_and(|(dialog, _)| dialog.closes_after(&command)) {
            self.dialog = None;
        }
        match command {
            Command::PickFolder(target) => {
                let value: serde_json::Value = serde_json::from_slice(&response).unwrap_or_default();
                let Some(path) = value["path"].as_str().filter(|path| !path.is_empty()) else { return };
                if target == crate::command::FolderFor::Backups {
                    self.drafts.folder_picked(path);
                } else if let Some((dialog, _)) = &mut self.dialog {
                    dialog.folder_picked(target, path);
                }
            }
            Command::AddGame { .. } => {
                let game: crate::model::Game = serde_json::from_slice(&response).unwrap_or_default();
                if !game.id.is_empty() {
                    self.camera.fly_to(tree::game(&game.id));
                }
            }
            Command::HideGame { game, .. } => {
                if self.camera.path().contains(&Node::Game(game)) {
                    self.camera.fly_to(tree::home());
                }
            }
            _ => {}
        }
    }

    /// Whether a place is where the camera is or is going.
    pub(crate) fn bound_for(&self, node: &Node) -> bool {
        self.camera.destination().contains(node)
    }

    pub(crate) fn go_to(&mut self, place: Place) {
        self.camera.fly_to(tree::place(place));
    }
}
