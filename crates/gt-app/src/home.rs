//! Home: your stages as small map sheets, newest first, and a blank sheet to start another.

use crate::app::App;
use crate::library::Stage;
use crate::text::{km, num, t};
use crate::{draw, theme};
use egui::{Align2, FontId, Rect, Sense, Shape, Stroke, UiBuilder, pos2, vec2};

const CARD_H: f32 = 250.0;
const GAP: f32 = 18.0;

/// The project's page, its author and where to support it.
const REPO: &str = "https://github.com/ayozetr/groundtruth";
const AUTHOR: &str = "https://github.com/ayozetr";
const KOFI: &str = "https://ko-fi.com/ayozetr";

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let mut open: Option<Stage> = None;
    egui::Panel::bottom("about")
        .frame(
            egui::Frame::new()
                .fill(theme::SHEET)
                .inner_margin(egui::Margin::symmetric(32, 10)),
        )
        .show_separator_line(false)
        .show(ui, about);
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::SHEET)
                .inner_margin(egui::Margin::symmetric(32, 26)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::heading(t("Tus tramos", "Your stages"), 28.0));
                if !app.library.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(theme::muted(t(
                            "El último que tocaste, primero",
                            "The one you touched last comes first",
                        )));
                    });
                }
            });
            ui.add_space(12.0);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let cols = ((ui.available_width() + GAP) / (260.0 + GAP)).floor().clamp(1.0, 4.0) as usize;
                let w = (ui.available_width() - GAP * (cols - 1) as f32) / cols as f32;
                let count = app.library.len() + 1;
                for row in 0..count.div_ceil(cols) {
                    let (row_rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), CARD_H + 6.0), Sense::hover());
                    for c in 0..cols {
                        let k = row * cols + c;
                        if k >= count {
                            break;
                        }
                        let rect = Rect::from_min_size(
                            pos2(row_rect.left() + c as f32 * (w + GAP), row_rect.top()),
                            vec2(w - 4.0, CARD_H - 4.0),
                        );
                        if k < app.library.len() {
                            let response = sheet(ui, rect, &app.library[k]);
                            response.context_menu(|ui| {
                                if ui.button(t("Borrar este tramo…", "Delete this stage…")).clicked() {
                                    app.confirm_delete = Some(app.library[k].clone());
                                    ui.close();
                                }
                            });
                            if response.clicked() {
                                open = Some(app.library[k].clone());
                            }
                        } else if blank(ui, rect, app.library.is_empty()) {
                            open = Some(Stage::new());
                        }
                    }
                    ui.add_space(GAP);
                }
            });
        });
    confirm_delete(app, ui.ctx());
    if let Some(stage) = open {
        app.open(stage, ui.ctx());
    }
}

/// A stage as a small map sheet: its route, name, place, length and heights, and its profile.
fn sheet(ui: &mut egui::Ui, rect: Rect, stage: &Stage) -> egui::Response {
    let response = ui.interact(rect, ui.scope_id().with(("sheet", &stage.id)), Sense::click());
    let p = ui.painter();
    // A second sheet showing under it, like a stack of maps.
    p.rect(
        rect.translate(vec2(4.0, 4.0)),
        0.0,
        theme::BOX,
        Stroke::new(theme::BORDER, theme::INK),
        egui::StrokeKind::Inside,
    );
    let fill = if response.hovered() { theme::HERE } else { theme::BOX };
    p.rect(
        rect,
        0.0,
        fill,
        Stroke::new(theme::BORDER, theme::INK),
        egui::StrokeKind::Inside,
    );
    let map = Rect::from_min_size(rect.min, vec2(rect.width(), 128.0));
    p.line_segment([map.left_bottom(), map.right_bottom()], Stroke::new(1.0, theme::RULE));
    let x = rect.left() + 14.0;
    let mut y = map.bottom() + 10.0;
    let mut text = |s: &str, font: FontId, color| {
        let g = p.layout(s.to_owned(), font, color, rect.width() - 28.0);
        let h = g.size().y;
        p.galley(pos2(x, y), g, color);
        y += h + 1.0;
    };
    text(&stage.name, FontId::new(18.0, theme::bold()), theme::INK);
    let place = [stage.city.as_str(), stage.country.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    if let Some(s) = &stage.summary {
        let roads = s.roads.first().cloned().unwrap_or_default();
        // The place, or else the road, unless the name already says it.
        let line = if !place.is_empty() {
            place
        } else if roads != stage.name {
            roads
        } else {
            String::new()
        };
        if !line.is_empty() {
            text(&line, FontId::new(16.0, theme::italic()), theme::BROWN);
        }
        let heights = format!(
            "{}, {} {} {} {} m",
            km(s.length_m),
            t("de", "from"),
            num(s.h_min, 0),
            t("a", "to"),
            num(s.h_max, 0)
        );
        text(
            &heights,
            FontId::new(15.0, egui::FontFamily::Proportional),
            theme::MUTED,
        );
        let pts = draw::fit_route(&s.route, map, 16.0);
        draw::road(p, &pts, 2.2, true);
        let prof = Rect::from_min_max(
            pos2(x, rect.bottom() - 30.0),
            pos2(rect.right() - 14.0, rect.bottom() - 8.0),
        );
        draw::profile(p, &s.profile, prof, true);
    } else {
        text(
            t("Sin ruta todavía", "No route yet"),
            FontId::new(16.0, theme::italic()),
            theme::BROWN,
        );
    }
    if stage.built.is_some() {
        p.text(
            pos2(map.right() - 10.0, map.top() + 8.0),
            Align2::RIGHT_TOP,
            t("Construido", "Built"),
            FontId::new(13.0, theme::bold()),
            theme::FOREST,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The blank sheet: where a new stage starts. Returns whether it was chosen.
fn blank(ui: &mut egui::Ui, rect: Rect, first: bool) -> bool {
    let p = ui.painter();
    let c = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    p.extend(Shape::dashed_line(&c, Stroke::new(theme::BORDER, theme::INK), 7.0, 5.0));
    let mut chosen = false;
    ui.scope_builder(UiBuilder::new().max_rect(rect.shrink(18.0)), |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(rect.height() / 2.0 - 70.0);
            ui.label(theme::place(t("Hoja en blanco", "A blank sheet")).size(20.0));
            if first {
                ui.label(theme::muted(t(
                    "Todavía no tienes tramos. Marca el primero sobre el mapa.",
                    "No stages yet. Mark the first one on the map.",
                )));
            }
            ui.add_space(8.0);
            chosen = theme::primary(ui, t("Marcar un tramo nuevo", "Mark a new stage"), true).clicked();
        });
    });
    chosen
}

/// Asks before deleting: what goes, and what stays.
fn confirm_delete(app: &mut App, ctx: &egui::Context) {
    let Some(stage) = app.confirm_delete.clone() else {
        return;
    };
    let mut close = false;
    egui::Modal::new(egui::Id::unique("delete"))
        .frame(theme::legend_frame().inner_margin(egui::Margin::same(22)))
        .show(ctx, |ui| {
        ui.set_width(420.0);
        ui.label(theme::heading(format!("{} {}?", t("¿Borrar", "Delete"), stage.name), 22.0));
        ui.add_space(6.0);
        ui.label(t(
            "Se borran el tramo y la pista construida en la carpeta de Groundtruth. No se puede deshacer. Lo que ya instalaste en el juego no se toca.",
            "The stage and the track built in Groundtruth's folder are deleted. This can't be undone. What you already installed in the game stays.",
        ));
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if theme::primary(ui, t("Borrar", "Delete"), true).clicked() {
                app.delete(&stage.id);
                close = true;
            }
            if theme::secondary(ui, t("Cancelar", "Cancel")).clicked() {
                close = true;
            }
        });
    });
    if close {
        app.confirm_delete = None;
    }
}

/// One quiet line: the version, then the code, its author and Ko-fi as links.
fn about(ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(theme::muted(format!("Groundtruth {}", env!("CARGO_PKG_VERSION"))));
        ui.hyperlink_to(t("Código", "Source"), REPO);
        ui.hyperlink_to("ayozetr", AUTHOR);
        ui.hyperlink_to(t("Invítame a un café en Ko-fi", "Buy me a coffee on Ko-fi"), KOFI);
    });
}
