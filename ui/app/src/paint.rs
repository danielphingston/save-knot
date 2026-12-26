//! Drawing helpers shared by bodies, pages and bars.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use egui::epaint::{Mesh, Vertex};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, TextureHandle, Vec2, pos2, vec2};

use crate::describe::{Button, Weight};
use crate::icon::arc;
use crate::theme::{self, Accent, Tone, body, mix};

/// Draws one line of text, shortened with "…" when it does not fit.
pub fn line(painter: &Painter, at: Pos2, anchor: Align2, width: f32, text: &str, font: FontId, color: Color32) -> Rect {
    if width < 6.0 || text.is_empty() {
        return Rect::from_min_size(at, Vec2::ZERO);
    }
    let galley = fitted(painter, text, font, color, width);
    let rect = anchor.anchor_size(at, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// One line of text, shortened with "…" to fit `width`.
pub fn fitted(painter: &Painter, text: &str, font: FontId, color: Color32, width: f32) -> Arc<egui::Galley> {
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.wrap = TextWrapping { max_width: width, max_rows: 1, break_anywhere: true, ..TextWrapping::default() };
    painter.layout_job(job)
}

pub fn tone_dot(painter: &Painter, at: Pos2, color: Color32) {
    painter.circle_filled(at, 3.0, color);
}

/// A round picture, cut from the middle of `texture`. `light` gives the
/// brightness at a height from -1 at the top to 1 at the bottom.
pub fn round_picture(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    texture: &TextureHandle,
    light: impl Fn(f32) -> f32,
) {
    const RINGS: u32 = 4;
    let size = texture.resolution_vec2();
    if size.min_elem() < 1.0 {
        return;
    }
    let half = Vec2::splat(size.min_elem()) / size / 2.0;
    let segments = (radius.sqrt() * 9.0).clamp(20.0, 96.0) as u32;
    let mut mesh = Mesh::with_texture(texture.id());
    let mut vertex = |at: Vec2, out: f32, solid: f32| {
        mesh.vertices.push(Vertex {
            pos: center + at * out,
            uv: pos2(0.5, 0.5) + at * half,
            color: Color32::WHITE.gamma_multiply((light(at.y) * solid).clamp(0.0, 1.0)),
        });
    };
    vertex(Vec2::ZERO, 0.0, 1.0);
    let point = |segment: u32| {
        let (sin, cos) = (segment as f32 / segments as f32 * TAU).sin_cos();
        vec2(cos, sin)
    };
    for ring in 1..=RINGS {
        for segment in 0..segments {
            vertex(point(segment) * (ring as f32 / RINGS as f32), radius, 1.0);
        }
    }
    // One faint pixel around it, so the edge is smooth.
    for segment in 0..segments {
        vertex(point(segment), radius + 1.0, 0.0);
    }
    for segment in 0..segments {
        let next = (segment + 1) % segments;
        mesh.add_triangle(0, 1 + segment, 1 + next);
        for ring in 0..RINGS {
            let (inner, outer) = (1 + ring * segments, 1 + (ring + 1) * segments);
            mesh.add_triangle(inner + segment, outer + segment, outer + next);
            mesh.add_triangle(inner + segment, outer + next, inner + next);
        }
    }
    painter.add(mesh);
}

/// A disc whose color changes from `top` to `bottom`.
pub fn disc(painter: &Painter, center: Pos2, radius: f32, top: Color32, bottom: Color32) {
    let segments = (radius.sqrt() * 9.0).clamp(12.0, 128.0) as u32;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, mix(top, bottom, 0.5));
    for (out, solid) in [(radius, true), (radius + 1.0, false)] {
        for segment in 0..segments {
            let (sin, cos) = (segment as f32 / segments as f32 * TAU).sin_cos();
            let color = if solid { mix(top, bottom, (sin + 1.0) / 2.0) } else { Color32::TRANSPARENT };
            mesh.colored_vertex(center + vec2(cos, sin) * out, color);
        }
    }
    fan(&mut mesh, segments);
    painter.add(mesh);
}

/// Light that fades to nothing at `radius`. It adds to what is behind it.
pub fn glow(painter: &Painter, center: Pos2, radius: f32, color: Color32, strength: f32) {
    if strength <= 0.003 || radius < 1.0 {
        return;
    }
    const SEGMENTS: u32 = 48;
    let light = |amount: f32| {
        let color = color.gamma_multiply(amount.clamp(0.0, 1.0));
        Color32::from_rgba_premultiplied(color.r(), color.g(), color.b(), 0)
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, light(strength));
    for (out, amount) in [(0.45, strength * 0.36), (1.0, 0.0)] {
        for segment in 0..SEGMENTS {
            let (sin, cos) = (segment as f32 / SEGMENTS as f32 * TAU).sin_cos();
            mesh.colored_vertex(center + vec2(cos, sin) * radius * out, light(amount));
        }
    }
    fan(&mut mesh, SEGMENTS);
    painter.add(mesh);
}

/// Joins a center vertex and two rings of vertices around it.
fn fan(mesh: &mut Mesh, segments: u32) {
    for segment in 0..segments {
        let next = (segment + 1) % segments;
        let (inner, outer) = (1 + segment, 1 + segments + segment);
        let (inner_next, outer_next) = (1 + next, 1 + segments + next);
        mesh.add_triangle(0, inner, inner_next);
        mesh.add_triangle(inner, outer, outer_next);
        mesh.add_triangle(inner, outer_next, inner_next);
    }
}

/// A whole ellipse. Its last point is not its first, which would leave a mark.
pub fn ellipse(center: Pos2, axes: Vec2) -> Vec<Pos2> {
    let mut points = arc(center, axes, 0.0, TAU);
    points.pop();
    points
}

/// An orbit. Close up, only the part near `near` (an angle) is drawn.
pub fn orbit(painter: &Painter, center: Pos2, axes: Vec2, near: Option<f32>, stage: Rect, stroke: Stroke) {
    if stroke.color.a() == 0 || axes.min_elem() < 2.0 {
        return;
    }
    let reach = stage.size().length();
    let half = near.map_or(PI, |_| (reach * 1.3 / axes.min_elem()).min(PI));
    if half >= PI {
        if axes.max_elem() < reach * 12.0 {
            painter.add(egui::Shape::closed_line(ellipse(center, axes), stroke));
        }
        return;
    }
    let near = near.unwrap_or(0.0);
    let steps = 90;
    let points = (0..=steps).map(|step| {
        let angle = near + half * (step as f32 / steps as f32 * 2.0 - 1.0);
        center + vec2(axes.x * angle.cos(), axes.y * angle.sin())
    });
    painter.line(points.collect(), stroke);
}

/// The space behind everything: dark glass with soft light from the accent.
pub fn backdrop(painter: &Painter, window: Rect, depth: f32, turn: f32, accent: Accent) {
    let mut mesh = Mesh::default();
    let (top, bottom) = (mix(theme::BACKGROUND, accent.deep().0, 0.05), theme::BACKGROUND);
    for (at, color) in [
        (window.left_top(), top),
        (window.right_top(), mix(top, bottom, 0.4)),
        (window.right_bottom(), mix(bottom, accent.deep().1, 0.05)),
        (window.left_bottom(), bottom),
    ] {
        mesh.colored_vertex(at, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
    let reach = window.size().length() * 0.5;
    for (color, angle, share, strength) in
        [(accent.deep().0, 3.75, 0.92, 0.17), (accent.second(), 0.62, 1.0, 0.06), (accent.color(), 5.5, 1.0, 0.035)]
    {
        let (sin, cos) = (angle + turn * 2.0 + depth * 0.05).sin_cos();
        let at = window.center() + vec2(cos * window.width(), sin * window.height()) * 0.5 * share;
        glow(painter, at, reach * 1.05, color, strength);
    }
}

/// A soft shadow around a disc.
pub fn shadow(painter: &Painter, center: Pos2, radius: f32, strength: f32) {
    const SEGMENTS: u32 = 40;
    let dark = |amount: f32| Color32::from_black_alpha((amount * 255.0) as u8);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, dark(strength));
    for (out, amount) in [(0.92, strength), (1.42, 0.0)] {
        for segment in 0..SEGMENTS {
            let (sin, cos) = (segment as f32 / SEGMENTS as f32 * TAU).sin_cos();
            mesh.colored_vertex(center + vec2(cos, sin) * radius * out, dark(amount));
        }
    }
    fan(&mut mesh, SEGMENTS);
    painter.add(mesh);
}

/// A filled ellipse.
pub fn zone(painter: &Painter, center: Pos2, axes: Vec2, color: Color32) {
    painter.add(egui::Shape::convex_polygon(ellipse(center, axes), color, Stroke::NONE));
}

/// A line that fades to nothing at its end and gets thinner on the way.
pub fn trail(painter: &Painter, points: &[Pos2], width: f32, color: Color32) {
    let steps = points.len().saturating_sub(1);
    if steps == 0 {
        return;
    }
    let mut mesh = Mesh::default();
    for (index, at) in points.iter().enumerate() {
        let left = 1.0 - index as f32 / steps as f32;
        let along = points[(index + 1).min(steps)] - points[index.saturating_sub(1)];
        let side = along.normalized().rot90() * width * 0.5 * (0.15 + 0.85 * left);
        let solid = color.gamma_multiply(left * left);
        mesh.colored_vertex(*at - side, solid);
        mesh.colored_vertex(*at + side, solid);
        if index < steps {
            let next = index as u32 * 2;
            mesh.add_triangle(next, next + 1, next + 2);
            mesh.add_triangle(next + 1, next + 3, next + 2);
        }
    }
    painter.add(mesh);
}

/// Stars that stream outward as the zoom deepens, so depth stays visible even
/// over empty space.
pub fn stars(painter: &Painter, stage: Rect, depth: f32, turn: f32) {
    const COUNT: u32 = 120;
    let reach = stage.size().length() * 0.56;
    for star in 0..COUNT {
        let noise = |salt: u32| {
            let mut mixed = (star * 8 + salt).wrapping_mul(0x9E37_79B1);
            for _ in 0..2 {
                mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x85EB_CA6B);
            }
            ((mixed ^ (mixed >> 16)) >> 12) as f32 / (1 << 20) as f32
        };
        let speed = 0.16 + 0.3 * noise(3);
        let phase = (noise(1) + depth * speed).rem_euclid(1.0);
        let angle = noise(2) * TAU + turn * (0.3 + speed);
        let distance = reach * (phase * 3.0 - 3.0).exp();
        let at = stage.center() + vec2(angle.cos(), angle.sin()) * distance;
        if !stage.contains(at) {
            continue;
        }
        let light = (phase * PI).sin().max(0.0) * (0.16 + 0.6 * noise(5).powi(3));
        let size = 0.7 + 1.1 * noise(4).powi(3);
        let color = mix(theme::TEXT, theme::TEXT_FAINT, noise(6)).gamma_multiply(light);
        painter.rect_filled(Rect::from_center_size(at, Vec2::splat(size * 1.6)), size, color);
    }
}

/// How wide a row of widgets is when it does not have to wrap.
pub fn natural_width(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    add: impl FnOnce(&mut egui::Ui),
) -> f32 {
    let room = ui.available_rect_before_wrap();
    let endless = Rect::from_min_size(room.min, vec2(4000.0, 200.0));
    let measure = egui::UiBuilder::new().id_salt((salt, "size")).max_rect(endless).sizing_pass().invisible();
    let mut trial = ui.new_child(measure.layout(egui::Layout::left_to_right(egui::Align::Center)));
    add(&mut trial);
    trial.min_rect().width()
}

/// Lays a row of widgets out from left to right, centered. They are measured
/// first, so the row sits still while its page grows.
pub fn centered(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    mut add: impl FnMut(&mut egui::Ui),
) {
    let room = ui.available_width();
    let width = natural_width(ui, salt, &mut add);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        if width < room {
            let gap = ui.spacing().item_spacing.x;
            ui.add_space((room - width) / 2.0);
            ui.spacing_mut().item_spacing.x = gap;
        }
        add(ui);
    });
}

pub fn progress(painter: &Painter, rect: Rect, values: Option<(f64, f64)>, accent: Accent, time: f64) {
    painter.rect_filled(rect, 2.0, theme::RAISED);
    let bar = match values {
        Some((done, total)) => Rect::from_min_size(rect.min, vec2(rect.width() * (done / total) as f32, rect.height())),
        None => {
            let width = rect.width() * 0.25;
            let travel = (rect.width() - width) * (0.5 + 0.5 * (time * 2.0).sin() as f32);
            Rect::from_min_size(rect.min + vec2(travel, 0.0), vec2(width, rect.height()))
        }
    };
    painter.rect_filled(bar, 2.0, accent.color());
}

/// The interlaced loops of the SaveKnot mark.
pub fn mark(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
    let stroke = Stroke::new(1.8, color);
    let points = |phase: f32| {
        (0..=24)
            .map(|step| {
                let t = step as f32 / 24.0 * std::f32::consts::TAU;
                center + vec2((t + phase).sin() * radius, (2.0 * t).sin() * radius * 0.55)
            })
            .collect::<Vec<_>>()
    };
    painter.line(points(0.0), stroke);
    painter.circle_stroke(center, radius * 0.42, stroke);
}

/// Buttons and chips are round at the ends.
pub const PILL: f32 = 15.0;

fn face(button: &Button, accent: Accent) -> egui::Button<'static> {
    let (fill, text, stroke) = match button.weight {
        Weight::Primary => (accent.deep().0, Color32::WHITE, Stroke::NONE),
        Weight::Plain => (theme::RAISED, theme::TEXT, Stroke::new(1.0, theme::LINE_STRONG.gamma_multiply(0.7))),
        Weight::Danger => (Color32::TRANSPARENT, theme::BAD, Stroke::new(1.0, mix(theme::LINE, theme::BAD, 0.45))),
    };
    let font = if button.weight == Weight::Primary { theme::bold(13.5) } else { body(13.5) };
    let text = egui::RichText::new(button.label.clone()).font(font).color(text);
    egui::Button::new(text).fill(fill).stroke(stroke).corner_radius(PILL)
}

/// A button that is only a picture of itself, on a page still opening.
pub fn still_button(ui: &mut egui::Ui, button: &Button, accent: Accent) {
    ui.add_enabled(button.enabled, face(button, accent).sense(egui::Sense::hover()));
}

pub fn button(ui: &mut egui::Ui, button: &Button, accent: Accent) -> bool {
    let response = ui.add_enabled(button.enabled, face(button, accent));
    if ui.is_sizing_pass() {
        return false;
    }
    if response.has_focus() || (response.hovered() && button.enabled) {
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            PILL + 2.0,
            Stroke::new(1.0, accent.color()),
            StrokeKind::Outside,
        );
    }
    let clicked = response.clicked();
    if !button.hint.is_empty() {
        response.on_hover_text(&button.hint).on_disabled_hover_text(&button.hint);
    }
    clicked
}

pub fn status(ui: &mut egui::Ui, tone: Tone, text: &str, accent: Accent) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(8.0, 16.0), egui::Sense::hover());
        tone_dot(ui.painter(), rect.center(), tone.color(accent));
        ui.label(egui::RichText::new(text).color(theme::TEXT));
    });
}

/// A label with its value on the same line.
pub fn fact(ui: &mut egui::Ui, label: &str, value: &str) {
    let width = ui.available_width();
    let height = 20.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
    let used =
        line(ui.painter(), rect.left_center(), Align2::LEFT_CENTER, width * 0.62, label, body(13.0), theme::TEXT_FAINT);
    let left = width - used.width() - 12.0;
    let galley = fitted(ui.painter(), value, body(13.0), theme::TEXT, left);
    let cut = galley.elided;
    let at = rect.right_center() - vec2(galley.size().x, galley.size().y / 2.0);
    ui.painter().galley(at, galley, theme::TEXT);
    ui.painter().hline(rect.x_range(), rect.bottom() + 3.0, Stroke::new(1.0, theme::LINE.gamma_multiply(0.7)));
    if cut {
        response.on_hover_text(value);
    }
}
