//! Colours, fonts and spacing.

use crate::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke};
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Behind the page
    pub ink: Color32,
    /// Sidebar and cards
    pub panel: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub text: Color32,
    pub soft: Color32,
    pub mute: Color32,
    pub accent: Color32,
    pub accent_deep: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    pub danger_deep: Color32,
    pub good: Color32,
    /// Lines and bars in graphs
    pub mark: Color32,
    /// Someone at the PC, working alone, on for nothing. Also told apart by colour-blind people.
    pub series: [Color32; 3],
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

const DARK: Palette = Palette {
    ink: hex(0x0f1417),
    panel: hex(0x151c20),
    raised: hex(0x1d262b),
    hover: hex(0x243037),
    line: hex(0x2a363d),
    text: hex(0xe8eeef),
    soft: hex(0xa9b6bb),
    mute: hex(0x8a999f),
    accent: hex(0xe3b567),
    accent_deep: hex(0x3a3020),
    on_accent: hex(0x1c1508),
    danger: hex(0xf0796b),
    danger_deep: hex(0x3b2020),
    good: hex(0x7ccba2),
    mark: hex(0xc08c37),
    series: [hex(0x3f93c9), hex(0xc08c37), hex(0xcc5a86)],
};

const LIGHT: Palette = Palette {
    ink: hex(0xf3f1ec),
    panel: hex(0xffffff),
    raised: hex(0xf0ede6),
    hover: hex(0xe6e1d6),
    line: hex(0xdcd6c9),
    text: hex(0x1c2427),
    soft: hex(0x46545a),
    mute: hex(0x64737a),
    accent: hex(0x855b10),
    accent_deep: hex(0xf5e8cd),
    on_accent: hex(0xffffff),
    danger: hex(0xb3372a),
    danger_deep: hex(0xfae3e0),
    good: hex(0x25744c),
    mark: hex(0x8f651a),
    series: [hex(0x1f7fae), hex(0x8f651a), hex(0xb03a78)],
};

fn palette(dark: bool) -> Palette {
    if dark {
        DARK
    } else {
        LIGHT
    }
}

pub fn pal(ui: &egui::Ui) -> Palette {
    palette(ui.visuals().dark_mode)
}

pub fn of(ctx: &egui::Context) -> Palette {
    palette(ctx.global_style().visuals.dark_mode)
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Uses the system's own interface font. egui's built-in fonts stay behind it for missing signs.
pub fn install_fonts(ctx: &egui::Context) {
    let windows = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
    let pairs = [
        (
            format!("{}\\Fonts\\segoeui.ttf", windows),
            format!("{}\\Fonts\\seguisb.ttf", windows),
        ),
        (
            "/System/Library/Fonts/Supplemental/Arial.ttf".to_string(),
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf".to_string(),
        ),
        (
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf".to_string(),
            "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf".to_string(),
        ),
        (
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".to_string(),
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf".to_string(),
        ),
    ];
    let mut fonts = FontDefinitions::default();
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut bold_family = fallback.clone();
    let found = pairs
        .iter()
        .find_map(|(r, b)| Some((std::fs::read(r).ok()?, std::fs::read(b).ok()?)));
    if let Some((regular, heavy)) = found {
        for (name, bytes) in [("system", regular), ("system-bold", heavy)] {
            fonts
                .font_data
                .insert(name.to_string(), Arc::new(FontData::from_owned(bytes)));
        }
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "system".to_string());
        bold_family.insert(0, "system-bold".to_string());
    }
    fonts.families.insert(bold(), bold_family);
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    let t = palette(dark);
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let radius = CornerRadius::same(8);
    v.panel_fill = t.ink;
    v.window_fill = t.panel;
    v.window_stroke = Stroke::new(1.0, t.line);
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(10);
    v.extreme_bg_color = t.raised;
    v.text_edit_bg_color = Some(t.raised);
    v.faint_bg_color = t.raised;
    v.code_bg_color = t.raised;
    v.hyperlink_color = t.accent;
    v.warn_fg_color = t.accent;
    v.error_fg_color = t.danger;
    v.weak_text_color = Some(t.mute);
    v.selection.bg_fill = t.accent_deep;
    v.selection.stroke = Stroke::new(1.0, t.accent);
    v.slider_trailing_fill = true;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = t.panel;
    w.noninteractive.weak_bg_fill = t.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0, t.line);
    w.noninteractive.fg_stroke = Stroke::new(1.0, t.text);
    for (state, fill, border) in [
        (&mut w.inactive, t.raised, t.line),
        (&mut w.hovered, t.hover, t.mute),
        (&mut w.active, t.hover, t.accent),
        (&mut w.open, t.hover, t.line),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, border);
        state.fg_stroke = Stroke::new(1.0, t.text);
        state.expansion = 0.0;
        state.corner_radius = radius;
    }
    w.noninteractive.corner_radius = radius;
    ctx.set_visuals(v);

    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.slider_width = 170.0;
        s.spacing.window_margin = egui::Margin::same(18);
        for (style, font) in s.text_styles.iter_mut() {
            font.size = match style {
                egui::TextStyle::Small => 11.5,
                egui::TextStyle::Heading => 20.0,
                egui::TextStyle::Monospace => 12.5,
                _ => 13.5,
            };
        }
    });
}
