//! Settings: the language, where the games are when Steam doesn't say, where tracks and downloads
//! go, and the project's page and Ko-fi.

use crate::app::App;
use crate::library;
use crate::text::{Lang, set_lang, system_lang, t};
use crate::theme;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The project's page, its author and where to support it.
pub const REPO: &str = "https://github.com/ayozetr/groundtruth";
pub const AUTHOR: &str = "https://github.com/ayozetr";
pub const KOFI: &str = "https://ko-fi.com/ayozetr";

/// The folder fields as typed, and what the last change said (true: it worked).
#[derive(Default)]
pub struct Typed {
    pub ac: String,
    pub evo: String,
    pub tracks: String,
    pub cache: String,
    pub note: Option<(bool, String)>,
}

/// What a folder row asks for.
enum Ask {
    Use(PathBuf),
    Reset,
    Open(PathBuf),
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::SHEET)
                .inner_margin(egui::Margin::symmetric(32, 26)),
        )
        .show(ui, |ui| {
            ui.label(theme::heading(t("Ajustes", "Settings"), 28.0));
            ui.add_space(12.0);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(760.0);
                if let Some((ok, text)) = &app.typed.note {
                    let colour = if *ok { theme::FOREST } else { theme::ROAD };
                    ui.label(egui::RichText::new(text).color(colour));
                    ui.add_space(8.0);
                }
                section(ui, t("Idioma", "Language"), |ui| language(app, ui));
                section(ui, t("Juegos", "Games"), |ui| games(app, ui));
                section(ui, t("Carpetas", "Folders"), |ui| folders(app, ui));
                section(ui, t("Acerca de", "About"), about);
            });
        });
}

fn section(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    theme::legend_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::heading(title, 20.0));
        ui.add_space(8.0);
        body(ui);
    });
    ui.add_space(14.0);
}

fn language(app: &mut App, ui: &mut egui::Ui) {
    let auto = match system_lang() {
        Lang::Es => t(
            "Automático (español, el del sistema)",
            "Automatic (Spanish, the system's)",
        ),
        Lang::En => t(
            "Automático (inglés, el del sistema)",
            "Automatic (English, the system's)",
        ),
    };
    let mut pick = app.prefs.language;
    ui.radio_value(&mut pick, None, auto);
    ui.radio_value(&mut pick, Some(Lang::Es), "Español");
    ui.radio_value(&mut pick, Some(Lang::En), "English");
    if pick != app.prefs.language {
        app.prefs.language = pick;
        set_lang(pick.unwrap_or_else(system_lang));
        save(app);
    }
}

fn games(app: &mut App, ui: &mut egui::Ui) {
    ui.label(theme::muted(t(
        "Se buscan en las bibliotecas de Steam. Si no aparecen, pon aquí su carpeta.",
        "They're looked up in Steam's libraries. If one isn't found, give its folder here.",
    )));
    ui.add_space(6.0);
    let ac = app.ac.clone();
    match row(
        ui,
        "Assetto Corsa",
        ac.as_deref(),
        &mut app.typed.ac,
        app.prefs.ac_folder.is_some(),
    ) {
        Some(Ask::Use(dir)) => {
            if dir.join("content").join("tracks").is_dir() {
                app.remember_ac(dir);
                app.typed.ac.clear();
                note(
                    app,
                    true,
                    t("Carpeta de Assetto Corsa guardada.", "Assetto Corsa's folder saved."),
                );
            } else {
                note(
                    app,
                    false,
                    t(
                        "Esa carpeta no tiene content/tracks: no parece la de Assetto Corsa.",
                        "That folder has no content/tracks: it doesn't look like Assetto Corsa's.",
                    ),
                );
            }
        }
        Some(Ask::Reset) => {
            app.prefs.ac_folder = None;
            app.ac = gt_ac::install::find_ac();
            save(app);
        }
        Some(Ask::Open(p)) => library::open_path(&p),
        None => {}
    }
    ui.add_space(8.0);
    let evo = app.evo.as_ref().map(|g| g.dir.clone());
    match row(
        ui,
        "Assetto Corsa EVO",
        evo.as_deref(),
        &mut app.typed.evo,
        app.prefs.evo_folder.is_some(),
    ) {
        Some(Ask::Use(dir)) => match gt_evo::game::Game::at(&dir) {
            Some(game) => {
                app.evo = Some(Arc::new(game));
                app.prefs.evo_folder = Some(dir);
                app.typed.evo.clear();
                save(app);
                note(app, true, t("Carpeta de EVO guardada.", "EVO's folder saved."));
            }
            None => note(
                app,
                false,
                t(
                    "Esa carpeta no tiene content.kspkg, o no encuentro las partidas guardadas de EVO.",
                    "That folder has no content.kspkg, or EVO's saved games can't be found.",
                ),
            ),
        },
        Some(Ask::Reset) => {
            app.prefs.evo_folder = None;
            app.evo = gt_evo::game::Game::find().map(Arc::new);
            save(app);
        }
        Some(Ask::Open(p)) => library::open_path(&p),
        None => {}
    }
}

fn folders(app: &mut App, ui: &mut egui::Ui) {
    let tracks = library::tracks_dir();
    let custom = app.prefs.tracks_folder.is_some();
    match row(
        ui,
        t("Pistas construidas", "Built tracks"),
        Some(&tracks),
        &mut app.typed.tracks,
        custom,
    ) {
        Some(Ask::Use(dir)) => match std::fs::create_dir_all(&dir) {
            Ok(()) => {
                app.prefs.tracks_folder = Some(dir);
                app.typed.tracks.clear();
                save(app);
                note(
                    app,
                    true,
                    t(
                        "Las próximas pistas se construirán ahí. Las de antes se quedan donde estaban.",
                        "The next tracks are built there. Earlier ones stay where they were.",
                    ),
                );
            }
            Err(e) => note(
                app,
                false,
                &format!(
                    "{}: {e}",
                    t("No se puede usar esa carpeta", "That folder can't be used")
                ),
            ),
        },
        Some(Ask::Reset) => {
            app.prefs.tracks_folder = None;
            save(app);
        }
        Some(Ask::Open(p)) => library::open_path(&p),
        None => {}
    }
    ui.add_space(8.0);
    let cache = library::cache_dir();
    let custom = app.prefs.cache_folder.is_some();
    match row(
        ui,
        t("Descargas (mapas, alturas, fotos)", "Downloads (maps, heights, photos)"),
        Some(&cache),
        &mut app.typed.cache,
        custom,
    ) {
        Some(Ask::Use(dir)) => match std::fs::create_dir_all(&dir) {
            Ok(()) => {
                app.prefs.cache_folder = Some(dir);
                app.typed.cache.clear();
                save(app);
                note(
                    app,
                    true,
                    t(
                        "Las descargas se guardarán ahí; lo ya descargado se vuelve a bajar si hace falta.",
                        "Downloads are kept there; what was already downloaded is fetched again if needed.",
                    ),
                );
            }
            Err(e) => note(
                app,
                false,
                &format!(
                    "{}: {e}",
                    t("No se puede usar esa carpeta", "That folder can't be used")
                ),
            ),
        },
        Some(Ask::Reset) => {
            app.prefs.cache_folder = None;
            save(app);
        }
        Some(Ask::Open(p)) => library::open_path(&p),
        None => {}
    }
    ui.add_space(8.0);
    ui.label(theme::strong(t("Tramos y ajustes", "Stages and settings")));
    let data = library::data_dir();
    ui.horizontal(|ui| {
        ui.label(theme::muted(data.display().to_string()));
        if ui.button(t("Abrir", "Open")).clicked() {
            library::open_path(&data);
        }
    });
}

/// A folder: its name, where it is (or that it wasn't found), Open, and a field to change it;
/// `custom`: it was given here, so it can go back to the default.
fn row(ui: &mut egui::Ui, name: &str, now: Option<&Path>, typed: &mut String, custom: bool) -> Option<Ask> {
    let mut ask = None;
    ui.label(theme::strong(name));
    ui.horizontal(|ui| {
        match now {
            Some(p) => {
                ui.label(theme::muted(p.display().to_string()));
                if ui.button(t("Abrir", "Open")).clicked() {
                    ask = Some(Ask::Open(p.to_path_buf()));
                }
            }
            None => {
                ui.label(egui::RichText::new(t("No encontrado", "Not found")).color(theme::ROAD));
            }
        }
        if custom && ui.button(t("Volver a lo de siempre", "Back to the default")).clicked() {
            ask = Some(Ask::Reset);
        }
    });
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(typed)
                .hint_text(t("Otra carpeta…", "Another folder…"))
                .desired_width(460.0),
        );
        let path = typed.trim().trim_matches('"');
        if ui
            .add_enabled(
                !path.is_empty(),
                egui::Button::new(t("Usar esta carpeta", "Use this folder")),
            )
            .clicked()
        {
            ask = Some(Ask::Use(PathBuf::from(path)));
        }
    });
    ask
}

fn about(ui: &mut egui::Ui) {
    ui.label(format!("Groundtruth {}", env!("CARGO_PKG_VERSION")));
    ui.label(theme::muted(t(
        "Software libre (GPL-3.0). Pistas de carreteras reales a partir de datos abiertos.",
        "Free software (GPL-3.0). Tracks of real roads from open data.",
    )));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.hyperlink_to(t("Código fuente en GitHub", "Source code on GitHub"), REPO);
        ui.label(theme::muted("·"));
        ui.hyperlink_to("ayozetr", AUTHOR);
    });
    ui.add_space(4.0);
    ui.hyperlink_to(t("Apoya el proyecto en Ko-fi", "Support the project on Ko-fi"), KOFI);
}

fn save(app: &mut App) {
    if let Err(e) = library::save_prefs(&app.prefs) {
        let text = format!(
            "{}: {e:#}",
            t("No se pudieron guardar los ajustes", "The settings couldn't be saved")
        );
        app.typed.note = Some((false, text));
    }
}

fn note(app: &mut App, ok: bool, text: &str) {
    app.typed.note = Some((ok, text.to_string()));
}
