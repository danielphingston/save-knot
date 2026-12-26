//! Draws the orbits and everything on them.

use std::f32::consts::{PI, TAU};

use egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::app::{App, Hit, Sky};
use crate::camera::{View, World, lerp, smoothstep};
use crate::describe::{self, Card, Face};
use crate::icon::{self, arc};
use crate::page::Look;
use crate::paint;
use crate::platform::Platform;
use crate::store::Key;
use crate::systems::System;
use crate::theme::{self, Tone, body, bold, mix};
use crate::tree::{Node, Place};

/// How long the wave around a game with news lasts.
pub const WAVE: f64 = 2.2;
/// Bodies at least this large show their picture.
const PICTURE: f32 = 9.0;

/// One body to draw.
struct Body<'a> {
    node: &'a Node,
    center: Pos2,
    radius: f32,
    opacity: f32,
    /// How much of its page is open, from an icon at 0 to a page at 1.
    open: f32,
    /// How far it has swelled under the pointer.
    swell: f32,
    lit: bool,
    /// Free space below and beside it, for its name.
    room: Vec2,
}

struct Label {
    center: Pos2,
    radius: f32,
    card: Card,
    opacity: f32,
    room: Vec2,
    swell: f32,
}

impl App {
    /// Draws everything between the bars.
    pub(crate) fn universe(&mut self, ui: &mut Ui, sky: &Sky, window: Rect, dt: f32, platform: &dyn Platform) {
        let painter = ui.painter().with_clip_rect(window);
        let path = self.camera.path().to_vec();
        let depth: f32 = self.camera.depth() * 2.4;
        let spin = self.systems.spin(&Node::Home) as f32;
        paint::backdrop(&painter, window, depth, spin * 0.002, self.accent);
        paint::stars(&painter, window, depth, spin * 0.004);
        self.swell_bodies(dt);

        let view = self.camera.view(sky);
        let fraction = self.camera.fraction();
        let current = self.camera.current().clone();
        let nearing = self.camera.nearing().cloned();
        let mut hits = Vec::new();
        let mut labels = Vec::new();

        // The place around this one: its orbit runs through the middle, and
        // its edge may show in the distance.
        if let Some((outer, outer_view)) = self.camera.outer_view(sky)
            && let Some((system, _)) = sky.system(&outer)
        {
            let away = 1.0 - smoothstep(0.0, 0.7, fraction);
            self.orbits(&painter, sky, system, outer_view, 0.8 * away, window);
            if outer != Node::Home {
                self.horizon(&painter, &outer, outer_view, sky, away);
            } else if let Some(core) = sky.seat(&outer, &Node::Place(Place::Library))
                && current != Node::Place(Place::Library)
            {
                let center = outer_view.child(core, 1.0);
                paint::glow(&painter, center.center, center.zoom * 2.6, self.accent.deep().0, 0.3 * away);
            }
        }

        let Some((system, spin)) = sky.system(&current) else { return };
        for node in path.iter().skip(1).chain(&nearing) {
            let bound = self.camera.traveling() && self.bound_for(node);
            for key in describe::needs(node) {
                self.store.want(key, bound || *node == current && nearing.is_none());
            }
        }

        let crowd = 1.0 - smoothstep(0.42, 0.88, fraction);
        self.zones(&painter, system, view, crowd);
        self.orbits(&painter, sky, system, view, 1.0, window);
        self.marks(&painter, sky, system, spin, view, crowd);
        self.trails(&painter, sky, system, spin, view, crowd, platform);
        let mut close = None;
        for (index, node) in system.nodes.iter().enumerate() {
            let seat = system.seat(index, spin, sky.now);
            let (center, radius) = (view.center + seat.offset * view.zoom, seat.radius * view.zoom);
            let room = system
                .ring(index)
                .map_or(Vec2::splat(200.0), |ring| vec2(ring.spacing().min(ring.radius * 7.0), ring.gap) * view.zoom);
            let mut body = Body {
                node,
                center,
                radius,
                opacity: crowd,
                open: 0.0,
                swell: self.swell.get(node).copied().unwrap_or(0.0),
                lit: index < system.lit,
                room,
            };
            if nearing.as_ref() == Some(node) {
                let share = radius / sky.page(node);
                body.opacity = 1.0;
                body.open = smoothstep(0.3, 0.62, share);
                close = Some((body, share));
            } else if crowd > 0.01 && window.expand(radius + 40.0).contains(center) {
                self.body(&painter, &body, sky, platform, &mut labels);
                if body.opacity > 0.3 {
                    hits.push(Hit { node: node.clone(), center, radius, inner: false });
                }
            }
        }
        if current != Node::Home {
            self.current_disc(ui, &painter, &current, view, fraction, sky, platform);
        }
        if current == Node::Home {
            self.traffic(&painter, sky, system, spin, view, crowd);
        }
        if let Some((body, share)) = close {
            let inner = View { center: body.center, zoom: share };
            let show = smoothstep(0.3, 0.6, share);
            if show > 0.0
                && let Some((system, spin)) = sky.system(body.node)
            {
                self.orbits(&painter, sky, system, inner, show, window);
                self.moons(&painter, sky, system, spin, inner, show, platform, &mut hits, &mut labels);
            }
            self.body(&painter, &body, sky, platform, &mut labels);
            hits.push(Hit { node: body.node.clone(), center: body.center, radius: body.radius, inner: false });
            let look = Look { opacity: smoothstep(0.42, 0.78, share), live: false, full: false };
            self.page(ui, body.node, body.center, body.radius, look, window, platform);
        }
        self.waves(&painter, &hits, sky);
        // Bodies that are still coming out from behind the page have no name.
        if current != Node::Home {
            let edge = sky.page(&current) * view.zoom;
            labels.retain(|label| label.center.distance(view.center) > edge + label.radius * 0.6);
        }
        labels.sort_by(|a, b| a.swell.total_cmp(&b.swell));
        for label in labels {
            self.label(&painter, &label, sky.stage);
        }
        self.hits = hits;
        self.here = (current != Node::Home).then(|| (view.center, sky.page(&current) * view.zoom));
        self.no_games(ui, sky);
    }

    fn swell_bodies(&mut self, dt: f32) {
        let chosen = self.selected.clone().or_else(|| self.hovered.clone());
        if let Some(node) = &chosen {
            self.swell.entry(node.clone()).or_insert(0.0);
        }
        let step = if self.camera.instant { 1.0 } else { dt * 7.0 };
        self.swell.retain(|node, amount| {
            let grows = chosen.as_ref() == Some(node);
            *amount = (*amount + if grows { step } else { -step }).clamp(0.0, 1.0);
            grows || *amount > 0.0
        });
    }

    fn orbits(&self, painter: &Painter, sky: &Sky, system: &System, view: View, opacity: f32, window: Rect) {
        let shift = sky.stage.center() - view.center;
        for ring in &system.rings {
            let axes = ring.path.axes * view.zoom;
            // Crowded outer orbits melt into dust.
            let strength = opacity * (0.25 + 0.75 * smoothstep(2.0, 9.0, ring.radius * view.zoom));
            if strength <= 0.02 {
                continue;
            }
            let near = (shift.y / axes.y).atan2(shift.x / axes.x);
            let color = theme::LINE_STRONG.gamma_multiply(strength * 0.55);
            paint::orbit(painter, view.center, axes, Some(near), window, Stroke::new(1.0, color));
        }
    }

    /// Where one age ends and the next begins.
    fn border(system: &System, next: usize) -> Vec2 {
        let (inside, outside) = (&system.rings[next - 1], &system.rings[next]);
        let room = (outside.path.axes - inside.path.axes).min_elem() - inside.radius - outside.radius;
        // Names hang below the bodies, so there is less room outside them.
        let share = (inside.radius + room * 0.6) / (outside.path.axes - inside.path.axes).min_elem().max(1.0);
        inside.path.axes + (outside.path.axes - inside.path.axes) * share.clamp(0.3, 0.8)
    }

    /// Lighter glass under every age, so the center reads as now.
    fn zones(&self, painter: &Painter, system: &System, view: View, opacity: f32) {
        if opacity <= 0.01 || view.zoom > 12.0 {
            return;
        }
        for mark in system.marks.iter().skip(1) {
            let axes = Self::border(system, mark.0) * view.zoom;
            let color = mix(self.accent.color(), Color32::WHITE, 0.5).gamma_multiply(0.045 * opacity);
            paint::zone(painter, view.center, axes, color);
            let edge = Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.07 * opacity));
            painter.add(egui::Shape::closed_line(paint::ellipse(view.center, axes), edge));
        }
    }

    /// Names the ages on both sides of every border. Words step aside when a
    /// game comes by.
    fn marks(&self, painter: &Painter, sky: &Sky, system: &System, spin: f64, view: View, opacity: f32) {
        if system.marks.len() < 2 || opacity <= 0.01 {
            return;
        }
        // Where everything is, and half the width of its name.
        let bodies: Vec<(Pos2, f32, f32)> = (0..system.lit)
            .filter(|index| system.ring(*index).is_none_or(|ring| ring.radius * view.zoom > 5.0))
            .map(|index| {
                let seat = system.seat(index, spin, sky.now);
                let room = system.ring(index).map_or(0.0, |ring| ring.spacing() * view.zoom);
                let name = if room < 90.0 { 0.0 } else { (room / 2.0).min(48.0) };
                (view.center + seat.offset * view.zoom, seat.radius * view.zoom, name)
            })
            .collect();
        let clearance = |at: Pos2, half: Vec2| {
            let distance = |(center, radius, name): &(Pos2, f32, f32)| {
                let away = *center - at;
                let icon = (away.x.abs() - half.x - radius).max(away.y.abs() - half.y - radius);
                if *name == 0.0 {
                    return icon;
                }
                // Names hang below the bodies.
                let below = (away.y + radius + 15.0).abs() - 8.0;
                icon.min((away.x.abs() - half.x - name).max(below - half.y))
            };
            bodies.iter().map(distance).fold(f32::MAX, f32::min)
        };
        // Where every age begins and ends, from the center outward.
        let mut edges = vec![system.seat(0, spin, sky.now).radius * view.zoom];
        edges.extend(system.marks.iter().skip(1).map(|mark| Self::border(system, mark.0).x * view.zoom));
        edges.extend(system.rings.last().map(|ring| (ring.path.axes.x + ring.radius) * view.zoom));
        for (number, pair) in system.marks.windows(2).enumerate() {
            let border = edges[number + 1];
            // The one inside is only needed once, next to the center.
            for (text, inward) in [(pair[0].1, 1.0), (pair[1].1, -1.0)].into_iter().skip(number.min(1)) {
                let color = mix(theme::TEXT_SOFT, self.accent.color(), 0.4);
                let galley = paint::fitted(painter, text, body(12.0), color, 200.0);
                let half = galley.size() / 2.0;
                let own = if inward > 0.0 { border - edges[number] } else { edges[number + 2] - border };
                if own < galley.size().x + 12.0 {
                    continue;
                }
                let mut left = 1.0;
                // On the left, or on the right while something is in the way.
                for side in [-1.0, 1.0] {
                    let at = view.center + vec2(side * (border - inward * (half.x + 6.0)), 0.0);
                    if !painter.clip_rect().contains(at) {
                        continue;
                    }
                    let shown = left * smoothstep(-1.0, 6.0, clearance(at, half));
                    left -= shown;
                    if shown > 0.01 {
                        let text = egui::epaint::TextShape::new(at - half, galley.clone(), theme::TEXT);
                        painter.add(text.with_opacity_factor(shown * opacity));
                    }
                }
            }
        }
    }

    /// Light behind games that were active in the last day, and behind any
    /// that are on their way in.
    #[expect(clippy::too_many_arguments, reason = "everything one system depends on")]
    fn trails(
        &self,
        painter: &Painter,
        sky: &Sky,
        system: &System,
        spin: f64,
        view: View,
        opacity: f32,
        platform: &dyn Platform,
    ) {
        if opacity <= 0.01 || system.marks.is_empty() {
            return;
        }
        let place = |index: usize, spin: f64, now: f64| {
            let seat = system.seat(index, spin, now);
            view.center + seat.offset * view.zoom
        };
        let rising = system.rising(sky.now);
        for node in rising {
            let Some(index) = system.position(node) else { continue };
            let Node::Game(id) = node else { continue };
            let points: Vec<Pos2> = (0..22).map(|step| place(index, spin, sky.now - f64::from(step) * 0.035)).collect();
            let width = system.seat(index, spin, sky.now).radius * view.zoom * 1.7;
            paint::trail(painter, &points, width, self.store.light(id).gamma_multiply(opacity * 0.8));
        }
        let now = platform.clock().now_ms();
        for (index, node) in system.nodes.iter().enumerate().take(80) {
            let Node::Game(id) = node else { continue };
            let Some(age) = self.store.game(id).and_then(crate::model::Game::active_at).map(|at| now - at) else {
                break;
            };
            let fresh = 1.0 - (age as f32 / crate::format::DAY as f32).clamp(0.0, 1.0);
            let Some(ring) = system.ring(index).filter(|_| fresh > 0.0) else { break };
            if rising.contains(node) {
                continue;
            }
            // As long as its orbit has room, and longer the more recent it is.
            let reach = (ring.spacing() * 0.62).min(ring.radius * 4.2) * (0.45 + 0.55 * fresh);
            let seconds = f64::from(reach / ring.path.length / ring.pace);
            let points: Vec<Pos2> =
                (0..12).map(|step| place(index, spin - seconds * f64::from(step) / 11.0, sky.now)).collect();
            let light = self.store.light(id).gamma_multiply(opacity * (0.35 + 0.45 * fresh));
            paint::trail(painter, &points, ring.radius * view.zoom * 1.5, light);
        }
    }

    /// The bodies around the one being zoomed into.
    #[expect(clippy::too_many_arguments, reason = "everything one system depends on")]
    fn moons(
        &mut self,
        painter: &Painter,
        sky: &Sky,
        system: &System,
        spin: f64,
        view: View,
        opacity: f32,
        platform: &dyn Platform,
        hits: &mut Vec<Hit>,
        labels: &mut Vec<Label>,
    ) {
        for (index, node) in system.nodes.iter().enumerate() {
            let seat = system.seat(index, spin, sky.now);
            let (center, radius) = (view.center + seat.offset * view.zoom, seat.radius * view.zoom);
            if !painter.clip_rect().expand(radius + 30.0).contains(center) {
                continue;
            }
            let room = system.ring(index).map_or(Vec2::ZERO, |ring| vec2(ring.spacing().min(200.0), ring.gap));
            let swell = self.swell.get(node).copied().unwrap_or(0.0);
            let body = Body { node, center, radius, opacity, open: 0.0, swell, lit: true, room: room * view.zoom };
            self.body(painter, &body, sky, platform, labels);
            if opacity > 0.6 {
                hits.push(Hit { node: node.clone(), center, radius, inner: true });
            }
        }
    }

    /// The disc of the place that fills the view, with its page.
    #[expect(clippy::too_many_arguments, reason = "everything one page depends on")]
    fn current_disc(
        &mut self,
        ui: &mut Ui,
        painter: &Painter,
        node: &Node,
        view: View,
        fraction: f32,
        sky: &Sky,
        platform: &dyn Platform,
    ) {
        let radius = sky.page(node) * view.zoom;
        let quiet = 1.0 - smoothstep(0.06, 0.4, fraction);
        if radius > sky.stage.size().length() * 0.9 {
            self.horizon(painter, node, view, sky, 1.0);
            return;
        }
        let face = describe::face(&self.store, platform.clock(), node);
        let card = describe::card(&self.store, platform.clock(), node);
        self.surface(painter, node, &face, &card, view.center, radius, 1.0, sky, 1.0);
        if quiet > 0.0 {
            let nearing = self.camera.nearing().is_some();
            let live = !nearing && !self.camera.traveling();
            let full = view.zoom.ln() >= sky.extra(node) - 0.01;
            self.page(ui, node, view.center, radius, Look { opacity: quiet, live, full }, sky.stage, platform);
        }
    }

    /// A disc so close that only its edge is on screen.
    fn horizon(&self, painter: &Painter, node: &Node, view: View, sky: &Sky, opacity: f32) {
        let radius = sky.page(node) * view.zoom;
        let toward = sky.stage.center() - view.center;
        let distance = toward.length();
        let reach = sky.stage.size().length();
        if distance - radius > reach || radius < 1.0 {
            return;
        }
        let near = toward.y.atan2(toward.x);
        let color = mix(theme::LINE_STRONG, self.accent.color(), 0.3).gamma_multiply(opacity * 0.8);
        paint::orbit(painter, view.center, Vec2::splat(radius), Some(near), sky.stage, Stroke::new(1.5, color));
    }

    /// The disc itself: its picture, light and edge.
    #[expect(clippy::too_many_arguments, reason = "everything one disc depends on")]
    fn surface(
        &mut self,
        painter: &Painter,
        node: &Node,
        face: &Face,
        card: &Card,
        center: Pos2,
        radius: f32,
        open: f32,
        sky: &Sky,
        opacity: f32,
    ) {
        let tone = card.tone.color(self.accent);
        let quiet = matches!(card.tone, Tone::Quiet | Tone::Good);
        let mut painter = painter.clone();
        painter.multiply_opacity(opacity);
        let painter = &painter;
        let light = match face {
            Face::Game { id, .. } => self.store.light(id),
            Face::Mark => self.accent.color(),
            _ => tone,
        };
        if radius < 2.6 {
            painter.circle_filled(center, radius.max(0.7), light);
            return;
        }
        if radius > 9.0 {
            paint::shadow(painter, center + vec2(0.0, radius * 0.1), radius, 0.42 * (1.0 - open));
        }
        if radius > 26.0 && matches!(face, Face::Mark | Face::Game { .. }) {
            let strength = if matches!(face, Face::Mark) { 0.34 } else { 0.07 + 0.17 * open };
            paint::glow(painter, center, radius * lerp(2.0, 1.6, open), light, strength);
        }
        // Bodies without a picture are glass.
        let (first, second) = self.accent.deep();
        let mut top = mix(mix(theme::RAISED, first, 0.16), mix(theme::SURFACE, first, 0.2), open);
        let mut bottom = mix(theme::SURFACE, mix(theme::BACKGROUND, second, 0.09), open);
        match face {
            Face::Game { id, .. } => {
                let (first, second) = theme::game_colors(id);
                top = mix(first, mix(theme::SURFACE, light, 0.34), open);
                bottom = mix(second, mix(theme::SURFACE, light, 0.05), open);
            }
            Face::Mark => {
                top = mix(first, mix(theme::SURFACE, first, 0.34), open);
                bottom = mix(second, mix(theme::SURFACE, second, 0.08), open);
            }
            _ => {}
        }
        paint::disc(painter, center, radius, top, bottom);
        if let Face::Game { id, picture: true, .. } = face
            && radius >= PICTURE
        {
            self.store.want(Key::Cover(id.clone()), false);
            if radius > 84.0 {
                self.store.want(Key::Art(id.clone()), false);
            }
            let texture = self.store.art.get(id).filter(|_| radius > 72.0).or_else(|| self.store.covers.get(id));
            if let Some(texture) = texture {
                // Behind a page only the upper edge keeps its picture.
                paint::round_picture(painter, center, radius - 0.5, texture, |height| {
                    let paged = lerp(0.62, 0.08, smoothstep(-1.0, -0.2, height));
                    lerp(1.0, paged, open)
                });
            }
        }
        // A thin edge that catches the light. Color on it always means something.
        let width = (radius * 0.04).clamp(1.0, 2.0);
        let edge = Color32::WHITE.gamma_multiply(lerp(0.2, 0.12, open));
        painter.circle_stroke(center, radius - width / 2.0, Stroke::new(width, edge));
        if let Node::Game(id) = node {
            let share = describe::uploaded(&self.store, id);
            let ring = radius + 3.0 + width;
            if card.tone == Tone::Warn {
                painter.circle_stroke(center, ring, Stroke::new(width, tone.gamma_multiply(0.9)));
            } else if card.tone == Tone::Accent && radius > 7.0 {
                painter.circle_stroke(center, ring, Stroke::new(width, theme::LINE_STRONG.gamma_multiply(0.8)));
                let line = arc(center, Vec2::splat(ring), -PI / 2.0, -PI / 2.0 + TAU * share.max(0.04));
                painter.line(line, Stroke::new(width + 0.5, tone));
            }
        } else if matches!(node, Node::Place(Place::Library)) {
            self.core_edge(painter, center, radius, sky);
        } else if !quiet {
            painter.circle_stroke(center, radius, Stroke::new(width.min(1.6), tone.gamma_multiply(0.55)));
        }
    }

    /// The center breathes, and shows how far a sync has come.
    fn core_edge(&self, painter: &Painter, center: Pos2, radius: f32, sky: &Sky) {
        let accent = self.accent.color();
        if !self.store.syncing() {
            return;
        }
        let ring = Vec2::splat(radius + 6.0);
        painter.circle_stroke(center, radius + 6.0, Stroke::new(2.0, theme::LINE_STRONG));
        let (from, share) = match self.store.progress.values {
            Some((done, total)) => (-PI / 2.0, (done / total) as f32),
            None => ((sky.now * 2.4 % f64::from(TAU)) as f32, 0.22),
        };
        painter.line(arc(center, ring, from, from + TAU * share.max(0.02)), Stroke::new(3.0, accent));
    }

    fn body(&mut self, painter: &Painter, body: &Body, sky: &Sky, platform: &dyn Platform, labels: &mut Vec<Label>) {
        let opacity = body.opacity * if body.lit { 1.0 } else { 0.34 };
        // Tiny bodies grow enough under the pointer to be recognized.
        let grown = (body.radius * 1.14).min(body.radius + 6.0).max(18.0_f32.min(body.radius + 16.0));
        let radius = lerp(body.radius, grown, smoothstep(0.0, 1.0, body.swell) * (1.0 - body.open));
        let clock = platform.clock();
        if radius < 2.6 && body.swell <= 0.0 {
            // Dust: thousands of these must stay cheap.
            let color = match body.node {
                Node::Game(id) => self.store.light(id),
                _ => theme::TEXT_FAINT,
            };
            painter.circle_filled(body.center, radius.max(0.8), color.gamma_multiply(opacity));
            return;
        }
        let face = describe::face(&self.store, clock, body.node);
        let card = describe::card(&self.store, clock, body.node);
        self.surface(painter, body.node, &face, &card, body.center, radius, body.open, sky, opacity);
        let fade = opacity * (1.0 - smoothstep(0.0, 0.7, body.open));
        if fade > 0.01 {
            self.draw_face(painter, body.node, &face, &card, body.center, radius, fade);
        }
        if body.swell > 0.0 {
            let ring = Stroke::new(1.5, self.accent.color().gamma_multiply(body.swell * fade));
            painter.circle_stroke(body.center, radius + 6.0 - 2.0 * body.swell, ring);
        }
        let named =
            smoothstep(10.0, 14.0, radius) * smoothstep(84.0, 96.0, body.room.x) * smoothstep(16.0, 18.5, body.room.y);
        let opacity = (opacity * (1.0 - smoothstep(0.0, 0.35, body.open))) * named.max(body.swell);
        // The center has its name inside.
        if opacity > 0.01 && *body.node != Node::Place(Place::Library) {
            labels.push(Label { center: body.center, radius, card, opacity, room: body.room, swell: body.swell });
        }
    }

    /// What an icon shows in the middle.
    #[expect(clippy::too_many_arguments, reason = "everything one icon depends on")]
    fn draw_face(
        &self,
        painter: &Painter,
        node: &Node,
        face: &Face,
        card: &Card,
        center: Pos2,
        radius: f32,
        opacity: f32,
    ) {
        let tone = card.tone.color(self.accent);
        let strong = mix(theme::TEXT, tone, 0.2).gamma_multiply(opacity);
        let write = |at: Pos2, text: &str, font, color| {
            painter.text(at, Align2::CENTER_CENTER, text, font, color);
        };
        match face {
            Face::Mark => {
                let white = Color32::WHITE.gamma_multiply(opacity);
                let lines = radius > 40.0;
                let rise = if lines { radius * 0.3 } else { 0.0 };
                paint::mark(painter, center - vec2(0.0, rise), radius * 0.34, white);
                if lines {
                    let size = (radius * 0.23).clamp(12.0, 20.0);
                    let games = crate::format::count(self.store.games.len() as u64, "game");
                    write(center + vec2(0.0, radius * 0.22), &games, bold(size), white);
                    let (_, cloud) = describe::cloud_state(&self.store);
                    let color = Color32::WHITE.gamma_multiply(opacity * 0.86);
                    write(
                        center + vec2(0.0, radius * 0.22 + size * 1.15),
                        &cloud,
                        body((size * 0.66).max(11.0)),
                        color,
                    );
                }
            }
            Face::Game { id, initials, .. } => {
                if radius > 7.0 && !self.store.covers.contains_key(id) {
                    write(center, initials, bold(radius * 0.78), Color32::WHITE.gamma_multiply(opacity * 0.92));
                }
                if card.tone == Tone::Warn && radius > 13.0 && matches!(node, Node::Game(_)) {
                    let at = center + vec2(0.72, -0.72) * radius;
                    let size = (radius * 0.26).clamp(6.0, 11.0);
                    painter.circle_filled(at, size + 1.5, theme::BACKGROUND.gamma_multiply(opacity));
                    painter.circle_filled(at, size, theme::WARN.gamma_multiply(opacity));
                    write(at, "!", bold(size * 1.6), theme::BACKGROUND.gamma_multiply(opacity));
                }
            }
            Face::Icon(shape) => icon::draw(painter, *shape, center, radius * 0.46, strong),
            Face::Text(large, small) => {
                if radius < 9.0 {
                    painter.circle_filled(center, radius * 0.3, tone.gamma_multiply(opacity));
                } else if small.is_empty() || radius < 15.0 {
                    let size = radius * if large.chars().count() > 2 { 0.66 } else { 0.95 };
                    write(center, large, bold(size.min(22.0) * 0.92), strong);
                } else {
                    let size = (radius * 0.78).min(30.0);
                    write(center - vec2(0.0, radius * 0.16), large, bold(size), strong);
                    let soft = mix(theme::TEXT_FAINT, tone, 0.4).gamma_multiply(opacity);
                    write(center + vec2(0.0, radius * 0.48), small, body((radius * 0.36).clamp(7.0, 13.0)), soft);
                }
            }
        }
    }

    /// The name under a body. More lines appear as there is room for them.
    fn label(&self, painter: &Painter, label: &Label, stage: Rect) {
        let Label { card, .. } = label;
        let name = if card.brief.is_empty() { &card.title } else { &card.brief };
        let mut lines = vec![(name.clone(), body(13.0), theme::TEXT)];
        if label.swell > 0.0 && !card.brief.is_empty() {
            lines[0].0.clone_from(&card.title);
        }
        let tone = match card.tone {
            Tone::Quiet | Tone::Good => theme::TEXT_FAINT,
            tone => mix(tone.color(self.accent), theme::TEXT_SOFT, 0.25),
        };
        if !card.status.is_empty() {
            lines.push((card.status.clone(), body(12.0), tone));
        }
        for (what, value) in &card.facts {
            lines.push((format!("{what}  {value}"), body(12.0), theme::TEXT_FAINT));
        }
        if !card.note.is_empty() {
            lines.push((card.note.clone(), body(12.0), theme::TEXT_SOFT));
        }
        const LINE: f32 = 16.0;
        let hovered = label.swell > 0.0;
        let fits = (label.room.y - 6.0) / LINE;
        let width = if hovered { 230.0 } else { (label.room.x - 10.0).clamp(20.0, 250.0) };
        let mut top = label.center.y + label.radius + 7.0;
        let shown = |index: usize| {
            let roomy = if index == 0 { 1.0 } else { smoothstep(0.7, 1.0, fits - index as f32) };
            label.opacity * roomy.max(label.swell)
        };
        let galleys: Vec<_> = lines
            .iter()
            .enumerate()
            .map(|(index, line)| (line, shown(index)))
            .take_while(|(_, opacity)| *opacity > 0.01)
            .map(|((text, font, color), opacity)| {
                let galley = paint::fitted(painter, text, font.clone(), *color, width);
                (galley, opacity)
            })
            .collect();
        let widest = galleys.iter().map(|(galley, _)| galley.size().x).fold(0.0, f32::max);
        let height = galleys.len() as f32 * LINE;
        if hovered && top + height + 8.0 > stage.bottom() {
            top = label.center.y - label.radius - height - 10.0;
        }
        let half = widest / 2.0 + 10.0;
        let center = if hovered && stage.width() > half * 2.0 {
            label.center.x.clamp(stage.left() + half, stage.right() - half)
        } else {
            label.center.x
        };
        if hovered {
            let plate = Rect::from_center_size(pos2(center, top + height / 2.0), vec2(half * 2.0 + 8.0, height + 12.0));
            let fill = theme::SURFACE.gamma_multiply(0.97 * label.swell);
            let edge = Stroke::new(1.0, theme::LINE_STRONG.gamma_multiply(label.swell * 0.8));
            painter.rect(plate, 12.0, fill, edge, StrokeKind::Outside);
        }
        for (index, (galley, opacity)) in galleys.into_iter().enumerate() {
            let at = pos2(center - galley.size().x / 2.0, top + index as f32 * LINE);
            painter.add(
                egui::epaint::TextShape::new(at, galley, theme::TEXT).with_opacity_factor(opacity.clamp(0.0, 1.0)),
            );
        }
    }

    /// Dots that travel to R2 while backups upload.
    fn traffic(&self, painter: &Painter, sky: &Sky, system: &System, spin: f64, view: View, opacity: f32) {
        if !self.store.syncing() || self.store.progress.phase != "uploading" || opacity <= 0.01 {
            return;
        }
        let Some(index) = system.position(&Node::Place(Place::Cloud)) else { return };
        let to = view.center + system.seat(index, spin, sky.now).offset * view.zoom;
        for dot in 0..4 {
            let share = ((sky.now * 0.8 + f64::from(dot) / 4.0) % 1.0) as f32;
            let light = (share * PI).sin() * opacity;
            let at = view.center + (to - view.center) * share;
            painter.circle_filled(at, 2.6, self.accent.color().gamma_multiply(light));
        }
    }

    /// A ring of light around games that were just backed up or restored.
    fn waves(&self, painter: &Painter, hits: &[Hit], sky: &Sky) {
        for (game, at) in &self.store.news {
            let age = ((sky.now - at) / WAVE) as f32;
            if !(0.0..1.0).contains(&age) {
                continue;
            }
            let node = Node::Game(game.clone());
            let here = self.here.filter(|_| *self.camera.current() == node);
            let hit = hits.iter().find(|hit| hit.node == node).map(|hit| (hit.center, hit.radius));
            let Some((center, radius)) = here.or(hit) else { continue };
            for ring in 0..2 {
                let age = age * 1.5 - ring as f32 * 0.3;
                if (0.0..1.0).contains(&age) {
                    let color = self.accent.color().gamma_multiply((1.0 - age).powi(2) * 0.8);
                    painter.circle_stroke(center, radius + 4.0 + 46.0 * age, Stroke::new(2.0, color));
                }
            }
        }
    }

    /// Helps with the first game, or says why there are none to see.
    fn no_games(&mut self, ui: &mut Ui, sky: &Sky) {
        if !self.store.games.is_empty() || *self.camera.current() != Node::Home || self.camera.nearing().is_some() {
            return;
        }
        let (title, text) = describe::empty_text(&self.store, &Node::Home);
        let failed = self.store.failure(&Key::Games).is_some();
        let middle = pos2(sky.stage.center().x, lerp(sky.stage.center().y, sky.stage.bottom(), 0.66));
        let area = Rect::from_center_size(middle, vec2(sky.stage.width().min(380.0), 130.0));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("no games")
                .max_rect(area)
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        child.label(egui::RichText::new(title).font(bold(18.0)).color(theme::TEXT));
        child.label(egui::RichText::new(text).color(theme::TEXT_SOFT));
        let buttons = if failed {
            vec![describe::Button::new("Try again", describe::Act::Retry)]
        } else if self.store.loaded(&Key::Games) {
            vec![describe::scan_button(&self.store), describe::add_game_button()]
        } else {
            Vec::new()
        };
        for item in buttons {
            if paint::button(&mut child, &item, self.accent) {
                self.asks.push(crate::forms::Ask::Act(item.act));
            }
        }
    }
}
