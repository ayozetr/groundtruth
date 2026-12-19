//! Settings: the language, where the games are when Steam doesn't say, where tracks and downloads
//! go, and the project's page and Ko-fi.

use crate::app::App;
use crate::library;
use crate::text::{Lang, set_lang, system_lang, t};
use crate::theme;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

/// The project's page, its author and where to support it.
pub const REPO: &str = "https://github.com/ayozetr/groundtruth";
pub const AUTHOR: &str = "https://github.com/ayozetr";
pub const KOFI: &str = "https://ko-fi.com/ayozetr";

/// The folders the settings can change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Ac,
    Evo,
    Tracks,
    Cache,
}

/// The folder fields as typed, what the last change said (true: it worked), and the system's
/// folder picker while it's open.
#[derive(Default)]
pub struct Typed {
    pub ac: String,
    pub evo: String,
    pub tracks: String,
    pub cache: String,
    pub note: Option<(bool, String)>,
    pub picking: Option<(Which, Receiver<Option<PathBuf>>)>,
}

impl Typed {
    fn field(&mut self, which: Which) -> &mut String {
        match which {
            Which::Ac => &mut self.ac,
            Which::Evo => &mut self.evo,
            Which::Tracks => &mut self.tracks,
            Which::Cache => &mut self.cache,
        }
    }
}

/// What a folder row asks for.
pub enum Ask {
    Use(PathBuf),
    Pick(Option<PathBuf>),
    Reset,
    Open(PathBuf),
}

/// A path as typed or pasted: spaces and the quotes Windows' "Copy as path" adds taken off.
pub fn typed_path(s: &str) -> Option<PathBuf> {
    let s = s.trim().trim_matches('"').trim();
    (!s.is_empty()).then(|| PathBuf::from(s))
}

/// Takes the folder the system's dialog gave, if it has, and uses it as if typed; called every
/// frame, whatever the screen (the result screen asks for AC's folder too).
pub fn poll(app: &mut App, ctx: &egui::Context) {
    // A folder picked in the system's dialog is used as if typed.
    if let Some((which, rx)) = &app.typed.picking {
        let which = *which;
        match rx.try_recv() {
            Ok(picked) => {
                app.typed.picking = None;
                if let Some(dir) = picked {
                    apply(app, which, Ask::Use(dir));
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => app.typed.picking = None,
        }
    }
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
        "Se buscan en las bibliotecas de Steam. Si no aparecen, elige su carpeta.",
        "They're looked up in Steam's libraries. If one isn't found, pick its folder.",
    )));
    ui.add_space(6.0);
    let ac = app.ac.clone();
    let custom = app.prefs.ac_folder.is_some();
    let busy = app.typed.picking.is_some();
    if let Some(ask) = row(ui, "Assetto Corsa", ac.as_deref(), &mut app.typed.ac, custom, busy) {
        apply(app, Which::Ac, ask);
    }
    ui.add_space(10.0);
    let evo = app.evo.as_ref().map(|g| g.dir.clone());
    let custom = app.prefs.evo_folder.is_some();
    if let Some(ask) = row(
        ui,
        "Assetto Corsa EVO",
        evo.as_deref(),
        &mut app.typed.evo,
        custom,
        busy,
    ) {
        apply(app, Which::Evo, ask);
    }
}

fn folders(app: &mut App, ui: &mut egui::Ui) {
    let busy = app.typed.picking.is_some();
    let tracks = library::tracks_dir();
    let custom = app.prefs.tracks_folder.is_some();
    let name = t("Pistas construidas", "Built tracks");
    if let Some(ask) = row(ui, name, Some(&tracks), &mut app.typed.tracks, custom, busy) {
        apply(app, Which::Tracks, ask);
    }
    ui.add_space(10.0);
    let cache = library::cache_dir();
    let custom = app.prefs.cache_folder.is_some();
    let name = t("Descargas (mapas, alturas, fotos)", "Downloads (maps, heights, photos)");
    if let Some(ask) = row(ui, name, Some(&cache), &mut app.typed.cache, custom, busy) {
        apply(app, Which::Cache, ask);
    }
    ui.add_space(10.0);
    ui.label(theme::strong(t("Tramos y ajustes", "Stages and settings")));
    let data = library::data_dir();
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::muted(data.display().to_string()));
        if ui.button(t("Abrir", "Open")).clicked() {
            open(&data);
        }
    });
}

/// Does what a folder row asked.
pub fn apply(app: &mut App, which: Which, ask: Ask) {
    match ask {
        Ask::Open(p) => open(&p),
        Ask::Pick(start) => {
            let (tx, rx) = channel();
            let title = t("Elige una carpeta", "Pick a folder");
            // Its own thread, so the app keeps drawing while the dialog is open.
            std::thread::spawn(move || {
                let mut dialog = rfd::FileDialog::new().set_title(title);
                if let Some(dir) = start.filter(|d| d.is_dir()) {
                    dialog = dialog.set_directory(dir);
                }
                let _ = tx.send(dialog.pick_folder());
            });
            app.typed.picking = Some((which, rx));
        }
        Ask::Reset => {
            match which {
                Which::Ac => {
                    app.prefs.ac_folder = None;
                    app.ac = gt_ac::install::find_ac();
                }
                Which::Evo => {
                    app.prefs.evo_folder = None;
                    app.evo = gt_evo::game::Game::find().map(Arc::new);
                }
                Which::Tracks => app.prefs.tracks_folder = None,
                Which::Cache => app.prefs.cache_folder = None,
            }
            app.typed.note = None;
            save(app);
        }
        Ask::Use(dir) => {
            let result = use_folder(app, which, dir);
            match result {
                Ok(text) => {
                    app.typed.field(which).clear();
                    note(app, true, text);
                }
                Err(text) => note(app, false, &text),
            }
        }
    }
}

/// Checks a folder for `which` and keeps it; what to tell the user.
fn use_folder(app: &mut App, which: Which, dir: PathBuf) -> Result<&'static str, String> {
    match which {
        Which::Ac => {
            if !dir.join("content").join("tracks").is_dir() {
                return Err(t(
                    "Esa carpeta no tiene content/tracks: no parece la de Assetto Corsa.",
                    "That folder has no content/tracks: it doesn't look like Assetto Corsa's.",
                )
                .into());
            }
            app.remember_ac(dir);
            Ok(t("Carpeta de Assetto Corsa guardada.", "Assetto Corsa's folder saved."))
        }
        Which::Evo => {
            let game = gt_evo::game::Game::at(&dir).ok_or_else(|| {
                t(
                    "Esa carpeta no tiene content.kspkg, o no encuentro las partidas guardadas de EVO.",
                    "That folder has no content.kspkg, or EVO's saved games can't be found.",
                )
                .to_string()
            })?;
            app.evo = Some(Arc::new(game));
            app.prefs.evo_folder = Some(dir);
            save(app);
            Ok(t("Carpeta de EVO guardada.", "EVO's folder saved."))
        }
        Which::Tracks | Which::Cache => {
            std::fs::create_dir_all(&dir).map_err(|e| {
                format!(
                    "{}: {e}",
                    t("No se puede usar esa carpeta", "That folder can't be used")
                )
            })?;
            if which == Which::Tracks {
                app.prefs.tracks_folder = Some(dir);
            } else {
                app.prefs.cache_folder = Some(dir);
            }
            save(app);
            Ok(if which == Which::Tracks {
                t(
                    "Las próximas pistas se construirán ahí. Las de antes se quedan donde estaban.",
                    "The next tracks are built there. Earlier ones stay where they were.",
                )
            } else {
                t(
                    "Las descargas se guardarán ahí; lo ya descargado se vuelve a bajar si hace falta.",
                    "Downloads are kept there; what was already downloaded is fetched again if needed.",
                )
            })
        }
    }
}

/// A folder: its name, where it is (or that it wasn't found), Open, Pick… for the system's dialog,
/// and a field to type or paste one; `custom`: it was given here, so it can go back to the default;
/// `busy`: a dialog is already open.
fn row(ui: &mut egui::Ui, name: &str, now: Option<&Path>, typed: &mut String, custom: bool, busy: bool) -> Option<Ask> {
    let mut ask = None;
    ui.label(theme::strong(name));
    ui.horizontal_wrapped(|ui| {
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
        if ui
            .add_enabled(!busy, egui::Button::new(t("Elegir carpeta…", "Pick a folder…")))
            .clicked()
        {
            ask = Some(Ask::Pick(now.map(Path::to_path_buf)));
        }
        ui.add(
            egui::TextEdit::singleline(typed)
                .hint_text(t("o escribe o pega la ruta", "or type or paste the path"))
                .desired_width(360.0),
        );
        let path = typed_path(typed);
        if ui
            .add_enabled(path.is_some(), egui::Button::new(t("Usar", "Use")))
            .clicked()
            && let Some(p) = path
        {
            ask = Some(Ask::Use(p));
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

/// Opens a folder in the system's file manager, making it first if it isn't there yet (a file
/// manager shown a missing folder opens somewhere else).
fn open(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    library::open_path(dir);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_path_loses_spaces_and_the_quotes_windows_adds() {
        assert_eq!(
            typed_path("  \"C:\\Games\\Assetto Corsa\"  "),
            Some(PathBuf::from("C:\\Games\\Assetto Corsa"))
        );
        assert_eq!(
            typed_path("/home/me/Assetto Corsa "),
            Some(PathBuf::from("/home/me/Assetto Corsa"))
        );
        assert_eq!(typed_path(" \"\" "), None);
    }
}
