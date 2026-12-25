//! Small drawing helpers shared by cards, pages and bars.

use egui::epaint::{Mesh, Vertex};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, TextureHandle, Vec2, pos2, vec2};

use crate::describe::{Button, Weight};
use crate::theme::{self, Accent, Tone, body, mix, mono};

/// Draws one line of text, shortened with "…" when it does not fit.
pub fn line(painter: &Painter, at: Pos2, anchor: Align2, width: f32, text: &str, font: FontId, color: Color32) -> Rect {
    if width < 6.0 || text.is_empty() {
        return Rect::from_min_size(at, Vec2::ZERO);
    }
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.wrap = TextWrapping { max_width: width, max_rows: 1, break_anywhere: true, ..TextWrapping::default() };
    let galley = painter.layout_job(job);
    let rect = anchor.anchor_size(at, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

pub fn tone_dot(painter: &Painter, at: Pos2, color: Color32) {
    painter.circle_filled(at, 3.0, color);
}

/// Corner marks around the card in focus.
pub fn brackets(painter: &Painter, rect: Rect, color: Color32, strength: f32) {
    let length = 9.0_f32.min(rect.height() * 0.3);
    let rect = rect.expand(lerp_out(strength));
    let stroke = Stroke::new(1.5, color.gamma_multiply(strength));
    for (corner, x, y) in [
        (rect.left_top(), 1.0, 1.0),
        (rect.right_top(), -1.0, 1.0),
        (rect.left_bottom(), 1.0, -1.0),
        (rect.right_bottom(), -1.0, -1.0),
    ] {
        painter.line_segment([corner, corner + vec2(length * x, 0.0)], stroke);
        painter.line_segment([corner, corner + vec2(0.0, length * y)], stroke);
    }
}

fn lerp_out(strength: f32) -> f32 {
    8.0 - 4.0 * strength
}

/// Two octaves of "+" marks that trade places as the zoom deepens, so depth
/// stays visible even over empty space.
pub fn grid(painter: &Painter, stage: Rect, depth: f32) {
    const SPACING: f32 = 92.0;
    let phase = (depth * 2.0).rem_euclid(1.0);
    let spacing = SPACING * 2.0_f32.powf(phase);
    let center = stage.center();
    let reach = (stage.size() / 2.0 / (spacing / 2.0)).ceil();
    let color = theme::LINE_STRONG;
    for column in -(reach.x as i32)..=reach.x as i32 {
        for row in -(reach.y as i32)..=reach.y as i32 {
            let coarse = column % 2 == 0 && row % 2 == 0;
            let strength = if coarse { 0.55 } else { 0.55 * phase };
            if strength < 0.03 {
                continue;
            }
            let at = center + vec2(column as f32, row as f32) * spacing / 2.0;
            let stroke = Stroke::new(1.0, color.gamma_multiply(strength));
            painter.line_segment([at - vec2(3.0, 0.0), at + vec2(3.0, 0.0)], stroke);
            painter.line_segment([at - vec2(0.0, 3.0), at + vec2(0.0, 3.0)], stroke);
        }
    }
}

/// A picture that fades into the card toward its left and bottom edges.
pub fn faded_picture(painter: &Painter, area: Rect, texture: &TextureHandle, opacity: f32) {
    let size = texture.resolution_vec2();
    if size.min_elem() < 1.0 || area.width() < 1.0 || area.height() < 1.0 {
        return;
    }
    // Cover the area without stretching, keeping the middle of the picture.
    let scale = (area.width() / size.x).max(area.height() / size.y);
    let shown = area.size() / (size * scale);
    let uv = Rect::from_center_size(pos2(0.5, 0.5), shown);
    let mut mesh = Mesh::with_texture(texture.id());
    const STEPS: u32 = 6;
    for row in 0..=STEPS {
        for column in 0..=STEPS {
            let t = vec2(column as f32, row as f32) / STEPS as f32;
            let fade = crate::camera::smoothstep(0.0, 0.75, t.x) * (1.0 - crate::camera::smoothstep(0.35, 1.0, t.y));
            mesh.vertices.push(Vertex {
                pos: area.min + area.size() * t,
                uv: uv.min + uv.size() * t,
                color: Color32::WHITE.gamma_multiply(fade * opacity),
            });
        }
    }
    let across = STEPS + 1;
    for row in 0..STEPS {
        for column in 0..STEPS {
            let corner = row * across + column;
            mesh.add_triangle(corner, corner + 1, corner + across);
            mesh.add_triangle(corner + 1, corner + across, corner + across + 1);
        }
    }
    painter.add(mesh);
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

fn face(button: &Button, accent: Accent) -> egui::Button<'static> {
    let (fill, text, stroke) = match button.weight {
        Weight::Primary => (accent.color(), theme::BACKGROUND, Stroke::NONE),
        Weight::Plain => (theme::RAISED, theme::TEXT, Stroke::new(1.0, theme::LINE_STRONG)),
        Weight::Danger => (theme::SURFACE, theme::BAD, Stroke::new(1.0, mix(theme::LINE, theme::BAD, 0.45))),
    };
    let font = if button.weight == Weight::Primary { theme::bold(13.5) } else { body(13.5) };
    let text = egui::RichText::new(button.label.clone()).font(font).color(text);
    egui::Button::new(text).fill(fill).stroke(stroke)
}

/// A button that is only a picture of itself, on a page still opening.
pub fn still_button(ui: &mut egui::Ui, button: &Button, accent: Accent) {
    ui.add_enabled(button.enabled, face(button, accent).sense(egui::Sense::hover()));
}

pub fn button(ui: &mut egui::Ui, button: &Button, accent: Accent) -> bool {
    let response = ui.add_enabled(button.enabled, face(button, accent));
    if response.has_focus() || (response.hovered() && button.enabled) {
        ui.painter().rect_stroke(response.rect.expand(2.0), 5.0, Stroke::new(1.0, accent.color()), StrokeKind::Outside);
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
    let height = 19.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
    let used =
        line(ui.painter(), rect.left_center(), Align2::LEFT_CENTER, width * 0.62, label, body(12.5), theme::TEXT_FAINT);
    let left = width - used.width() - 12.0;
    line(ui.painter(), rect.right_center(), Align2::RIGHT_CENTER, left, value, mono(12.0), theme::TEXT_SOFT);
    ui.painter().hline(rect.x_range(), rect.bottom() + 3.0, Stroke::new(1.0, theme::LINE.gamma_multiply(0.7)));
    response.on_hover_text(value);
}
