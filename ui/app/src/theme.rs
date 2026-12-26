//! Colors, type and widget styles: a near-black instrument panel with hairlines
//! and a single accent.

use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, vec2};

pub const BACKGROUND: Color32 = Color32::from_rgb(5, 8, 14);
pub const SURFACE: Color32 = Color32::from_rgb(11, 16, 24);
pub const RAISED: Color32 = Color32::from_rgb(16, 24, 36);
pub const LINE: Color32 = Color32::from_rgb(27, 38, 54);
pub const LINE_STRONG: Color32 = Color32::from_rgb(50, 67, 90);
pub const TEXT: Color32 = Color32::from_rgb(238, 244, 251);
pub const TEXT_SOFT: Color32 = Color32::from_rgb(174, 190, 208);
/// The faintest text still has 4.5:1 contrast on every surface above.
pub const TEXT_FAINT: Color32 = Color32::from_rgb(128, 145, 167);
pub const GOOD: Color32 = Color32::from_rgb(82, 214, 154);
pub const WARN: Color32 = Color32::from_rgb(255, 184, 77);
pub const BAD: Color32 = Color32::from_rgb(255, 107, 96);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    #[default]
    Cyan,
    Lime,
    Violet,
    Coral,
}

impl Accent {
    pub const ALL: [Self; 4] = [Self::Cyan, Self::Lime, Self::Violet, Self::Coral];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cyan => "Cyan",
            Self::Lime => "Lime",
            Self::Violet => "Violet",
            Self::Coral => "Coral",
        }
    }

    pub fn key(self) -> String {
        self.label().to_lowercase()
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|accent| accent.key() == value)
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Cyan => Color32::from_rgb(56, 232, 255),
            Self::Lime => Color32::from_rgb(200, 245, 92),
            Self::Violet => Color32::from_rgb(178, 156, 255),
            Self::Coral => Color32::from_rgb(255, 143, 118),
        }
    }
}

/// What a color says about a card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Quiet,
    Accent,
    Good,
    Warn,
    Bad,
}

impl Tone {
    pub fn color(self, accent: Accent) -> Color32 {
        match self {
            Self::Quiet => TEXT_FAINT,
            Self::Accent => accent.color(),
            Self::Good => GOOD,
            Self::Warn => WARN,
            Self::Bad => BAD,
        }
    }
}

pub fn mix(from: Color32, to: Color32, t: f32) -> Color32 {
    from.lerp_to_gamma(to, t.clamp(0.0, 1.0))
}

/// Two colors for a game without a picture. The same game always gets the same
/// ones, light enough to tell apart and dark enough for white letters.
pub fn game_colors(id: &str) -> (Color32, Color32) {
    const PAIRS: [(u32, u32); 9] = [
        (0x2F_6F_DE, 0x14_2A_6B),
        (0x7A_4D_E0, 0x2E_1A_70),
        (0xC2_3F_8E, 0x55_16_4A),
        (0xC9_4F_3D, 0x5A_1C_22),
        (0xB8_74_1C, 0x55_2F_0E),
        (0x4C_8C_2E, 0x1B_40_1F),
        (0x16_8C_73, 0x0A_3D_3E),
        (0x1E_84_AB, 0x0D_37_58),
        (0x6A_74_8F, 0x27_2D_40),
    ];
    let hash = id.bytes().fold(0x811C_9DC5_u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
    let (light, dark) = PAIRS[(hash >> 7) as usize % PAIRS.len()];
    let color = |value: u32| Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8);
    (color(light), color(dark))
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    for (name, data) in [
        ("sans", &include_bytes!("../assets/fonts/SpaceGrotesk-Medium.ttf")[..]),
        ("bold", &include_bytes!("../assets/fonts/SpaceGrotesk-Bold.ttf")[..]),
        ("mono", &include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf")[..]),
    ] {
        fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_static(data)));
    }
    let list = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    fonts.families.insert(FontFamily::Proportional, list(&["sans", "mono"]));
    fonts.families.insert(FontFamily::Monospace, list(&["mono", "sans"]));
    fonts.families.insert(FontFamily::Name("bold".into()), list(&["bold", "mono"]));
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context, accent: Accent) {
    // The canvas has one look, whatever the system prefers.
    ctx.set_theme(egui::Theme::Dark);
    let color = accent.color();
    let mut style = egui::Style { visuals: egui::Visuals::dark(), ..egui::Style::default() };
    style.text_styles = [
        (TextStyle::Small, body(12.0)),
        (TextStyle::Body, body(14.0)),
        (TextStyle::Button, body(13.5)),
        (TextStyle::Heading, bold(20.0)),
        (TextStyle::Monospace, mono(12.5)),
    ]
    .into();
    style.interaction.selectable_labels = false;
    style.spacing.item_spacing = vec2(8.0, 7.0);
    style.spacing.button_padding = vec2(12.0, 6.0);
    style.spacing.interact_size = vec2(40.0, 30.0);
    style.spacing.icon_width = 18.0;
    style.spacing.scroll = egui::style::ScrollStyle::thin();
    style.url_in_tooltip = false;

    let visuals = &mut style.visuals;
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = SURFACE;
    visuals.window_stroke = Stroke::new(1.0, LINE_STRONG);
    visuals.window_corner_radius = CornerRadius::same(6);
    visuals.menu_corner_radius = CornerRadius::same(5);
    visuals.extreme_bg_color = Color32::from_rgb(4, 6, 10);
    visuals.faint_bg_color = SURFACE;
    visuals.selection.bg_fill = mix(BACKGROUND, color, 0.34);
    visuals.selection.stroke = Stroke::new(1.0, color);
    visuals.hyperlink_color = color;
    visuals.warn_fg_color = WARN;
    visuals.error_fg_color = BAD;
    visuals.text_cursor.stroke = Stroke::new(1.5, color);
    let radius = CornerRadius::same(4);
    let widgets = &mut visuals.widgets;
    for (state, fill, line, text) in [
        (&mut widgets.noninteractive, SURFACE, LINE, TEXT_SOFT),
        (&mut widgets.inactive, RAISED, LINE_STRONG, TEXT),
        (&mut widgets.hovered, mix(RAISED, color, 0.12), mix(LINE_STRONG, color, 0.7), TEXT),
        (&mut widgets.active, mix(RAISED, color, 0.25), color, TEXT),
        (&mut widgets.open, RAISED, LINE_STRONG, TEXT),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, line);
        state.fg_stroke = Stroke::new(1.0, text);
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    ctx.set_style_of(egui::Theme::Dark, style);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color32) -> f32 {
        let channel = |value: u8| {
            let value = f32::from(value) / 255.0;
            if value <= 0.040_45 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }

    #[test]
    fn text_is_readable_on_every_surface() {
        let mut texts = vec![TEXT, TEXT_SOFT, TEXT_FAINT, GOOD, WARN, BAD];
        texts.extend(Accent::ALL.map(Accent::color));
        for text in texts {
            for surface in [BACKGROUND, SURFACE, RAISED] {
                let contrast = (luminance(text) + 0.05) / (luminance(surface) + 0.05);
                assert!(contrast >= 4.5, "{text:?} on {surface:?}: {contrast}");
            }
        }
    }

    #[test]
    fn letters_on_a_game_color_are_readable() {
        for id in 0..200 {
            let (light, _) = game_colors(&id.to_string());
            let contrast = 1.05 / (luminance(light) + 0.05);
            assert!(contrast >= 3.0, "{light:?}: {contrast}");
        }
    }

    #[test]
    fn unknown_accents_fall_back() {
        assert_eq!(Accent::parse("violet"), Some(Accent::Violet));
        assert_eq!(Accent::parse("unsafe").unwrap_or_default(), Accent::Cyan);
    }
}
