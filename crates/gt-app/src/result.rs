//! The finished track: its card, and installing it in Assetto Corsa.

use crate::app::{App, Screen};
use crate::library::Ways;
use crate::text::{km, num, t};
use crate::{draw, theme};
use egui::{Color32, Stroke};
use std::path::{Path, PathBuf};

/// Where the build wrote the light model of the track in `folder`.
fn preview_file(folder: &Path) -> Option<PathBuf> {
    let id = folder.file_name()?.to_str()?;
    Some(gt_build::preview_path(folder.parent()?, id))
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    // The track in 3D when the build left a model of it, else the route's outline.
    let file = app.stage.built.as_ref().and_then(|b| preview_file(&b.folder));
    match &file {
        Some(f) if !app.preview.as_ref().is_some_and(|p| p.is(f)) => {
            app.preview = crate::preview3d::State::load(f);
        }
        None => app.preview = None,
        _ => {}
    }
    // The picture takes a third of the window (nearly half for the 3D view), within reason.
    let share = if app.preview.is_some() { 0.48 } else { 0.32 };
    let map_w = (ui.available_width() * share).clamp(300.0, 900.0);
    egui::Panel::left("card-map")
        .exact_size(map_w)
        .resizable(false)
        .frame(egui::Frame::new().fill(theme::INK))
        .show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            if let Some(p) = &mut app.preview {
                crate::preview3d::show(ui, rect, p);
            } else if let Some(s) = &app.stage.summary {
                let pts = draw::fit_route(&s.route, rect, 44.0);
                ui.painter().add(egui::Shape::line(pts, Stroke::new(4.0, theme::BOX)));
            }
        });
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::PAPER)
                .inner_margin(egui::Margin::symmetric(40, 34)),
        )
        .show(ui, |ui| {
            ui.label(theme::heading(&app.stage.name, 32.0));
            if let Some(road) = app.stage.summary.as_ref().and_then(|s| s.roads.first()) {
                ui.label(theme::place(road).size(19.0));
            }
            ui.add_space(16.0);
            egui::Grid::new("facts")
                .num_columns(2)
                .spacing([40.0, 8.0])
                .show(ui, |ui| {
                    let mut fact = |k: &str, v: String| {
                        ui.label(theme::muted(k).size(18.0));
                        ui.label(theme::strong(v).size(18.0));
                        ui.end_row();
                    };
                    if let Some(s) = &app.stage.summary {
                        fact(t("Longitud", "Length"), km(s.length_m));
                        fact(
                            t("Altura", "Height"),
                            format!("{} – {} m", num(s.h_min, 0), num(s.h_max, 0)),
                        );
                    }
                    fact(
                        t("Trazados", "Layouts"),
                        match app.stage.settings.ways {
                            Ways::Up => t("Uno, en el sentido marcado", "One, as marked"),
                            Ways::Down => t("Uno, al revés", "One, reversed"),
                            Ways::Both => t("Dos, uno en cada sentido", "Two, one each way"),
                        }
                        .into(),
                    );
                    if let Some(b) = &app.stage.built {
                        fact(t("Parrilla", "Grid"), format!("{} {}", b.grid, t("coches", "cars")));
                        fact(
                            t("Ocupa", "Size"),
                            format!("{} MB {}", num(b.kn5_mb, 1), t("por trazado", "per layout")),
                        );
                    }
                });
            ui.add_space(26.0);
            let folder = app.stage.built.as_ref().map(|b| b.folder.clone());
            // Wrapped, so a narrow window puts the last buttons on a second row.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                if let Some(folder) = &folder {
                    if theme::primary(ui, t("Instalar en Assetto Corsa", "Install in Assetto Corsa"), true).clicked() {
                        app.install_message = Some(install(folder, app.ac.clone()).0);
                    }
                    let kspkg = folder.with_extension("kspkg");
                    if let Some(game) = app.evo.clone()
                        && kspkg.is_file()
                        && theme::primary(ui, t("Instalar en EVO…", "Install in EVO…"), true).clicked()
                    {
                        app.confirm_evo = Some((kspkg, game));
                    }
                    if theme::secondary(ui, t("Abrir la carpeta", "Open the folder")).clicked() {
                        crate::library::open_path(folder);
                    }
                }
                if theme::secondary(ui, t("Volver a la ruta", "Back to the route")).clicked() {
                    let stage = app.stage.clone();
                    app.open(stage, ui.ctx());
                }
                if theme::secondary(ui, t("Tus tramos", "Your stages")).clicked() {
                    app.install_message = None;
                    app.screen = Screen::Home;
                }
            });
            if let Some(m) = app.install_message.clone() {
                ui.add_space(12.0);
                ui.label(m.as_str());
            }
            // Where AC is, when Steam doesn't say: typed once, remembered.
            if app.ac.is_none()
                && app.install_message.is_some()
                && let Some(folder) = &folder
            {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut app.ac_typed)
                            .hint_text(t("Carpeta de Assetto Corsa", "Assetto Corsa's folder"))
                            .desired_width(360.0),
                    );
                    if theme::secondary(ui, t("Instalar ahí", "Install there")).clicked()
                        && let Some(ac) = crate::settings::typed_path(&app.ac_typed)
                    {
                        let (message, ok) = install(folder, Some(ac.clone()));
                        if ok {
                            app.remember_ac(ac);
                        }
                        app.install_message = Some(message);
                    }
                    // Picked in the system's dialog, it's checked and remembered as in the
                    // settings; the install button then shows.
                    if ui
                        .add_enabled(
                            app.typed.picking.is_none(),
                            egui::Button::new(t("Elegir carpeta…", "Pick a folder…")),
                        )
                        .clicked()
                    {
                        crate::settings::apply(app, crate::settings::Which::Ac, crate::settings::Ask::Pick(None));
                    }
                });
            }
            ui.add_space(30.0);
            ui.label(
                egui::RichText::new(t(
                    "La carretera real puede estar abierta al tráfico: esta pista es para el simulador.",
                    "The real road may be open to traffic: this track is for the simulator.",
                ))
                .color(Color32::from_rgb(0x59, 0x66, 0x5f))
                .size(15.0),
            );
        });
    confirm_evo(app, ui.ctx());
}

/// Installs `track` in `ac`; says what happened, and whether it worked.
fn install(track: &Path, ac: Option<PathBuf>) -> (String, bool) {
    let Some(ac) = ac else {
        let m = t(
            "No encuentro Assetto Corsa en tus bibliotecas de Steam. Escribe abajo su carpeta.",
            "Assetto Corsa isn't in any of your Steam libraries. Type its folder below.",
        );
        return (m.into(), false);
    };
    match gt_ac::install::install(track, &ac) {
        Ok(dest) => (
            format!("{} {}", t("Instalada en", "Installed in"), dest.display()),
            true,
        ),
        Err(e) => (
            format!("{} {e:#}", t("No se pudo instalar:", "It couldn't be installed:")),
            false,
        ),
    }
}

/// Before an EVO install: it changes one of the game's own files, so the user says yes first.
pub fn confirm_evo(app: &mut App, ctx: &egui::Context) {
    let Some((kspkg, game)) = app.confirm_evo.clone() else {
        return;
    };
    let mut close = false;
    egui::Modal::new(egui::Id::unique("confirm-evo")).show(ctx, |ui| {
        ui.set_max_width(460.0);
        ui.label(theme::heading(t("Instalar en EVO", "Install in EVO"), 20.0));
        ui.add_space(6.0);
        ui.label(t(
            "EVO solo carga pistas desde su propio archivo content.kspkg. Para que esta aparezca y cargue, Groundtruth añade la pista y sus tablas al final de ese archivo, sin tocar nada de lo que ya tiene. Cierra el juego antes. Verificar los archivos del juego en Steam, o una actualización, lo deja como estaba.",
            "EVO only loads tracks from its own content.kspkg file. For this one to show and load, Groundtruth adds the track and its tables at the end of that file, leaving everything already in it as it was. Close the game first. Verifying the game's files in Steam, or an update, puts it back as it was.",
        ));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if theme::primary(ui, t("Instalar", "Install"), true).clicked() {
                app.install_message = Some(match gt_evo::game::install(&kspkg, &game) {
                    Ok(dest) => format!("{} {}", t("Instalada en", "Installed in"), dest.display()),
                    Err(e) => format!("{} {e:#}", t("No se pudo instalar:", "It couldn't be installed:")),
                });
                close = true;
            }
            if theme::secondary(ui, t("Cancelar", "Cancel")).clicked() {
                close = true;
            }
        });
    });
    if close {
        app.confirm_evo = None;
    }
}
