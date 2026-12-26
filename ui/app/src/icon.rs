//! Line icons for bodies that have no picture of their own.

use std::f32::consts::{PI, TAU};

use egui::{Color32, Painter, Pos2, Stroke, Vec2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Activity,
    Cloud,
    Clock,
    Drive,
    Palette,
    Radar,
    Archive,
    Folder,
    Skip,
    Save,
    Restore,
    Alert,
    Sync,
}

struct Pen<'a> {
    painter: &'a Painter,
    center: Pos2,
    size: f32,
    stroke: Stroke,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.center + vec2(x, y) * self.size
    }

    fn line(&self, points: &[(f32, f32)]) {
        self.painter.line(points.iter().map(|(x, y)| self.at(*x, *y)).collect(), self.stroke);
    }

    fn closed(&self, points: &[(f32, f32)]) {
        self.painter.add(egui::Shape::closed_line(points.iter().map(|(x, y)| self.at(*x, *y)).collect(), self.stroke));
    }

    fn ring(&self, x: f32, y: f32, radius: f32) {
        self.painter.circle_stroke(self.at(x, y), radius * self.size, self.stroke);
    }

    fn dot(&self, x: f32, y: f32, radius: f32) {
        self.painter.circle_filled(self.at(x, y), radius * self.size, self.stroke.color);
    }

    fn arc(&self, x: f32, y: f32, radius: f32, from: f32, to: f32) {
        self.painter.line(arc(self.at(x, y), Vec2::splat(radius * self.size), from, to), self.stroke);
    }
}

/// Points along part of an ellipse, close enough together to look round.
pub fn arc(center: Pos2, axes: Vec2, from: f32, to: f32) -> Vec<Pos2> {
    let steps = ((to - from).abs() / TAU * (axes.max_elem().sqrt() * 9.0)).clamp(4.0, 260.0) as usize;
    (0..=steps)
        .map(|step| {
            let angle = from + (to - from) * step as f32 / steps as f32;
            center + vec2(axes.x * angle.cos(), axes.y * angle.sin())
        })
        .collect()
}

/// Draws `icon` inside a square of half-size `size`.
pub fn draw(painter: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let pen = Pen { painter, center, size, stroke: Stroke::new((size * 0.17).clamp(1.0, 3.0), color) };
    match icon {
        Icon::Activity => pen.line(&[(-1.0, 0.1), (-0.5, 0.1), (-0.2, -0.75), (0.2, 0.75), (0.5, 0.1), (1.0, 0.1)]),
        Icon::Cloud => {
            pen.arc(-0.5, 0.22, 0.42, PI * 0.5, PI * 1.45);
            pen.arc(0.02, -0.18, 0.55, PI * 1.12, PI * 1.92);
            pen.arc(0.58, 0.24, 0.4, -PI * 0.5, PI * 0.5);
            pen.line(&[(-0.5, 0.64), (0.58, 0.64)]);
        }
        Icon::Clock => {
            pen.ring(0.0, 0.0, 0.86);
            pen.line(&[(0.0, -0.48), (0.0, 0.05), (0.36, 0.26)]);
        }
        Icon::Drive => {
            pen.closed(&[(-0.85, -0.6), (0.85, -0.6), (0.85, 0.6), (-0.85, 0.6)]);
            pen.line(&[(-0.85, 0.1), (0.85, 0.1)]);
            pen.dot(0.5, 0.36, 0.1);
            pen.dot(0.18, 0.36, 0.1);
        }
        Icon::Palette => {
            pen.ring(0.0, 0.0, 0.86);
            for angle in [2.6_f32, 3.7, 4.8, 5.9] {
                pen.dot(angle.cos() * 0.48, angle.sin() * 0.48, 0.12);
            }
            pen.arc(0.32, 0.42, 0.24, PI * 0.9, PI * 2.0);
        }
        Icon::Radar => {
            pen.arc(0.0, 0.0, 0.86, -PI * 0.32, PI * 1.5);
            pen.arc(0.0, 0.0, 0.45, -PI * 0.2, PI * 1.3);
            pen.line(&[(0.0, 0.0), (0.42, -0.72)]);
            pen.dot(0.0, 0.0, 0.12);
        }
        Icon::Archive => {
            pen.closed(&[(-0.88, -0.7), (0.88, -0.7), (0.88, -0.3), (-0.88, -0.3)]);
            pen.line(&[(-0.72, -0.3), (-0.72, 0.72), (0.72, 0.72), (0.72, -0.3)]);
            pen.line(&[(-0.24, 0.08), (0.24, 0.08)]);
        }
        Icon::Folder => {
            pen.closed(&[(-0.88, -0.62), (-0.24, -0.62), (0.0, -0.36), (0.88, -0.36), (0.88, 0.66), (-0.88, 0.66)])
        }
        Icon::Skip => {
            pen.ring(0.0, 0.0, 0.84);
            pen.line(&[(-0.58, -0.58), (0.58, 0.58)]);
        }
        Icon::Save => {
            pen.line(&[(0.0, -0.85), (0.0, 0.2)]);
            pen.line(&[(-0.42, -0.2), (0.0, 0.24), (0.42, -0.2)]);
            pen.line(&[(-0.8, 0.28), (-0.8, 0.76), (0.8, 0.76), (0.8, 0.28)]);
        }
        Icon::Restore => {
            pen.arc(0.0, 0.08, 0.76, -PI * 0.86, PI * 0.72);
            pen.line(&[(-0.95, -0.72), (-0.72, -0.22), (-0.2, -0.36)]);
        }
        Icon::Alert => {
            pen.line(&[(0.0, -0.75), (0.0, 0.25)]);
            pen.dot(0.0, 0.66, 0.13);
        }
        Icon::Sync => {
            pen.arc(0.0, 0.0, 0.76, -PI * 0.95, -PI * 0.12);
            pen.arc(0.0, 0.0, 0.76, PI * 0.05, PI * 0.88);
            pen.line(&[(0.38, -0.22), (0.76, -0.2), (0.8, -0.62)]);
            pen.line(&[(-0.38, 0.22), (-0.76, 0.2), (-0.8, 0.62)]);
        }
    }
}
