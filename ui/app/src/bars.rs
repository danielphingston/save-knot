//! What floats above the orbits: the path, search, status, dialogs, messages.

use egui::{Align2, Id, Key as Press, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

use crate::app::App;
use crate::describe::{self, Dialog};
use crate::forms::{self, Extra};
use crate::library::{Filters, Health};
use crate::paint;
use crate::platform::Platform;
use crate::store::{Key, Link};
use crate::theme::{self, Tone, mix};
use crate::tree::{self, Node, Place};

/// Below this width the bars show less.
const NARROW: f32 = 760.0;

fn small(text: &str, color: egui::Color32) -> egui::RichText {
    egui::RichText::new(text).size(12.0).color(color)
}

/// Darkens the edge of the window, so text stays readable over the orbits.
fn shade(ui: &Ui, bar: Rect, up: bool) {
    let solid = theme::BACKGROUND.gamma_multiply(0.94);
    let clear = egui::Color32::TRANSPARENT;
    let (top, bottom) = if up { (solid, clear) } else { (clear, solid) };
    let area = if up { Rect::from_min_max(bar.min, bar.max + vec2(0.0, 12.0)) } else { bar };
    let mut mesh = egui::Mesh::default();
    for (at, color) in
        [(area.left_top(), top), (area.right_top(), top), (area.right_bottom(), bottom), (area.left_bottom(), bottom)]
    {
        mesh.colored_vertex(at, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(mesh);
}

impl App {
    pub(crate) fn top_bar(&mut self, ui: &mut Ui, bar: Rect, platform: &dyn Platform) {
        shade(ui, bar, true);
        let mut row = ui.new_child(
            UiBuilder::new()
                .id_salt("top")
                .max_rect(bar.shrink2(vec2(14.0, 6.0)))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        let ui = &mut row;
        let wide = bar.width() >= NARROW;
        self.search(ui, if wide { 220.0 } else { 118.0 });
        if *self.camera.focus() == Node::Home && wide {
            let text = format!("Sort: {}", self.systems.sort.label());
            let text = egui::RichText::new(text).size(12.5).color(theme::TEXT_SOFT);
            let button = ui.add(egui::Button::new(text).frame(false));
            if button.on_hover_text("Which games are closest to the center (S)").clicked() {
                self.systems.sort = self.systems.sort.next();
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
        if home.on_hover_text("All games").clicked() {
            self.camera.fly_to(tree::home());
        }
        let mut path = self.camera.path().to_vec();
        if self.camera.focus() != self.camera.current() {
            path.push(self.camera.focus().clone());
        }
        if path.len() == 1 {
            ui.label(egui::RichText::new("SaveKnot").font(theme::bold(14.5)).color(theme::TEXT));
        }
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

    fn search(&mut self, ui: &mut Ui, width: f32) {
        let filters = &mut self.systems.filters;
        let edit = egui::TextEdit::singleline(&mut filters.query)
            .id(Id::unique("search"))
            .hint_text("Search   /")
            .desired_width(width)
            .margin(vec2(10.0, 6.0));
        let response = ui.add(edit);
        if response.changed() && !filters.query.trim().is_empty() && *self.camera.focus() != Node::Home {
            // Search is about games, so go where they are.
            self.camera.fly_to(tree::home());
        }
        let filters = &mut self.systems.filters;
        if filters.active() {
            let connected = self.store.status.r2_configured;
            let found = self.store.games.iter().filter(|game| filters.matches(game, connected)).count();
            let text = format!("{found} of {}  Clear", self.store.games.len());
            if ui.add(egui::Button::new(egui::RichText::new(text).size(12.5)).frame(false)).clicked() {
                *filters = Filters::default();
            }
        }
        if std::mem::take(&mut self.focus_search) {
            response.request_focus();
        }
        if response.has_focus() && ui.input(|input| input.key_pressed(Press::Escape)) {
            self.systems.filters.query.clear();
            response.surrender_focus();
        }
        if response.lost_focus() && ui.input(|input| input.key_pressed(Press::Enter)) {
            self.open_first_match();
        }
    }

    /// Enter in the search box opens the game closest to the center.
    fn open_first_match(&mut self) {
        let filters = &self.systems.filters;
        if filters.query.trim().is_empty() {
            return;
        }
        let connected = self.store.status.r2_configured;
        let sorted = crate::library::sorted_games(&self.store.games, self.systems.sort);
        let found = sorted.into_iter().find(|game| filters.matches(game, connected)).map(|game| game.id.clone());
        if let Some(id) = found {
            self.systems.filters.query.clear();
            self.camera.fly_to(tree::game(&id));
        }
    }

    pub(crate) fn bottom_bar(&mut self, ui: &mut Ui, bar: Rect, now: f64) {
        shade(ui, bar, false);
        self.health_chips(ui, bar);
        let mut row = ui.new_child(
            UiBuilder::new()
                .id_salt("bottom")
                .max_rect(bar.shrink2(vec2(14.0, 2.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let ui = &mut row;
        let (tone, cloud) = if self.store.loaded(&Key::Status) {
            describe::cloud_state(&self.store)
        } else {
            (Tone::Quiet, "Connecting to SaveKnot…".to_owned())
        };
        let (dot, _) = ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
        paint::tone_dot(ui.painter(), dot.center(), tone.color(self.accent));
        if ui.add(egui::Button::new(small(&cloud, theme::TEXT_SOFT)).frame(false)).clicked() {
            self.go_to(Place::Cloud);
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
            self.go_to(Place::Activity);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(egui::Button::new(small("? Keys", theme::TEXT_FAINT)).frame(false)).clicked() {
                self.dialog = Some((Dialog::Keys, Extra::default()));
            }
            if bar.width() > 1000.0 {
                ui.label(small("Scroll to zoom · Drag to turn", theme::TEXT_FAINT));
            }
        });
    }

    /// How many games need what. A click brings those games to the center.
    fn health_chips(&mut self, ui: &mut Ui, bar: Rect) {
        if *self.camera.current() != Node::Home
            || self.camera.nearing().is_some()
            || self.store.games.is_empty()
            || bar.width() < NARROW
        {
            return;
        }
        let connected = self.store.status.r2_configured;
        let counts: Vec<(Health, usize)> = Health::ALL
            .into_iter()
            .map(|health| {
                (health, self.store.games.iter().filter(|game| Health::of(game, connected) == health).count())
            })
            .filter(|(_, count)| *count > 0)
            .collect();
        let id = Id::unique("chips width");
        let known: f32 = ui.data(|data| data.get_temp(id)).unwrap_or(0.0);
        let area = Rect::from_center_size(bar.center() - vec2(0.0, 1.0), vec2(known.max(10.0) + 4.0, bar.height()));
        let mut row = ui.new_child(
            UiBuilder::new().id_salt("chips").max_rect(area).layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        row.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        for (health, count) in counts {
            let on = self.systems.filters.health == Some(health);
            let tone = describe::health_tone(health).color(self.accent);
            let color = if on { theme::TEXT } else { theme::TEXT_SOFT };
            let text = small(&format!("{count} {}", health.after(count)), color);
            let (dot, _) = row.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
            paint::tone_dot(row.painter(), dot.center(), tone);
            if row.add(egui::Button::new(text).frame(false).selected(on)).clicked() {
                self.systems.filters.health = (!on).then_some(health);
            }
            row.add_space(8.0);
        }
        let width = row.min_rect().width();
        if (width - known).abs() > 0.5 {
            ui.data_mut(|data| data.insert_temp(id, width));
            ui.ctx().request_repaint();
        }
    }

    pub(crate) fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some((dialog, extra)) = &mut self.dialog else { return };
        let frame = egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::same(22));
        let (store, accent, asks) = (&mut self.store, self.accent, &mut self.asks);
        let response = egui::Modal::new(Id::unique("dialog"))
            .frame(frame)
            .backdrop_color(theme::BACKGROUND.gamma_multiply(0.72))
            .show(ctx, |ui| forms::dialog(ui, dialog, extra, store, accent, asks));
        if !response.inner || response.should_close() {
            self.dialog = None;
        }
    }

    pub(crate) fn show_toasts(&mut self, ctx: &egui::Context, stage: Rect, now: f64) {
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
                        .corner_radius(9.0)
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
