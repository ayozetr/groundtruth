//! Building: each stage of the build in order, with what it found as soon as it is done.

use crate::app::{App, Screen};
use crate::text::{self, t};
use crate::{draw, theme};
use egui::{Rect, Sense, Stroke, vec2};
use gt_build::Stage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Done,
    Now,
    Todo,
    Skipped,
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    egui::Panel::right("route")
        .exact_size(360.0)
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(theme::PAPER)
                .stroke(Stroke::new(theme::BORDER, theme::INK)),
        )
        .show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            if let Some(s) = &app.stage.summary {
                let pts = draw::fit_route(&s.route, rect, 30.0);
                draw::road(ui.painter(), &pts, 3.0, true);
            }
        });
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::PAPER)
                .inner_margin(egui::Margin::symmetric(36, 30)),
        )
        .show(ui, |ui| {
            ui.label(theme::heading(
                format!("{} {}", t("Construyendo", "Building"), app.stage.name),
                26.0,
            ));
            if let Some(t0) = app.build_started {
                ui.label(theme::muted(format!("{} s", t0.elapsed().as_secs())));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
            }
            ui.add_space(14.0);
            let latest = app.events.last().map(|e| position(e.stage));
            for (k, (es, en, stages)) in text::STAGES.iter().enumerate() {
                let mine: Vec<&gt_build::Event> = app.events.iter().filter(|e| stages.contains(&e.stage)).collect();
                let last = mine.last().copied();
                // Both ways, both camera counts; elsewhere the latest line.
                let detail = if stages.contains(&Stage::Cameras) {
                    mine.iter().map(|e| text::event(e)).collect::<Vec<_>>().join("; ")
                } else {
                    last.map(text::event).unwrap_or_default()
                };
                let state = if skipped(app, stages) {
                    State::Skipped
                } else if latest.is_some_and(|l| l > k) || app.events.iter().any(|e| e.stage == Stage::Done) {
                    State::Done
                } else if latest == Some(k) && app.build_error.is_none() {
                    State::Now
                } else if latest == Some(k) {
                    State::Done
                } else {
                    State::Todo
                };
                row(ui, k + 1, t(es, en), detail, last.and_then(|e| e.step), state);
            }
            if app.build_error.is_none() {
                ui.add_space(14.0);
                if theme::secondary(ui, t("Cancelar", "Cancel")).clicked() {
                    app.cancel_build(ui.ctx());
                }
            }
            if let Some(e) = &app.build_error {
                ui.add_space(14.0);
                ui.label(
                    egui::RichText::new(format!("{} {e}", t("La construcción se paró:", "The build stopped:")))
                        .color(theme::ROAD),
                );
                ui.add_space(8.0);
                if theme::secondary(ui, t("Volver a la ruta", "Back to the route")).clicked() {
                    let stage = app.stage.clone();
                    app.open(stage, ui.ctx());
                }
            }
        });
    let _ = Screen::Building;
}

/// Where a build stage falls in the app's list.
fn position(stage: Stage) -> usize {
    text::STAGES
        .iter()
        .position(|(_, _, s)| s.contains(&stage))
        .unwrap_or(text::STAGES.len())
}

fn skipped(app: &App, stages: &[Stage]) -> bool {
    let s = &app.stage.settings;
    (stages.contains(&Stage::Buildings) && !s.buildings)
        || (stages.contains(&Stage::Trees) && !s.trees)
        || (stages.contains(&Stage::Barriers) && !s.barriers)
}

fn row(ui: &mut egui::Ui, n: usize, name: &str, detail: String, step: Option<(usize, usize)>, state: State) {
    let colour = match state {
        State::Now => theme::ROAD,
        State::Done => theme::INK,
        State::Todo | State::Skipped => theme::FAINT,
    };
    ui.horizontal(|ui| {
        let fixed = |ui: &mut egui::Ui, w: f32, text: egui::RichText| {
            ui.allocate_ui_with_layout(vec2(w, 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(w);
                ui.label(text);
            });
        };
        fixed(ui, 24.0, egui::RichText::new(format!("{n}.")).color(colour));
        fixed(ui, 130.0, theme::strong(name).color(colour));
        let detail = match state {
            State::Skipped => t("No pedido", "Not asked for").to_string(),
            State::Todo => String::new(),
            _ => detail,
        };
        ui.label(egui::RichText::new(detail).color(if state == State::Now { theme::INK } else { theme::MUTED }));
    });
    if state == State::Now
        && let Some((k, total)) = step
    {
        let (r, _) = ui.allocate_exact_size(vec2(360.0, 6.0), Sense::hover());
        let r = r.translate(vec2(162.0, 0.0));
        ui.painter().rect_filled(r, 0.0, theme::RULE);
        let done = Rect::from_min_size(r.min, vec2(r.width() * k as f32 / total.max(1) as f32, r.height()));
        ui.painter().rect_filled(done, 0.0, theme::ROAD);
    }
    ui.add_space(4.0);
}
