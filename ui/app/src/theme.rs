//! Colors, type and widget styles: dark neutral glass, light from the games'
//! own covers, and one two-tone accent.

use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, vec2};

pub const BACKGROUND: Color32 = Color32::from_rgb(13, 13, 19);
pub const SURFACE: Color32 = Color32::from_rgb(22, 22, 31);
pub const RAISED: Color32 = Color32::from_rgb(33, 33, 45);
pub const LINE: Color32 = Color32::from_rgb(44, 44, 59);
pub const LINE_STRONG: Color32 = Color32::from_rgb(74, 74, 97);
pub const TEXT: Color32 = Color32::from_rgb(247, 246, 252);
pub const TEXT_SOFT: Color32 = Color32::from_rgb(205, 202, 220);
/// The faintest text still has 4.5:1 contrast on every surface above.
pub const TEXT_FAINT: Color32 = Color32::from_rgb(160, 156, 182);
pub const GOOD: Color32 = Color32::from_rgb(94, 230, 172);
pub const WARN: Color32 = Color32::from_rgb(255, 196, 102);
pub const BAD: Color32 = Color32::from_rgb(255, 124, 138);

/// A pair of colors that belong together. The first one leads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    #[default]
    Aurora,
    Sunset,
    Lagoon,
    Meadow,
}

impl Accent {
    pub const ALL: [Self; 4] = [Self::Aurora, Self::Sunset, Self::Lagoon, Self::Meadow];

    pub fn label(self) -> &'static str {
        match self {
            Self::Aurora => "Aurora",
            Self::Sunset => "Sunset",
            Self::Lagoon => "Lagoon",
            Self::Meadow => "Meadow",
        }
    }

    pub fn key(self) -> String {
        self.label().to_lowercase()
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|accent| accent.key() == value)
    }

    /// For lines, focus and text on dark surfaces.
    pub fn color(self) -> Color32 {
        match self {
            Self::Aurora => Color32::from_rgb(150, 170, 255),
            Self::Sunset => Color32::from_rgb(255, 166, 112),
            Self::Lagoon => Color32::from_rgb(98, 208, 255),
            Self::Meadow => Color32::from_rgb(146, 226, 138),
        }
    }

    /// The other half of the pair, as light behind things.
    pub fn second(self) -> Color32 {
        match self {
            Self::Aurora => Color32::from_rgb(255, 88, 130),
            Self::Sunset => Color32::from_rgb(255, 74, 120),
            Self::Lagoon => Color32::from_rgb(64, 224, 190),
            Self::Meadow => Color32::from_rgb(52, 190, 200),
        }
    }

    /// Both halves, dark enough to carry white text.
    pub fn deep(self) -> (Color32, Color32) {
        match self {
            Self::Aurora => (Color32::from_rgb(66, 88, 244), Color32::from_rgb(216, 44, 98)),
            Self::Sunset => (Color32::from_rgb(196, 78, 20), Color32::from_rgb(200, 40, 92)),
            Self::Lagoon => (Color32::from_rgb(20, 108, 208), Color32::from_rgb(8, 124, 112)),
            Self::Meadow => (Color32::from_rgb(28, 128, 70), Color32::from_rgb(16, 116, 130)),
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
/// ones, bright enough to tell apart and dark enough for white letters.
pub fn game_colors(id: &str) -> (Color32, Color32) {
    const PAIRS: [(u32, u32); 9] = [
        (0x4C_7D_FF, 0x5B_35_D6),
        (0x9A_5C_FF, 0x5A_2A_C9),
        (0xF0_4F_9C, 0xA0_24_96),
        (0xF4_62_4C, 0xB8_24_62),
        (0xD9_7A_12, 0xC2_3C_2A),
        (0x3F_A3_4A, 0x12_75_6A),
        (0x12_9E_8C, 0x12_5E_A8),
        (0x1B_8F_D6, 0x3A_4B_D0),
        (0x7A_7F_A6, 0x4A_46_78),
    ];
    let hash = id.bytes().fold(0x811C_9DC5_u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
    let (light, dark) = PAIRS[(hash >> 7) as usize % PAIRS.len()];
    let color = |value: u32| Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8);
    (color(light), color(dark))
}

/// The color a picture gives off: its strongest hue, bright enough to be light.
pub fn light_of(picture: &egui::ColorImage) -> Option<Color32> {
    const HUES: usize = 12;
    // Red, green, blue and how vivid, for every range of hues. Mixing all of a
    // picture would only make mud.
    let mut hues = [[0.0_f32; 4]; HUES];
    for pixel in picture.pixels().iter().step_by((picture.pixels().len() / 1500).max(1)) {
        let channels = [pixel.r(), pixel.g(), pixel.b()].map(f32::from);
        let color = egui::ecolor::Hsva::from(*pixel);
        let vivid = (color.s * color.v).powi(2) + 0.0005;
        let sums = &mut hues[(color.h * HUES as f32) as usize % HUES];
        for (sum, value) in sums.iter_mut().zip([channels[0], channels[1], channels[2], 1.0]) {
            *sum += value * vivid;
        }
    }
    let [r, g, b, weight] = hues.into_iter().max_by(|a, b| a[3].total_cmp(&b[3]))?;
    let mean = [r, g, b].map(|sum| sum / weight.max(1e-6));
    let high = mean.into_iter().fold(0.0, f32::max);
    if high < 8.0 {
        return None;
    }
    let [r, g, b] = mean.map(|channel| (channel * 230.0 / high) as u8);
    Some(Color32::from_rgb(r, g, b))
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
        ("sans", &include_bytes!("../assets/fonts/Geist-Medium.ttf")[..]),
        ("bold", &include_bytes!("../assets/fonts/Geist-SemiBold.ttf")[..]),
        ("mono", &include_bytes!("../assets/fonts/GeistMono-Regular.ttf")[..]),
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
        (TextStyle::Small, body(12.5)),
        (TextStyle::Body, body(14.0)),
        (TextStyle::Button, body(13.5)),
        (TextStyle::Heading, bold(20.0)),
        (TextStyle::Monospace, mono(12.5)),
    ]
    .into();
    style.interaction.selectable_labels = false;
    style.spacing.item_spacing = vec2(8.0, 7.0);
    style.spacing.button_padding = vec2(14.0, 6.0);
    style.spacing.interact_size = vec2(40.0, 30.0);
    style.spacing.icon_width = 18.0;
    style.spacing.scroll = egui::style::ScrollStyle::thin();
    style.url_in_tooltip = false;

    let visuals = &mut style.visuals;
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = SURFACE;
    visuals.window_stroke = Stroke::new(1.0, LINE_STRONG);
    visuals.window_corner_radius = CornerRadius::same(18);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.extreme_bg_color = Color32::from_rgb(9, 8, 15);
    visuals.faint_bg_color = SURFACE;
    visuals.selection.bg_fill = mix(BACKGROUND, color, 0.34);
    visuals.selection.stroke = Stroke::new(1.0, color);
    visuals.hyperlink_color = color;
    visuals.warn_fg_color = WARN;
    visuals.error_fg_color = BAD;
    visuals.text_cursor.stroke = Stroke::new(1.5, color);
    let radius = CornerRadius::same(7);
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
    fn white_is_readable_on_every_button() {
        for accent in Accent::ALL {
            let (first, second) = accent.deep();
            for t in [0.0, 0.5, 1.0] {
                let contrast = 1.05 / (luminance(mix(first, second, t)) + 0.05);
                assert!(contrast >= 4.5, "{accent:?} at {t}: {contrast}");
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
    fn a_picture_gives_off_its_vivid_color() {
        let mut pixels = vec![Color32::from_gray(30); 1600];
        pixels[..400].fill(Color32::from_rgb(20, 40, 120));
        let picture = egui::ColorImage::new([40, 40], pixels);
        let light = light_of(&picture).unwrap();
        assert!(light.b() > 200 && light.b() > light.r() * 3, "{light:?}");
        assert_eq!(light_of(&egui::ColorImage::filled([4, 4], Color32::BLACK)), None);
    }

    #[test]
    fn unknown_accents_fall_back() {
        assert_eq!(Accent::parse("lagoon"), Some(Accent::Lagoon));
        // Colors of older versions are gone.
        assert_eq!(Accent::parse("cyan").unwrap_or_default(), Accent::Aurora);
    }
}
