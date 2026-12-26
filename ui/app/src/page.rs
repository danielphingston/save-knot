//! What is written inside a body once it is large enough to read.

use egui::scroll_area::{ScrollBarVisibility, ScrollSource};
use egui::{Id, Pos2, Rect, Sense, Ui, UiBuilder, vec2};

use crate::app::{App, Overflow};
use crate::camera::smoothstep;
use crate::describe::{self, Act, Button, Filter, Row, Weight};
use crate::forms::{self, Ask};
use crate::library::Choice;
use crate::paint::{self, centered};
use crate::platform::Platform;
use crate::store::Key;
use crate::theme::{self, Accent, bold, mono};
use crate::tree::{Node, Place};

/// How a page is being shown.
#[derive(Clone, Copy)]
pub struct Look {
    pub opacity: f32,
    /// Whether its buttons work.
    pub live: bool,
    /// Whether it is as large as it gets, so more can only be scrolled to.
    pub full: bool,
}

/// The rectangle inside a disc that text can use.
fn inside(center: Pos2, radius: f32, stage: Rect) -> Rect {
    let half = vec2(radius * 0.75, radius * 0.65);
    let room = stage.shrink2(vec2(12.0, 6.0));
    let half = vec2(half.x.min((room.width() / 2.0).max(half.x * 0.5)), half.y);
    Rect::from_center_size(center, half * 2.0)
}

impl App {
    /// Writes a node's page inside its disc. As the disc grows, more of the
    /// page fits, starting with what matters most.
    #[expect(clippy::too_many_arguments, reason = "everything one page depends on")]
    pub(crate) fn page(
        &mut self,
        ui: &mut Ui,
        node: &Node,
        center: Pos2,
        radius: f32,
        look: Look,
        stage: Rect,
        platform: &dyn Platform,
    ) {
        let area = inside(center, radius, stage);
        if look.opacity <= 0.01 || !area.is_positive() || !area.intersects(stage) {
            return;
        }
        let title = describe::title(&self.store, platform.clock(), node);
        let mut rows = describe::rows(&self.store, platform.clock(), node);
        self.add_empty_text(node, &mut rows);
        let form = match node {
            Node::Place(place) if forms::has_form(*place) && self.store.loaded(&Key::Status) => Some(*place),
            _ => None,
        };
        // Short pages sit in the middle of the disc. Heights are known from the
        // frame before.
        let salt = Id::unique(("page heights", node));
        let known: Vec<f32> = ui.data(|data| data.get_temp(salt)).unwrap_or_default();
        let height = if known.is_empty() { area.height() } else { known.iter().sum() };
        let spare = ((area.height() - height) / 2.0).max(0.0);

        let mut child = ui.new_child(UiBuilder::new().id_salt(("page", node)).max_rect(area));
        child.set_clip_rect(area.expand2(vec2(8.0, 2.0)).intersect(ui.clip_rect()));
        child.multiply_opacity(look.opacity);
        if !look.live && form.is_some() {
            child.disable();
        }
        let time = ui.input(|input| input.time);
        let scrolls = look.live && look.full && height > area.height() + 2.0;
        let source = if scrolls { ScrollSource::default() } else { ScrollSource::NONE };
        let visibility =
            if scrolls { ScrollBarVisibility::VisibleWhenNeeded } else { ScrollBarVisibility::AlwaysHidden };
        let scroll = egui::ScrollArea::vertical().auto_shrink(false).scroll_source(source);
        let output = scroll.scroll_bar_visibility(visibility).show(&mut child, |ui| {
            ui.set_width(area.width() - if scrolls { 10.0 } else { 0.0 });
            ui.add_space(spare);
            let mut heights = Vec::with_capacity(rows.len() + 2);
            let mut part = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
                let top = ui.cursor().top();
                let height = known.get(heights.len()).copied().unwrap_or(24.0);
                ui.scope(|ui| {
                    if !scrolls {
                        // Each part appears once there is room for all of it.
                        ui.multiply_opacity(smoothstep(-12.0, 6.0, area.bottom() - top - height));
                    }
                    add(ui);
                });
                heights.push(ui.cursor().top() - top);
            };
            part(ui, &mut |ui| {
                let title = egui::RichText::new(&title).font(bold(26.0)).color(theme::TEXT);
                ui.vertical_centered(|ui| ui.add(egui::Label::new(title).truncate()));
            });
            for (index, row) in rows.iter().enumerate() {
                part(ui, &mut |ui| self.row(ui, row, index, look.live, time));
            }
            if let Some(place) = form {
                part(ui, &mut |ui| {
                    forms::settings(ui, place, &mut self.drafts, &self.store, self.accent, &mut self.asks);
                });
            }
            heights
        });
        let written = output.inner;
        if written.len() != known.len() || written.iter().zip(&known).any(|(a, b)| (a - b).abs() > 0.5) {
            ui.data_mut(|data| data.insert_temp(salt, written));
            ui.ctx().request_repaint();
        }
        if look.live {
            let offset = output.state.clamped_offset().y;
            let below = output.content_size.y - output.inner_rect.height() - offset;
            self.overflow =
                scrolls.then_some(Overflow { area: area.expand(6.0), above: offset > 1.0, below: below > 1.0 });
        }
    }

    /// Says why nothing orbits a place, where something could.
    fn add_empty_text(&self, node: &Node, rows: &mut Vec<Row>) {
        let Some(key) = describe::children_key(node).filter(|_| node.has_orbits()) else { return };
        let empty = match node {
            Node::Game(id) => self.store.backups.get(id).is_none_or(Vec::is_empty),
            Node::Backup { game, id } => self.store.file_list(game, id).is_none_or(|list| list.detail.files.is_empty()),
            Node::Place(Place::Activity) => self.store.activity.events.is_empty(),
            Node::Place(Place::Ignored) => self.store.ignored.is_empty(),
            _ => false,
        };
        let failed = self.store.failure(&key).is_some();
        if !empty && !failed {
            return;
        }
        let (title, text) = describe::empty_text(&self.store, node);
        if title.is_empty() {
            return;
        }
        rows.push(Row::Heading(title, None));
        if !text.is_empty() {
            rows.push(Row::Text(text));
        }
        if failed {
            rows.push(Row::Buttons(vec![Button::new("Try again", Act::Retry).weight(Weight::Primary)]));
        }
    }

    fn row(&mut self, ui: &mut Ui, row: &Row, index: usize, live: bool, time: f64) {
        let accent = self.accent;
        let paragraph = |ui: &mut Ui, text: &str, color: egui::Color32| {
            let label = egui::Label::new(egui::RichText::new(text).size(13.5).color(color)).selectable(live).wrap();
            ui.vertical_centered(|ui| ui.add(label));
        };
        match row {
            Row::Kicker(value) => {
                let text = egui::RichText::new(value).size(12.5).color(theme::TEXT_FAINT);
                ui.vertical_centered(|ui| ui.add(egui::Label::new(text).truncate()));
            }
            Row::Status(tone, value) => centered(ui, index, |ui| paint::status(ui, *tone, value, accent)),
            Row::Text(value) => paragraph(ui, value, theme::TEXT_SOFT),
            Row::Warning(value) => paragraph(ui, value, theme::WARN),
            Row::Fact(label, value) => paint::fact(ui, label, value),
            Row::Buttons(buttons) => {
                ui.add_space(2.0);
                if paint::natural_width(ui, (index, "row"), |ui| self.buttons(ui, buttons, false))
                    <= ui.available_width()
                {
                    centered(ui, index, |ui| self.buttons(ui, buttons, live));
                } else {
                    // Too narrow for one row, so each gets its own.
                    for (number, item) in buttons.iter().enumerate() {
                        centered(ui, (index, number), |ui| self.buttons(ui, std::slice::from_ref(item), live));
                    }
                }
                ui.add_space(2.0);
            }
            Row::Heading(value, action) => {
                ui.add_space(8.0);
                centered(ui, index, |ui| {
                    ui.label(egui::RichText::new(value).font(bold(14.0)).color(theme::TEXT));
                    if let Some(action) = action {
                        self.buttons(ui, std::slice::from_ref(action), live);
                    }
                });
            }
            Row::Item { title, detail, tone, buttons } => {
                ui.add_space(4.0);
                let text = egui::RichText::new(title).font(mono(12.0)).color(theme::TEXT);
                ui.vertical_centered(|ui| ui.add(egui::Label::new(text).wrap().selectable(live)));
                centered(ui, index, |ui| {
                    if !detail.is_empty() {
                        paint::status(ui, *tone, detail, accent);
                    }
                    self.buttons(ui, buttons, live);
                });
            }
            Row::Progress { label, values } => {
                paragraph(ui, label, theme::TEXT_SOFT);
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
                paint::progress(ui.painter(), rect, *values, accent, time);
            }
            Row::Filter { filter, yes, no } => self.filter_row(ui, *filter, yes, no, live),
            Row::Accents => centered(ui, index, |ui| {
                for choice in Accent::ALL {
                    let label = egui::RichText::new(choice.label()).color(choice.color()).size(13.0);
                    if ui.add(egui::Button::new(label).selected(choice == accent).corner_radius(paint::PILL)).clicked()
                        && live
                    {
                        self.asks.push(Ask::Act(Act::Accent(choice)));
                    }
                }
            }),
            Row::Spin => centered(ui, index, |ui| {
                let mut on = self.spinning;
                if ui.checkbox(&mut on, "Orbits turn by themselves").changed() && live {
                    self.asks.push(Ask::Act(Act::Spin(on)));
                }
            }),
            Row::History(sizes) => history(ui, sizes, accent),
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
        let filters = &self.systems.filters;
        let current = match filter {
            Filter::Watched => filters.watched,
            Filter::Pending => filters.pending,
            Filter::Backups => filters.backups,
        };
        centered(ui, yes, |ui| {
            for (choice, name) in [(Choice::Yes, yes), (Choice::No, no)] {
                let on = current == choice;
                let color = if on { self.accent.color() } else { theme::TEXT_SOFT };
                let chip = egui::Button::new(egui::RichText::new(name).size(12.5).color(color))
                    .selected(on)
                    .corner_radius(paint::PILL);
                if ui.add(chip).clicked() && live {
                    let next = if on { Choice::Any } else { choice };
                    self.asks.push(Ask::Act(Act::Filter(filter, next)));
                }
            }
        });
    }
}

/// One bar per backup, as tall as the data it added.
fn history(ui: &mut Ui, sizes: &[u64], accent: Accent) {
    ui.add_space(4.0);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let most = sizes.iter().copied().max().unwrap_or(1).max(1) as f32;
    let step = (rect.width() / sizes.len() as f32).min(16.0);
    let left = rect.center().x - step * sizes.len() as f32 / 2.0;
    for (index, size) in sizes.iter().enumerate() {
        let height = (*size as f32 / most).sqrt() * rect.height();
        let corner = Pos2::new(left + index as f32 * step, rect.bottom() - height.max(2.0));
        let bar = Rect::from_min_max(corner, Pos2::new(corner.x + (step - 3.0).max(1.0), rect.bottom()));
        let light = smoothstep(-0.4, 1.0, (index + 1) as f32 / sizes.len() as f32);
        ui.painter().rect_filled(bar, 3.0, theme::mix(theme::LINE_STRONG, accent.color(), light * 0.9));
    }
    response.on_hover_text("New data stored by each backup, latest on the right");
    ui.add_space(4.0);
}
