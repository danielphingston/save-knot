//! Puts the canvas together: input, camera, data and drawing for one frame.

use egui::{Align2, Id, Key as Press, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};

use crate::camera::{Arrival, Camera, Projection, Scene, smoothstep};
use crate::command::Command;
use crate::describe::{self, Act, Button, Card, Dialog, Filter, Row, Weight};
use crate::field::{CARD_PAD, FieldScene, Fields, Parts, fitted, parts};
use crate::forms::{self, Ask, Drafts, Extra};
use crate::layout::View;
use crate::lens;
use crate::library::{Choice, Filters};
use crate::paint;
use crate::platform::Platform;
use crate::store::{Key, Link, Outcome, Store};
use crate::theme::{self, Accent, Tone, body, bold, mix, mono};
use crate::tree::{Field, Node, Place, library, parse_route, route};

const TOP: f32 = 46.0;
const BOTTOM: f32 = 28.0;
const ACCENT_KEY: &str = "saveknot.accent";
const VIEW_KEY: &str = "saveknot.view";
/// The lens only opens while cards are still small.
const LENS_LIMIT: f32 = 0.3;
/// Fields with more cards than this let them overlap beside the lens.
const SETTLE_LIMIT: usize = 150;

struct Toast {
    text: String,
    bad: bool,
    until: f64,
}

/// A card being opened or closed in place by the pointer or the arrow keys.
struct Lens {
    node: Node,
    amount: f32,
}

/// How a node is being shown.
#[derive(Clone, Copy)]
struct Look {
    /// 0 is a card, 1 is a page.
    open: f32,
    opacity: f32,
    /// Whether its buttons work.
    live: bool,
    focus: f32,
}

pub struct App {
    pub store: Store,
    pub camera: Camera,
    fields: Fields,
    filters: Filters,
    accent: Accent,
    drafts: Drafts,
    dialog: Option<(Dialog, Extra)>,
    toasts: Vec<Toast>,
    /// Cards of the current field as drawn last, for hit tests.
    hits: Vec<(Node, Rect)>,
    lens: Vec<Lens>,
    selected: Option<Node>,
    pointer: Option<Pos2>,
    /// A details column that is longer than the window and scrolls.
    scrolling: Option<Rect>,
    shown: Option<Vec<Node>>,
    checked_revision: u64,
    focus_search: bool,
    ready: bool,
    asks: Vec<Ask>,
}

impl App {
    pub fn new(ctx: &egui::Context, address: &str, platform: &dyn Platform) -> Self {
        let accent = platform.recall(ACCENT_KEY).and_then(|value| Accent::parse(&value)).unwrap_or_default();
        theme::install_fonts(ctx);
        theme::apply(ctx, accent);
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        let mut fields = Fields::default();
        if let Some(view) = platform.recall(VIEW_KEY).and_then(|value| View::parse(&value)) {
            fields.views.insert(Field::Library, view);
        }
        // Deep addresses are reached by zooming from the library, so every
        // level on the way is there when zooming back out.
        let target = parse_route(address);
        let start: Vec<Node> = target.iter().take(2).cloned().collect();
        let mut camera = Camera::new(start);
        if target.len() > 2 {
            camera.fly_to(target);
        }
        Self {
            store: Store::default(),
            camera,
            fields,
            filters: Filters::default(),
            accent,
            drafts: Drafts::default(),
            dialog: None,
            toasts: Vec::new(),
            hits: Vec::new(),
            lens: Vec::new(),
            selected: None,
            pointer: None,
            scrolling: None,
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
        self.fields.instant = self.camera.instant;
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

        let mut scene = self.scene(stage, now, platform);
        // The field is behind every button, so it is registered first.
        let canvas = ui.interact(stage, Id::unique("canvas"), Sense::click_and_drag());
        if self.dialog.is_none() {
            self.input(&ctx, &canvas, &scene, now);
        }
        self.extend_trip();
        let before = self.camera.path().to_vec();
        let arrival = self.camera.step(&scene, dt, now);
        if self.camera.path() != before {
            self.lens.clear();
            self.selected = None;
            self.scrolling = None;
            scene = self.scene(stage, now, platform);
            self.camera.enter_scene(&scene);
        }
        if let Arrival::Missing(_) = arrival {
            self.toast("That is no longer here.", true, now, platform);
        }

        for key in [Key::Status, Key::Games, Key::Ignored] {
            self.store.want(key, true);
        }
        ui.painter().rect_filled(window, 0.0, theme::BACKGROUND);
        paint::grid(&ui.painter().with_clip_rect(stage), stage, before.len() as f32 + self.camera.fraction());
        self.draw(ui, &scene, dt, now, platform);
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
        self.leave_missing_places(stage, now, platform);
        self.show_address(platform);
        self.schedule(&ctx, &scene, settled, now);
    }

    /// The field the camera is in, with its cards where they are right now.
    fn scene(&mut self, stage: Rect, now: f64, platform: &dyn Platform) -> FieldScene {
        let node = self.camera.current().clone();
        let region = parts(&node, stage, stage, 1.0).region;
        let cards = self.fields.cards(&self.store, platform.clock(), &node, region.size(), now);
        let ready = describe::children_key(&node).is_none_or(|key| {
            self.store.loaded(&key) || self.store.failure(&key).is_some_and(|failure| failure.status >= 400)
        });
        FieldScene { stage, region, placed: cards.placed(now), cards, ready }
    }

    fn input(&mut self, ctx: &egui::Context, canvas: &egui::Response, scene: &FieldScene, now: f64) {
        let position = ctx.pointer_hover_pos().filter(|_| canvas.hovered() || canvas.contains_pointer());
        if position != self.pointer {
            if position.is_some() && self.pointer.is_some() {
                self.selected = None;
            }
            self.pointer = position;
        }
        let anchor = position.unwrap_or_else(|| scene.stage.center());
        let hovered = position
            .and_then(|at| self.hit(at))
            .and_then(|node| scene.children().iter().position(|child| *child == node));

        let over_column =
            ctx.pointer_hover_pos().is_some_and(|at| self.scrolling.is_some_and(|area| area.contains(at)));
        let mut notches = ctx.input(|input| {
            input
                .events
                .iter()
                .map(|event| match event {
                    egui::Event::MouseWheel { unit, delta, modifiers, .. } if !modifiers.command && !modifiers.ctrl => {
                        if over_column {
                            return 0.0;
                        }
                        match unit {
                            egui::MouseWheelUnit::Point => delta.y / 100.0,
                            egui::MouseWheelUnit::Line => delta.y / 3.0,
                            egui::MouseWheelUnit::Page => delta.y * 3.0,
                        }
                    }
                    _ => 0.0,
                })
                .sum::<f32>()
        });
        // Pinching, and scrolling with Ctrl held, zoom from anywhere.
        notches += ctx.input(egui::InputState::zoom_delta).max(0.01).ln() * 6.0;
        let inside = ctx.pointer_hover_pos().is_none_or(|at| scene.stage.contains(at));
        if notches.abs() > 1e-4 && inside {
            self.camera.wheel(scene, notches, anchor, hovered, now);
        }
        if canvas.dragged() {
            self.camera.pan(scene, canvas.drag_delta());
        }
        if canvas.clicked()
            && let Some(node) = canvas.interact_pointer_pos().and_then(|at| self.hit(at))
        {
            self.open(node);
        }
        if ctx.text_edit_focused() {
            return;
        }
        self.keys(ctx, scene, now);
    }

    fn keys(&mut self, ctx: &egui::Context, scene: &FieldScene, now: f64) {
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
                self.selected = self.neighbor(direction, scene);
            }
        }
        if pressed(Press::Enter)
            && !on_button
            && let Some(node) = self.selected.clone()
        {
            self.open(node);
        }
        if pressed(Press::Escape) || pressed(Press::Backspace) {
            self.camera.out();
        }
        let toward = self.selected.as_ref().and_then(|node| scene.children().iter().position(|child| child == node));
        let at = toward.map_or_else(
            || self.pointer.unwrap_or_else(|| scene.stage.center()),
            |index| self.camera.projection(scene).point(scene.center(index)),
        );
        if ctx.input(|input| input.key_pressed(Press::Plus) || input.key_pressed(Press::Equals)) {
            self.camera.wheel(scene, 1.5, at, toward, now);
        }
        if pressed(Press::Minus) {
            self.camera.wheel(scene, -1.5, at, None, now);
        }
        if pressed(Press::V) {
            self.next_view();
        }
        if pressed(Press::S) {
            self.fields.sort = self.fields.sort.next();
        }
        if pressed(Press::Slash) || command_k {
            self.focus_search = true;
        }
        if ctx.input(|input| input.key_pressed(Press::Questionmark)) {
            self.dialog = Some((Dialog::Keys, Extra::default()));
        }
    }

    fn hit(&self, at: Pos2) -> Option<Node> {
        self.hits.iter().rev().find(|(_, rect)| rect.contains(at)).map(|(node, _)| node.clone())
    }

    /// The nearest card in a direction, preferring ones straight ahead.
    fn neighbor(&self, direction: Vec2, scene: &FieldScene) -> Option<Node> {
        let nodes = scene.children();
        let from = self.selected.as_ref().and_then(|node| nodes.iter().position(|child| child == node));
        let Some(from) = from else {
            return nodes.iter().find(|node| self.matches(scene, node)).cloned();
        };
        let start = scene.center(from);
        let step = scene.slot().max(Vec2::splat(1.0));
        let distance = |index: usize| {
            let delta = (scene.center(index) - start) / step;
            let ahead = delta.dot(direction);
            let aside = (delta - direction * ahead).length();
            (ahead > 0.05).then_some(ahead + aside * 2.0)
        };
        (0..nodes.len())
            .filter(|index| self.matches(scene, &nodes[*index]))
            .filter_map(|index| distance(index).map(|distance| (distance, index)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or_else(|| self.selected.clone(), |(_, index)| Some(nodes[index].clone()))
    }

    fn matches(&self, scene: &FieldScene, node: &Node) -> bool {
        if !self.filters.active() {
            return true;
        }
        let index = scene.children().iter().position(|child| child == node);
        index.and_then(|index| scene.cards.cards.get(index)).is_none_or(|card| self.lit(node, card))
    }

    /// Whether a card passes the search and filters. Others fade back.
    fn lit(&self, node: &Node, card: &Card) -> bool {
        if !self.filters.active() {
            return true;
        }
        match node {
            Node::Game(id) => self.store.game(id).is_none_or(|game| self.filters.matches(game)),
            _ => {
                let query = self.filters.query.trim().to_lowercase();
                query.is_empty()
                    || card.title.to_lowercase().contains(&query)
                    || card.status.to_lowercase().contains(&query)
            }
        }
    }

    fn open(&mut self, node: Node) {
        if node == Node::OlderEvents {
            let activity = &self.store.activity;
            let command = Command::OlderActivity { offset: activity.events.len(), until: activity.until.clone() };
            self.asks.push(Ask::Act(Act::Run(command)));
            return;
        }
        let mut path = self.camera.path().to_vec();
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
    fn leave_missing_places(&mut self, stage: Rect, now: f64, platform: &mut dyn Platform) {
        if self.checked_revision == self.store.revision {
            return;
        }
        self.checked_revision = self.store.revision;
        let path = self.camera.path().to_vec();
        for pair in path.windows(2) {
            let [outer, inner] = pair else { continue };
            let Some(key) = describe::children_key(outer) else { continue };
            if !self.store.loaded(&key) {
                break;
            }
            let size = parts(outer, stage, stage, 1.0).region.size();
            let cards = self.fields.cards(&self.store, platform.clock(), outer, size, now);
            if !cards.contents.nodes.contains(inner) {
                self.camera.retreat_from(inner);
                break;
            }
        }
        let on_path = path;
        self.fields.forget_all_but(|node| on_path.contains(node));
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

    fn schedule(&self, ctx: &egui::Context, scene: &FieldScene, settled: bool, now: f64) {
        let lens = self.lens.iter().any(|lens| lens.amount > 0.0 && lens.amount < 1.0);
        let waiting = self.store.syncing() && self.store.progress.values.is_none() && self.store.link == Link::Live;
        let running = self.camera.moving() && (scene.ready || self.camera.fraction() > 0.0);
        if running || lens || scene.cards.gliding(now) {
            ctx.request_repaint();
        } else if waiting || !settled {
            ctx.request_repaint_after_secs(0.05);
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

    fn next_view(&mut self) {
        let field = self.camera.current().field();
        if field != Field::Leaf {
            let next = self.fields.view(field).next();
            self.fields.views.insert(field, next);
        }
    }

    fn toast(&mut self, text: &str, bad: bool, now: f64, platform: &mut dyn Platform) {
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
                Filter::Watched => self.filters.watched = choice,
                Filter::Pending => self.filters.pending = choice,
                Filter::Backups => self.filters.backups = choice,
            },
            Act::RefreshActivity => self.store.refresh_activity(now),
            Act::Retry => self.store.retry(now),
            Act::Accent(accent) => {
                self.accent = accent;
                theme::apply(ctx, accent);
                platform.remember(ACCENT_KEY, &accent.key());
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
                    let mut path = library();
                    path.push(Node::Game(game.id));
                    self.camera.fly_to(path);
                }
            }
            Command::HideGame { .. } => self.camera.fly_to(library()),
            _ => {}
        }
    }

    // Drawing.

    fn draw(&mut self, ui: &mut Ui, scene: &FieldScene, dt: f32, now: f64, platform: &dyn Platform) {
        let node = self.camera.current().clone();
        let fraction = self.camera.fraction();
        let chrome = 1.0 - smoothstep(0.0, 0.35, fraction);
        let look =
            Look { open: 1.0, opacity: chrome, live: fraction < 0.02 && self.camera.next_stop().is_none(), focus: 0.0 };
        let frame = parts(&node, scene.stage, scene.stage, 1.0);
        if chrome > 0.0 {
            self.page_text(ui, &node, &frame, scene.stage, look, platform);
        }
        if node.field() == Field::Leaf {
            return;
        }
        let projection = self.camera.projection(scene);
        if scene.children().is_empty() {
            self.empty(ui, &node, scene.region, chrome);
            self.hits.clear();
            return;
        }
        self.live_field(ui, &node, scene, &projection, dt, now, platform);
    }

    /// Follows the pointer or the selected card with the lens.
    fn move_lens(&mut self, scene: &FieldScene, dt: f32) {
        let small = self.camera.fraction() < LENS_LIMIT && !self.camera.moving();
        let target = if small {
            self.selected.clone().or_else(|| self.pointer.and_then(|at| self.hit(at)))
        } else {
            // Whatever is open stays open while it grows.
            self.lens.last().map(|lens| lens.node.clone()).filter(|_| self.camera.fraction() > 0.0)
        };
        if let Some(node) = &target {
            if let Some(index) = self.lens.iter().position(|lens| lens.node == *node) {
                let lens = self.lens.remove(index);
                self.lens.push(lens);
            } else {
                self.lens.push(Lens { node: node.clone(), amount: 0.0 });
            }
        }
        let step = if self.camera.instant { 1.0 } else { dt * 6.5 };
        for lens in &mut self.lens {
            let open = target.as_ref() == Some(&lens.node);
            lens.amount = (lens.amount + if open { step } else { -step * 1.4 }).clamp(0.0, 1.0);
        }
        let nodes = scene.children();
        self.lens
            .retain(|lens| (lens.amount > 0.0 || target.as_ref() == Some(&lens.node)) && nodes.contains(&lens.node));
    }

    #[expect(clippy::too_many_arguments, reason = "everything one frame of the field depends on")]
    fn live_field(
        &mut self,
        ui: &mut Ui,
        node: &Node,
        scene: &FieldScene,
        projection: &Projection,
        dt: f32,
        now: f64,
        platform: &dyn Platform,
    ) {
        self.move_lens(scene, dt);
        // Cards that step aside for the lens may use the margins.
        let clip = Rect::from_min_max(projection.clip.min - Vec2::splat(8.0), scene.stage.max).intersect(scene.stage);
        let painter = ui.painter().with_clip_rect(clip);
        let fraction = self.camera.fraction();
        let quiet = 1.0 - smoothstep(0.0, 0.3, fraction);
        self.thread(&painter, node, scene, projection, quiet);
        for (group, at) in &scene.placed.labels {
            if let Some((name, _)) = scene.cards.contents.groups.get(*group) {
                let at = projection.point(*at) - vec2(0.0, 1.0);
                paint::line(
                    &painter,
                    at,
                    Align2::CENTER_BOTTOM,
                    260.0,
                    name,
                    mono(11.0),
                    theme::TEXT_FAINT.gamma_multiply(quiet),
                );
            }
        }

        let growing = self.camera.growing().cloned();
        let base = |index: usize| projection.card(scene.center(index), scene.slot());
        let opened: Vec<(usize, Rect, f32)> = self
            .lens
            .iter()
            .filter_map(|lens| {
                let index = scene.children().iter().position(|child| *child == lens.node)?;
                let card = base(index);
                let eased = smoothstep(0.0, 1.0, lens.amount);
                let open = lens::opened(card, projection.clip.expand(6.0), eased);
                // As the card outgrows its preview, its neighbors return.
                let room = lens::preview_size(card.size(), scene.stage).x - card.width();
                let rest = lens::preview_size(scene.slot(), scene.stage).x - scene.slot().x;
                // Cards that show their details already need no room.
                let push = if rest > 1.0 { eased * (room / rest).clamp(0.0, 1.0) } else { 0.0 };
                Some((index, open, push))
            })
            .collect();

        let mut hits = Vec::with_capacity(scene.children().len());
        let mut last: Option<(usize, Rect)> = None;
        let mut around: Vec<(usize, Rect)> = Vec::new();
        for (index, child) in scene.children().iter().enumerate() {
            if opened.iter().any(|(open, ..)| *open == index) {
                continue;
            }
            let rect = opened.iter().fold(base(index), |rect, (_, open, push)| lens::part(rect, *open, *push));
            if growing.as_ref() == Some(child) {
                last = Some((index, rect));
            } else if rect.intersects(clip) {
                around.push((index, rect));
            }
        }
        if let Some((_, open, push)) = opened.last()
            && *push > 0.0
            && fraction < 0.06
            && around.len() <= SETTLE_LIMIT
        {
            let mut rects: Vec<Rect> = around.iter().map(|(_, rect)| *rect).collect();
            lens::settle(&mut rects, *open, scene.region);
            let strength = 1.0 - smoothstep(0.0, 0.06, fraction);
            around.iter_mut().zip(rects).for_each(|((_, rect), settled)| {
                *rect = rect.translate((settled.center() - rect.center()) * strength);
            });
        }
        for (index, rect) in around {
            let child = &scene.children()[index];
            hits.push((child.clone(), rect));
            let look = Look { open: 0.0, opacity: 1.0, live: false, focus: 0.0 };
            self.card(ui, child, &scene.cards.cards[index], rect, clip, look, scene, now, platform);
        }
        let front = opened
            .iter()
            .map(|(index, rect, push)| (*index, *rect, *push))
            .chain(last.map(|(index, rect)| (index, rect, 0.0)));
        for (index, rect, _) in front {
            let child = &scene.children()[index];
            let grows = growing.as_ref() == Some(child);
            let open = if grows { smoothstep(0.4, 0.8, fraction) } else { 0.0 };
            let focus = self.lens.iter().find(|lens| lens.node == *child).map_or(0.0, |lens| lens.amount) * quiet;
            hits.push((child.clone(), rect));
            self.card(
                ui,
                child,
                &scene.cards.cards[index],
                rect,
                clip,
                Look { open, opacity: 1.0, live: false, focus },
                scene,
                now,
                platform,
            );
        }
        self.hits = hits;
    }

    /// Ties a game's backups together in the order they were made.
    fn thread(&self, painter: &egui::Painter, node: &Node, scene: &FieldScene, projection: &Projection, strength: f32) {
        // Only neighbors in a ring follow each other closely enough to connect.
        let ring = self.fields.view(node.field()) == View::Ring;
        if node.field() != Field::Backups || !ring || strength <= 0.0 || scene.children().len() > 400 {
            return;
        }
        let points = scene.placed.centers.iter().map(|center| projection.point(*center)).collect();
        painter.line(points, Stroke::new(1.0, mix(theme::LINE, self.accent.color(), 0.3).gamma_multiply(strength)));
    }

    #[expect(clippy::too_many_arguments, reason = "everything one card depends on")]
    fn card(
        &mut self,
        ui: &mut Ui,
        node: &Node,
        card: &Card,
        rect: Rect,
        clip: Rect,
        look: Look,
        scene: &FieldScene,
        now: f64,
        platform: &dyn Platform,
    ) {
        let lit = self.lit(node, card);
        let opacity = look.opacity * if lit || look.open > 0.0 { 1.0 } else { 0.16 };
        let mut painter = ui.painter().with_clip_rect(clip);
        painter.multiply_opacity(opacity);
        let tone = card.tone.color(self.accent);
        let quiet_tone = card.tone == Tone::Quiet;
        let (width, height) = (rect.width(), rect.height());
        if width < 46.0 || height < 15.0 {
            painter.rect_filled(rect, 1.5, mix(theme::SURFACE, tone, if quiet_tone { 0.25 } else { 0.5 }));
            return;
        }
        let solid = 1.0 - look.open;
        let fill = mix(theme::SURFACE, theme::RAISED, look.focus).gamma_multiply(solid);
        let edge =
            mix(theme::LINE, theme::LINE_STRONG, look.focus).gamma_multiply(1.0 - smoothstep(0.7, 1.0, look.open));
        painter.rect(rect, 4.0 * solid, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
        let texture = card.cover.as_ref().and_then(|game| {
            let large = width >= 190.0 && height >= 104.0;
            if large && lit {
                self.store.want(Key::Cover(game.clone()), false);
            }
            self.store.covers.get(game).filter(|_| large)
        });
        if let Some(texture) = texture {
            let area = Rect::from_min_max(
                pos2((rect.left() + width * 0.3).max(rect.right() - 460.0), rect.top() + 1.0),
                pos2(rect.right() - 1.0, rect.top() + (height * 0.46).min(width * 0.34)),
            );
            paint::faded_picture(&painter, area, texture, 0.85 * (1.0 - smoothstep(0.75, 1.0, look.open)));
        }
        let tick = Rect::from_min_size(
            rect.min + vec2(0.0, 6.0_f32.min(height * 0.2)),
            vec2(2.0, height - 12.0_f32.min(height * 0.4)),
        );
        painter.rect_filled(tick, 1.0, tone.gamma_multiply(solid * if quiet_tone { 0.6 } else { 1.0 }));
        if look.focus > 0.0 {
            paint::brackets(&painter, rect, self.accent.color(), look.focus);
        }

        if height < 54.0 && look.open <= 0.0 {
            one_line(&painter, rect, card);
            return;
        }
        let frame = parts(node, rect, scene.stage, look.open);
        paint::line(
            &painter,
            frame.title,
            Align2::LEFT_TOP,
            frame.title_width,
            &card.title,
            bold(frame.title_size),
            theme::TEXT,
        );
        let info = 1.0 - smoothstep(0.2, 0.5, look.open);
        let info_bottom = if info > 0.0 {
            small_rows(&painter, rect, frame.title.y + frame.title_size * 1.5, card, tone, info)
        } else {
            rect.top()
        };
        if look.open > 0.45 {
            let look = Look { opacity: opacity * smoothstep(0.45, 0.75, look.open), ..look };
            self.column(ui, node, frame.column.intersect(rect), look, platform);
            self.form(ui, node, frame.region, look);
        }
        self.inner_field(ui, node, frame.region, info_bottom, look, opacity, scene, now, platform);
    }

    /// The cards inside a card, once there is room to tell them apart.
    #[expect(clippy::too_many_arguments, reason = "everything one nested field depends on")]
    fn inner_field(
        &mut self,
        ui: &mut Ui,
        node: &Node,
        region: Rect,
        info_bottom: f32,
        look: Look,
        opacity: f32,
        scene: &FieldScene,
        now: f64,
        platform: &dyn Platform,
    ) {
        if node.field() == Field::Leaf {
            return;
        }
        if look.open > 0.2 || matches!(node, Node::Place(_)) && region.width() > 200.0 {
            for key in describe::needs(node) {
                let heading_here = self.camera.next_stop() == Some(node);
                self.store.want(key, heading_here);
            }
        }
        let top = if look.open > 0.0 { region.top() } else { region.top().max(info_bottom + 8.0) };
        let region = Rect::from_min_max(pos2(region.left(), top), region.max);
        let visible = smoothstep(150.0, 230.0, region.width()) * smoothstep(34.0, 60.0, region.height()) * opacity;
        if visible <= 0.01 {
            return;
        }
        let full = parts(node, scene.stage, scene.stage, 1.0).region.size();
        let cards = self.fields.cards(&self.store, platform.clock(), node, full, now);
        if cards.contents.nodes.is_empty() {
            if look.open > 0.6 {
                self.empty(ui, node, region, visible * smoothstep(0.6, 1.0, look.open));
            }
            return;
        }
        let placed = cards.placed(now);
        let projection = fitted(region, full);
        let clip = region.expand(4.0).intersect(ui.clip_rect());
        for (index, child) in cards.contents.nodes.iter().enumerate() {
            let rect = projection.card(placed.centers[index], placed.slot);
            if rect.intersects(clip) {
                let mut painter = ui.painter().with_clip_rect(clip);
                painter.multiply_opacity(visible * if self.lit(child, &cards.cards[index]) { 1.0 } else { 0.16 });
                nested_card(&painter, rect, &cards.cards[index], self.accent);
            }
        }
    }

    fn page_text(&mut self, ui: &mut Ui, node: &Node, frame: &Parts, stage: Rect, look: Look, platform: &dyn Platform) {
        let mut painter = ui.painter().with_clip_rect(stage);
        painter.multiply_opacity(look.opacity);
        let title = describe::title(&self.store, platform.clock(), node);
        paint::line(
            &painter,
            frame.title,
            Align2::LEFT_TOP,
            frame.title_width,
            &title,
            bold(frame.title_size),
            theme::TEXT,
        );
        for key in describe::needs(node) {
            self.store.want(key, true);
        }
        self.column(ui, node, frame.column, look, platform);
        self.form(ui, node, frame.region, look);
    }

    fn form(&mut self, ui: &mut Ui, node: &Node, region: Rect, look: Look) {
        let Node::Place(place) = node else { return };
        let opacity = look.opacity * smoothstep(0.7, 1.0, look.open);
        if !forms::has_form(*place) || opacity <= 0.0 || !self.store.loaded(&Key::Status) {
            return;
        }
        let mut child = ui.new_child(UiBuilder::new().id_salt(("form", node)).max_rect(region));
        child.set_clip_rect(region.expand(6.0).intersect(ui.clip_rect()));
        child.multiply_opacity(opacity);
        if !look.live {
            child.disable();
        }
        let output = egui::ScrollArea::vertical().auto_shrink(false).show(&mut child, |ui| {
            forms::settings(ui, *place, &mut self.drafts, &self.store, self.accent, &mut self.asks);
            ui.add_space(20.0);
        });
        if look.live && output.content_size.y > output.inner_rect.height() + 1.0 {
            self.scrolling = Some(region);
        }
    }

    fn column(&mut self, ui: &mut Ui, node: &Node, column: Rect, look: Look, platform: &dyn Platform) {
        if !column.is_positive() || look.opacity <= 0.0 {
            return;
        }
        let rows = describe::rows(&self.store, platform.clock(), node);
        let mut child = ui.new_child(UiBuilder::new().id_salt(("column", node)).max_rect(column));
        child.set_clip_rect(column.expand2(vec2(6.0, 2.0)).intersect(ui.clip_rect()));
        child.multiply_opacity(look.opacity);
        let time = ui.input(|input| input.time);
        if !look.live {
            // Drawn the same way, but the canvas behind it gets the clicks.
            let ui = &mut child;
            ui.set_width(column.width());
            for row in &rows {
                self.row(ui, row, false, time);
            }
            return;
        }
        let output = egui::ScrollArea::vertical().auto_shrink(false).show(&mut child, |ui| {
            ui.set_width(column.width() - 8.0);
            for row in &rows {
                self.row(ui, row, true, time);
            }
            ui.add_space(12.0);
        });
        let long = output.content_size.y > output.inner_rect.height() + 1.0;
        if long {
            self.scrolling = Some(column);
        } else if self.scrolling == Some(column) {
            self.scrolling = None;
        }
    }

    fn row(&mut self, ui: &mut Ui, row: &Row, live: bool, time: f64) {
        let accent = self.accent;
        let text = |text: &str, color| egui::Label::new(egui::RichText::new(text).color(color)).selectable(live);
        match row {
            Row::Kicker(value) => {
                ui.add(egui::Label::new(egui::RichText::new(value).font(mono(11.5)).color(theme::TEXT_FAINT)));
            }
            Row::Status(tone, value) => paint::status(ui, *tone, value, accent),
            Row::Text(value) => {
                ui.add(text(value, theme::TEXT_SOFT).wrap());
            }
            Row::Warning(value) => {
                ui.add(text(value, theme::WARN).wrap());
            }
            Row::Fact(label, value) => paint::fact(ui, label, value),
            Row::Buttons(buttons) => {
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| self.buttons(ui, buttons, live));
                ui.add_space(3.0);
            }
            Row::Heading(value, action) => {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(value).font(bold(14.0)).color(theme::TEXT));
                    if let Some(action) = action {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            self.buttons(ui, std::slice::from_ref(action), live);
                        });
                    }
                });
            }
            Row::Item { title, detail, tone, buttons } => {
                ui.add(
                    egui::Label::new(egui::RichText::new(title).font(mono(12.0)).color(theme::TEXT))
                        .wrap()
                        .selectable(live),
                );
                ui.horizontal_wrapped(|ui| {
                    if !detail.is_empty() {
                        paint::status(ui, *tone, detail, accent);
                    }
                    self.buttons(ui, buttons, live);
                });
                ui.add_space(4.0);
            }
            Row::Progress { label, values } => {
                ui.label(egui::RichText::new(label).size(12.5).color(theme::TEXT_SOFT));
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
                paint::progress(ui.painter(), rect, *values, accent, time);
            }
            Row::Filter { filter, yes, no } => self.filter_row(ui, *filter, yes, no, live),
            Row::Accents => {
                ui.horizontal_wrapped(|ui| {
                    for choice in Accent::ALL {
                        let on = choice == accent;
                        let label =
                            egui::RichText::new(format!("● {}", choice.label())).color(choice.color()).size(13.0);
                        let chip = egui::Button::new(label).selected(on);
                        if ui.add(chip).clicked() && live {
                            self.asks.push(Ask::Act(Act::Accent(choice)));
                        }
                    }
                });
            }
        }
    }

    fn buttons(&mut self, ui: &mut Ui, buttons: &[Button], live: bool) {
        for item in buttons {
            if live {
                if paint::button(ui, item, self.accent) {
                    self.asks.push(Ask::Act(item.act.clone()));
                }
            } else {
                paint::still_button(ui, item, self.accent);
            }
        }
    }

    fn filter_row(&mut self, ui: &mut Ui, filter: Filter, yes: &str, no: &str, live: bool) {
        let current = match filter {
            Filter::Watched => self.filters.watched,
            Filter::Pending => self.filters.pending,
            Filter::Backups => self.filters.backups,
        };
        ui.horizontal_wrapped(|ui| {
            for (choice, name) in [(Choice::Yes, yes), (Choice::No, no)] {
                let on = current == choice;
                let color = if on { self.accent.color() } else { theme::TEXT_SOFT };
                let chip = egui::Button::new(egui::RichText::new(name).size(12.5).color(color)).selected(on);
                if ui.add(chip).clicked() && live {
                    let next = if on { Choice::Any } else { choice };
                    self.asks.push(Ask::Act(Act::Filter(filter, next)));
                }
            }
        });
    }

    fn empty(&mut self, ui: &mut Ui, node: &Node, region: Rect, opacity: f32) {
        let (title, text) = describe::empty_text(&self.store, node);
        if title.is_empty() || opacity <= 0.0 {
            return;
        }
        let failed = describe::children_key(node).is_some_and(|key| self.store.failure(&key).is_some());
        let offer_games = !failed && *node == Node::Place(Place::Library) && self.store.loaded(&Key::Games);
        let size = vec2(region.width().min(420.0), 170.0);
        let area = Rect::from_center_size(region.center(), size);
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("empty", node))
                .max_rect(area)
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        child.multiply_opacity(opacity);
        child.label(egui::RichText::new(title).font(bold(18.0)).color(theme::TEXT));
        if !text.is_empty() {
            child.label(egui::RichText::new(text).color(theme::TEXT_SOFT));
        }
        let mut buttons = Vec::new();
        if failed {
            buttons.push(Button::new("Try again", Act::Retry).weight(Weight::Primary));
        }
        if offer_games {
            buttons.push(describe::scan_button(&self.store).weight(Weight::Primary));
            buttons.push(describe::add_game_button());
        }
        for item in buttons {
            if paint::button(&mut child, &item, self.accent) {
                self.asks.push(Ask::Act(item.act));
            }
        }
    }

    // Bars, dialogs and messages.

    fn top_bar(&mut self, ui: &mut Ui, bar: Rect, platform: &mut dyn Platform) {
        ui.painter().rect_filled(bar, 0.0, theme::BACKGROUND);
        ui.painter().hline(bar.x_range(), bar.bottom(), Stroke::new(1.0, theme::LINE));
        let mut row = ui.new_child(
            UiBuilder::new()
                .id_salt("top")
                .max_rect(bar.shrink2(vec2(14.0, 6.0)))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        let ui = &mut row;
        let wide = bar.width() >= crate::field::NARROW;
        self.search(ui, if wide { 210.0 } else { 118.0 }, platform);
        let field = self.camera.current().field();
        if field != Field::Leaf {
            let current = self.fields.view(field);
            let mut chosen = None;
            if wide {
                for view in View::ALL.into_iter().rev() {
                    let color = if view == current { self.accent.color() } else { theme::TEXT_FAINT };
                    let text = egui::RichText::new(view.label()).size(12.5).color(color);
                    if ui.add(egui::Button::new(text).frame(false)).clicked() {
                        chosen = Some(view);
                    }
                }
            } else if ui.add(egui::Button::new(egui::RichText::new(current.label()).size(12.5))).clicked() {
                chosen = Some(current.next());
            }
            if let Some(view) = chosen {
                self.fields.views.insert(field, view);
                if field == Field::Library {
                    platform.remember(VIEW_KEY, view.label());
                }
            }
        }
        if wide && field == Field::Library {
            let text =
                egui::RichText::new(format!("Sort: {}", self.fields.sort.label())).size(12.5).color(theme::TEXT_SOFT);
            if ui.add(egui::Button::new(text).frame(false)).on_hover_text("Change the order of games (S)").clicked() {
                self.fields.sort = self.fields.sort.next();
            }
        }
        let space = ui.available_rect_before_wrap();
        self.breadcrumb(ui, space, platform);
    }

    fn breadcrumb(&mut self, ui: &mut Ui, space: Rect, platform: &dyn Platform) {
        let mut row = ui.new_child(
            UiBuilder::new().id_salt("crumbs").max_rect(space).layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let ui = &mut row;
        ui.set_clip_rect(space.expand(4.0));
        ui.spacing_mut().item_spacing.x = 6.0;
        let (mark, home) = ui.allocate_exact_size(vec2(30.0, 28.0), Sense::click());
        paint::mark(ui.painter(), mark.center(), 11.0, self.accent.color());
        if home.on_hover_text("Everything").clicked() {
            self.camera.fly_to(vec![Node::Home]);
        }
        let path = self.camera.path().to_vec();
        // On narrow windows only the last steps fit.
        let first = if space.width() < 420.0 { path.len().saturating_sub(2).max(1) } else { 1 };
        for index in first..path.len() {
            let name = describe::crumb(&self.store, platform.clock(), &path[index], path.get(index - 1));
            let last = index + 1 == path.len();
            let room = (ui.available_width() / (path.len() - index) as f32 - 14.0).max(24.0);
            if index > first {
                ui.label(egui::RichText::new("/").color(theme::LINE_STRONG));
            }
            let color = if last { theme::TEXT } else { theme::TEXT_SOFT };
            let text = egui::RichText::new(name).size(13.5).color(color);
            let response = ui
                .scope(|ui| {
                    ui.set_max_width(room);
                    ui.add(egui::Button::new(text).frame(false).truncate())
                })
                .inner;
            if response.clicked() {
                self.camera.fly_to(path[..=index].to_vec());
            }
        }
    }

    fn search(&mut self, ui: &mut Ui, width: f32, platform: &dyn Platform) {
        let id = Id::unique("search");
        if self.filters.active()
            && ui.add(egui::Button::new(egui::RichText::new("Clear").size(12.5)).frame(false)).clicked()
        {
            self.filters = Filters::default();
        }
        let edit = egui::TextEdit::singleline(&mut self.filters.query)
            .id(id)
            .hint_text("Search   /")
            .desired_width(width)
            .margin(vec2(9.0, 5.0));
        let response = ui.add(edit);
        if std::mem::take(&mut self.focus_search) {
            response.request_focus();
        }
        if response.has_focus() && ui.input(|input| input.key_pressed(Press::Escape)) {
            self.filters.query.clear();
            response.surrender_focus();
        }
        if response.lost_focus() && ui.input(|input| input.key_pressed(Press::Enter)) {
            self.open_first_match(platform);
        }
    }

    /// Enter in the search box opens the best match, here or in the library.
    fn open_first_match(&mut self, platform: &dyn Platform) {
        if self.filters.query.trim().is_empty() {
            return;
        }
        let hits: Vec<Node> = self.hits.iter().map(|(node, _)| node.clone()).collect();
        let here = hits.into_iter().find(|node| self.lit(node, &describe::card(&self.store, platform.clock(), node)));
        if let Some(node) = here {
            self.filters.query.clear();
            self.open(node);
        } else if let Some(game) = self.store.games.iter().find(|game| self.filters.matches(game)) {
            let mut path = library();
            path.push(Node::Game(game.id.clone()));
            self.filters.query.clear();
            self.camera.fly_to(path);
        }
    }

    fn bottom_bar(&mut self, ui: &mut Ui, bar: Rect, now: f64) {
        ui.painter().rect_filled(bar, 0.0, theme::BACKGROUND);
        ui.painter().hline(bar.x_range(), bar.top(), Stroke::new(1.0, theme::LINE));
        let mut row = ui.new_child(
            UiBuilder::new()
                .id_salt("bottom")
                .max_rect(bar.shrink2(vec2(14.0, 2.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let ui = &mut row;
        let small = |text: &str, color| egui::RichText::new(text).size(12.0).color(color);
        let (tone, cloud) = if self.store.loaded(&Key::Status) {
            describe::cloud_state(&self.store)
        } else {
            (Tone::Quiet, "Connecting to SaveKnot…".to_owned())
        };
        let (dot, _) = ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
        paint::tone_dot(ui.painter(), dot.center(), tone.color(self.accent));
        if ui.add(egui::Button::new(small(&cloud, theme::TEXT_SOFT)).frame(false)).clicked() {
            self.camera.fly_to(vec![Node::Home, Node::Place(Place::Cloud)]);
        }
        if self.store.link == Link::Lost {
            ui.label(small("Reconnecting to SaveKnot…", theme::WARN));
        } else if self.store.status.r2_configured && self.store.syncing() {
            ui.label(small(&describe::sync_text(&self.store), theme::TEXT_SOFT));
            let (rect, _) = ui.allocate_exact_size(vec2(110.0, 4.0), Sense::hover());
            paint::progress(ui.painter(), rect, self.store.progress.values, self.accent, now);
        }
        if self.store.activity_changed
            && self.camera.current() != &Node::Place(Place::Activity)
            && ui.add(egui::Button::new(small("New activity", self.accent.color())).frame(false)).clicked()
        {
            self.store.refresh_activity(now);
            self.camera.fly_to(vec![Node::Home, Node::Place(Place::Activity)]);
        }
        let hints = ui.available_width() > 330.0;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(egui::Button::new(small("? Keys", theme::TEXT_FAINT)).frame(false)).clicked() {
                self.dialog = Some((Dialog::Keys, Extra::default()));
            }
            if hints {
                let (rect, _) = ui.allocate_exact_size(vec2(64.0, 12.0), Sense::hover());
                self.depth_meter(ui.painter(), rect);
                ui.label(small("Scroll to zoom · Esc to go back", theme::TEXT_FAINT));
            }
        });
    }

    /// One tick per level, with a marker that slides between them.
    fn depth_meter(&self, painter: &egui::Painter, rect: Rect) {
        const LEVELS: usize = 6;
        let at =
            |level: f32| pos2(rect.left() + rect.width() * (level / (LEVELS - 1) as f32).min(1.0), rect.center().y);
        painter.line_segment([at(0.0), at((LEVELS - 1) as f32)], Stroke::new(1.0, theme::LINE_STRONG));
        for level in 0..LEVELS {
            painter.vline(
                at(level as f32).x,
                rect.center().y - 3.0..=rect.center().y + 3.0,
                Stroke::new(1.0, theme::LINE_STRONG),
            );
        }
        let depth = self.camera.path().len() as f32 - 1.0 + self.camera.fraction();
        painter.circle_filled(at(depth), 3.0, self.accent.color());
    }

    fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some((dialog, extra)) = &mut self.dialog else { return };
        let frame = egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::same(22));
        let (store, accent, asks) = (&mut self.store, self.accent, &mut self.asks);
        let response = egui::Modal::new(Id::unique("dialog"))
            .frame(frame)
            .backdrop_color(theme::BACKGROUND.gamma_multiply(0.78))
            .show(ctx, |ui| forms::dialog(ui, dialog, extra, store, accent, asks));
        if !response.inner || response.should_close() {
            self.dialog = None;
        }
    }

    fn show_toasts(&mut self, ctx: &egui::Context, stage: Rect, now: f64) {
        self.toasts.retain(|toast| toast.until > now);
        let mut dismissed = None;
        let mut bottom = stage.bottom() - 14.0;
        for (index, toast) in self.toasts.iter().enumerate().rev() {
            let color = if toast.bad { theme::BAD } else { self.accent.color() };
            let response = egui::Area::new(Id::unique(("toast", index)))
                .order(egui::Order::Tooltip)
                .pivot(Align2::RIGHT_BOTTOM)
                .fixed_pos(pos2(stage.right() - 14.0, bottom))
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(theme::RAISED)
                        .stroke(Stroke::new(1.0, mix(theme::LINE_STRONG, color, 0.6)))
                        .corner_radius(5.0)
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_max_width((stage.width() - 60.0).min(380.0));
                            ui.label(egui::RichText::new(&toast.text).color(theme::TEXT));
                        });
                })
                .response;
            bottom = response.rect.top() - 8.0;
            if response.interact(Sense::click()).clicked() {
                dismissed = Some(index);
            }
        }
        if let Some(index) = dismissed {
            self.toasts.remove(index);
        }
    }
}

/// A card too low for more than one line. Wide ones become table rows.
fn one_line(painter: &egui::Painter, rect: Rect, card: &Card) {
    let pad = CARD_PAD.min(rect.width() * 0.08);
    let middle = rect.center().y;
    let size = (rect.height() * 0.42).clamp(10.5, 13.5);
    let mut right = rect.right() - pad;
    if rect.width() >= 104.0 && !card.short.is_empty() {
        let used = paint::line(
            painter,
            pos2(right, middle),
            Align2::RIGHT_CENTER,
            rect.width() * 0.4,
            &card.short,
            mono(size - 1.5),
            theme::TEXT_FAINT,
        );
        right = used.left() - 10.0;
    }
    let left = rect.left() + pad;
    let table = rect.width() >= 420.0;
    let title_width = if table { rect.width() * 0.4 } else { right - left };
    let title = if rect.width() < 260.0 && !card.brief.is_empty() { &card.brief } else { &card.title };
    paint::line(painter, pos2(left, middle), Align2::LEFT_CENTER, title_width, title, body(size), theme::TEXT);
    if table {
        let column = left + rect.width() * 0.42;
        let wide = rect.width() >= 700.0 && !card.facts.is_empty();
        let status_width = if wide { rect.width() * 0.26 } else { right - column };
        paint::line(
            painter,
            pos2(column, middle),
            Align2::LEFT_CENTER,
            status_width,
            &card.status,
            body(size - 1.0),
            theme::TEXT_SOFT,
        );
        if wide {
            let at = left + rect.width() * 0.7;
            paint::line(
                painter,
                pos2(at, middle),
                Align2::LEFT_CENTER,
                right - at,
                &card.facts[0].1,
                mono(size - 1.5),
                theme::TEXT_FAINT,
            );
        }
    }
}

/// Status and facts under a card's title. Each line fades in as the card gets
/// tall enough for it. Returns where the lines end.
fn small_rows(painter: &egui::Painter, rect: Rect, top: f32, card: &Card, tone: egui::Color32, opacity: f32) -> f32 {
    let pad = CARD_PAD.min(rect.width() * 0.08);
    let (left, right) = (rect.left() + pad, rect.right() - pad);
    let mut y = top;
    let room = |y: f32, height: f32| smoothstep(0.0, 10.0, rect.bottom() - pad * 0.6 - y - height) * opacity;
    if !card.status.is_empty() {
        let shown = room(y, 15.0);
        paint::line(
            painter,
            pos2(left, y),
            Align2::LEFT_TOP,
            right - left,
            &card.status,
            body(12.0),
            mix(tone, theme::TEXT_SOFT, 0.35).gamma_multiply(shown),
        );
        y += 22.0;
    }
    for (label, value) in &card.facts {
        let shown = room(y, 15.0);
        if shown <= 0.0 {
            return y;
        }
        let used = paint::line(
            painter,
            pos2(left, y),
            Align2::LEFT_TOP,
            (right - left) * 0.5,
            label,
            body(12.0),
            theme::TEXT_FAINT.gamma_multiply(shown),
        );
        paint::line(
            painter,
            pos2(right, y),
            Align2::RIGHT_TOP,
            right - used.right() - 10.0,
            value,
            mono(11.5),
            theme::TEXT_SOFT.gamma_multiply(shown),
        );
        y += 18.0;
    }
    if !card.note.is_empty() {
        let shown = room(y, 15.0);
        paint::line(
            painter,
            pos2(left, y),
            Align2::LEFT_TOP,
            right - left,
            &card.note,
            body(12.0),
            theme::TEXT_FAINT.gamma_multiply(shown),
        );
        y += 18.0;
    }
    y
}

/// A card inside a card: a block of color that gains its name when it can.
fn nested_card(painter: &egui::Painter, rect: Rect, card: &Card, accent: Accent) {
    let tone = card.tone.color(accent);
    if rect.width() < 46.0 || rect.height() < 15.0 {
        let strength = if card.tone == Tone::Quiet { 0.25 } else { 0.5 };
        painter.rect_filled(rect, 1.5, mix(theme::SURFACE, tone, strength));
        return;
    }
    painter.rect(rect, 4.0, theme::SURFACE, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
    let tick = Rect::from_min_size(rect.min + vec2(0.0, rect.height() * 0.2), vec2(2.0, rect.height() * 0.6));
    painter.rect_filled(tick, 1.0, tone);
    if rect.height() < 54.0 {
        one_line(painter, rect, card);
    } else {
        let pad = CARD_PAD.min(rect.width() * 0.08);
        paint::line(
            painter,
            rect.min + Vec2::splat(pad),
            Align2::LEFT_TOP,
            rect.width() - pad * 2.0,
            &card.title,
            bold(14.0),
            theme::TEXT,
        );
        small_rows(painter, rect, rect.top() + pad + 21.0, card, tone, 1.0);
    }
}
