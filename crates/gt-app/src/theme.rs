//! The look: a topographic map sheet. Paper colours, a red road, brown contours, ink borders;
//! Alegreya Sans for text, Alegreya italic for place names, Barlow Semi Condensed for pace notes.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, Stroke, TextStyle};
use std::sync::Arc;

pub const PAPER: Color32 = Color32::from_rgb(0xf7, 0xf9, 0xf4);
pub const SHEET: Color32 = Color32::from_rgb(0xe9, 0xed, 0xe8);
pub const BOX: Color32 = Color32::from_rgb(0xfb, 0xfc, 0xfa);
pub const INK: Color32 = Color32::from_rgb(0x23, 0x30, 0x2a);
pub const MUTED: Color32 = Color32::from_rgb(0x59, 0x66, 0x5f);
pub const FAINT: Color32 = Color32::from_rgb(0x9a, 0xa4, 0x9f);
pub const RULE: Color32 = Color32::from_rgb(0xcf, 0xd6, 0xd0);
pub const ROAD: Color32 = Color32::from_rgb(0xc2, 0x36, 0x2b);
pub const CONTOUR: Color32 = Color32::from_rgb(0x9a, 0x6a, 0x44);
pub const BROWN: Color32 = Color32::from_rgb(0x4c, 0x3a, 0x2b);
pub const FOREST: Color32 = Color32::from_rgb(0x5e, 0x8c, 0x4e);
pub const WATER: Color32 = Color32::from_rgb(0x2f, 0x6e, 0x9e);
pub const BUILDING: Color32 = Color32::from_rgb(0x6b, 0x62, 0x58);
pub const RAIL: Color32 = Color32::from_rgb(0x9c, 0xa3, 0xa8);
pub const PHOTO: Color32 = Color32::from_rgb(0xa9, 0x9a, 0x7c);
/// Where you are: the note being read, the waypoint being moved.
pub const HERE: Color32 = Color32::from_rgb(0xff, 0xf6, 0xcc);
pub const MARK: Color32 = Color32::from_rgb(0xff, 0xcc, 0x00);

pub const BORDER: f32 = 1.5;

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}
pub fn heavy() -> FontFamily {
    FontFamily::Name("heavy".into())
}
pub fn italic() -> FontFamily {
    FontFamily::Name("italic".into())
}
pub fn notes() -> FontFamily {
    FontFamily::Name("notes".into())
}

/// A heading: Alegreya Sans extra bold.
pub fn heading(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, heavy())).color(INK)
}
pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).family(bold()).color(INK)
}
/// A place name, the way maps letter them.
pub fn place(text: impl Into<String>) -> RichText {
    RichText::new(text).family(italic()).color(BROWN)
}
pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED)
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8], family: FontFamily| {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
        // egui's own fonts stay behind ours for symbols ours lack.
        let fallback = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        let list = fonts.families.entry(family).or_insert(fallback);
        list.retain(|n| n != name);
        list.insert(0, name.into());
    };
    add(
        "sans",
        include_bytes!("../assets/fonts/AlegreyaSans-Regular.ttf"),
        FontFamily::Proportional,
    );
    add(
        "sans-bold",
        include_bytes!("../assets/fonts/AlegreyaSans-Bold.ttf"),
        bold(),
    );
    add(
        "sans-heavy",
        include_bytes!("../assets/fonts/AlegreyaSans-ExtraBold.ttf"),
        heavy(),
    );
    add(
        "serif-italic",
        include_bytes!("../assets/fonts/Alegreya-Italic.ttf"),
        italic(),
    );
    add(
        "notes",
        include_bytes!("../assets/fonts/BarlowSemiCondensed-SemiBold.ttf"),
        notes(),
    );
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(17.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(17.0, bold())),
            (TextStyle::Heading, FontId::new(24.0, heavy())),
            (TextStyle::Monospace, FontId::new(15.0, FontFamily::Monospace)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.interact_size.y = 28.0;
        let v = &mut style.visuals;
        *v = egui::Visuals::light();
        v.panel_fill = PAPER;
        v.window_fill = BOX;
        v.window_stroke = Stroke::new(BORDER, INK);
        v.window_corner_radius = CornerRadius::ZERO;
        v.extreme_bg_color = BOX;
        v.faint_bg_color = SHEET;
        v.override_text_color = Some(INK);
        v.hyperlink_color = WATER;
        v.selection.bg_fill = HERE;
        v.selection.stroke = Stroke::new(1.0, INK);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = CornerRadius::ZERO;
            w.fg_stroke = Stroke::new(1.0, INK);
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, RULE);
        v.widgets.inactive.bg_fill = BOX;
        v.widgets.inactive.weak_bg_fill = BOX;
        v.widgets.inactive.bg_stroke = Stroke::new(BORDER, INK);
        v.widgets.hovered.bg_fill = HERE;
        v.widgets.hovered.weak_bg_fill = HERE;
        v.widgets.hovered.bg_stroke = Stroke::new(BORDER, INK);
        v.widgets.hovered.expansion = 0.0;
        v.widgets.active.bg_fill = MARK;
        v.widgets.active.weak_bg_fill = MARK;
        v.widgets.active.bg_stroke = Stroke::new(BORDER, INK);
        v.widgets.active.expansion = 0.0;
        v.widgets.open.weak_bg_fill = HERE;
    });
}

/// The one red button on a screen: what moves the stage forward.
pub fn primary(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    let fill = if enabled { ROAD } else { FAINT };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).family(bold()).color(Color32::WHITE).size(17.0))
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::ZERO)
            .min_size(egui::vec2(0.0, 36.0)),
    )
}

/// A secondary action: an ink outline.
pub fn secondary(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).family(bold()).color(INK).size(17.0))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(BORDER, INK))
            .corner_radius(CornerRadius::ZERO)
            .min_size(egui::vec2(0.0, 36.0)),
    )
}

/// A box drawn like a map's legend: paper with an ink border.
pub fn legend_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BOX)
        .stroke(Stroke::new(BORDER, INK))
        .inner_margin(egui::Margin::symmetric(16, 14))
}
