//! Installed: the Groundtruth tracks in each game, and taking one out again. Only tracks
//! Groundtruth made are listed or touched.

use crate::app::App;
use crate::text::t;
use crate::theme;
use std::sync::mpsc::{Receiver, channel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Game {
    Ac,
    Evo,
}

/// What the page shows: each game's tracks (id and name), read when the page opens or after a
/// removal; the track waiting for a yes; the removal under way; what the last one said.
#[derive(Default)]
pub struct State {
    pub ac: Vec<(String, String)>,
    pub evo: Vec<(String, String)>,
    pub stale: bool,
    pub confirm: Option<(Game, String, String)>,
    pub working: Option<(String, Receiver<Result<(), String>>)>,
    pub note: Option<(bool, String)>,
}

/// Reads each game's list again.
pub fn refresh(app: &mut App) {
    app.installed.ac = app.ac.as_deref().map(gt_ac::install::installed).unwrap_or_default();
    app.installed.evo = app
        .evo
        .as_deref()
        .map(|g| gt_evo::game::installed(g).into_iter().map(|r| (r.id, r.name)).collect())
        .unwrap_or_default();
    app.installed.stale = false;
}

fn poll(app: &mut App, ctx: &egui::Context) {
    let Some((name, rx)) = &app.installed.working else {
        return;
    };
    match rx.try_recv() {
        Ok(result) => {
            app.installed.note = Some(match result {
                Ok(()) => (true, format!("{} {name}.", t("Quitada:", "Removed:"))),
                Err(e) => (
                    false,
                    format!("{} {name}: {e}", t("No se pudo quitar", "Couldn't remove")),
                ),
            });
            app.installed.working = None;
            app.installed.stale = true;
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
        Err(std::sync::mpsc::TryRecvError::Disconnected) => app.installed.working = None,
    }
}

/// Starts taking a track out of its game, on a thread of its own (EVO rewrites its package).
fn remove(app: &mut App, game: Game, id: String, name: String) {
    let (tx, rx) = channel();
    let ac = app.ac.clone();
    let evo = app.evo.clone();
    std::thread::spawn(move || {
        let result = match game {
            Game::Ac => ac
                .ok_or_else(|| anyhow::anyhow!("Assetto Corsa wasn't found"))
                .and_then(|dir| gt_ac::install::uninstall(&dir, &id)),
            Game::Evo => evo
                .ok_or_else(|| anyhow::anyhow!("Assetto Corsa EVO wasn't found"))
                .and_then(|g| gt_evo::game::uninstall(&g, &id)),
        };
        let _ = tx.send(result.map_err(|e| format!("{e:#}")));
    });
    app.installed.working = Some((name, rx));
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    poll(app, ui.ctx());
    if app.installed.stale {
        refresh(app);
    }
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::SHEET)
                .inner_margin(egui::Margin::symmetric(32, 26)),
        )
        .show(ui, |ui| {
            ui.label(theme::heading(t("Pistas instaladas", "Installed tracks"), 28.0));
            ui.add_space(4.0);
            ui.label(theme::muted(t(
                "Las pistas de Groundtruth en cada juego. Quitarlas no borra tus tramos: puedes volver a instalarlas.",
                "Groundtruth's tracks in each game. Removing one keeps your stage: you can install it again.",
            )));
            ui.add_space(12.0);
            if let Some((ok, text)) = &app.installed.note {
                let colour = if *ok { theme::FOREST } else { theme::ROAD };
                ui.label(egui::RichText::new(text).color(colour));
                ui.add_space(8.0);
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(760.0);
                let found = (app.ac.is_some(), app.evo.is_some());
                let ac = app.installed.ac.clone();
                let evo = app.installed.evo.clone();
                game(app, ui, Game::Ac, "Assetto Corsa", found.0, &ac);
                game(app, ui, Game::Evo, "Assetto Corsa EVO", found.1, &evo);
            });
        });
}

fn game(app: &mut App, ui: &mut egui::Ui, which: Game, title: &str, found: bool, tracks: &[(String, String)]) {
    theme::legend_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::heading(title, 20.0));
        ui.add_space(8.0);
        if !found {
            ui.label(theme::muted(t(
                "No encontrado. Elige su carpeta en Ajustes.",
                "Not found. Pick its folder in Settings.",
            )));
            return;
        }
        if tracks.is_empty() {
            ui.label(theme::muted(t("Ninguna todavía.", "None yet.")));
            return;
        }
        let busy = app.installed.working.is_some();
        for (id, name) in tracks {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(name).strong());
                ui.label(theme::muted(id));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let asked = app
                        .installed
                        .confirm
                        .as_ref()
                        .is_some_and(|(g, i, _)| *g == which && i == id);
                    if app.installed.working.as_ref().is_some_and(|(n, _)| n == name) {
                        ui.spinner();
                        ui.label(t("Quitando…", "Removing…"));
                    } else if asked {
                        if ui.button(t("Cancelar", "Cancel")).clicked() {
                            app.installed.confirm = None;
                        }
                        if ui.button(t("Sí, quitar", "Yes, remove")).clicked() {
                            app.installed.confirm = None;
                            remove(app, which, id.clone(), name.clone());
                        }
                    } else if ui
                        .add_enabled(!busy, egui::Button::new(t("Quitar", "Remove")))
                        .clicked()
                    {
                        app.installed.confirm = Some((which, id.clone(), name.clone()));
                        app.installed.note = None;
                    }
                });
            });
            ui.add_space(4.0);
        }
    });
    ui.add_space(14.0);
}
