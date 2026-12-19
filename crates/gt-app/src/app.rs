//! The app's state and the screens it moves through: your stages, marking and reviewing one,
//! building it, and the finished track.

use crate::basemap::Basemap;
use crate::jobs::{self, Msg, Planned};
use crate::library::{self, Built, Prefs, Stage, Ways};
use crate::text::t;
use egui::Pos2;
use gt_build::Event;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;
use walkers::{HttpTiles, MapMemory};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Editor,
    Building,
    Result,
}

/// What the home screen shows, picked in its side rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeTab {
    Stages,
    Installed,
    Settings,
}

/// What the editor's side panel shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideTab {
    Points,
    Roadbook,
}

/// What the app finds of the machine at start: the maps' tile downloads, Assetto Corsa, EVO.
pub struct Env {
    pub tiles: bool,
    /// Plan routes (over the network); off in tests.
    pub plan: bool,
    pub ac: Option<PathBuf>,
    pub evo: Option<Arc<gt_evo::game::Game>>,
}

impl Env {
    pub fn system() -> Self {
        Env {
            tiles: true,
            plan: true,
            ac: gt_ac::install::find_ac(),
            evo: gt_evo::game::Game::find().map(Arc::new),
        }
    }
}

pub struct App {
    pub screen: Screen,
    pub library: Vec<Stage>,
    /// The stage being marked, built or shown.
    pub stage: Stage,
    pub planned: Option<Box<Planned>>,
    /// The latest plan asked for; answers to older ones are dropped.
    pub ticket: u64,
    pub planning: bool,
    pub plan_error: Option<String>,
    pub tab: SideTab,
    pub home_tab: HomeTab,
    /// The settings' folder fields as typed (AC, EVO, tracks, downloads), and what the last
    /// change said.
    pub typed: crate::settings::Typed,
    /// The installed tracks' page.
    pub installed: crate::installed::State,
    /// The finished track's 3D preview, once read.
    pub preview: Option<crate::preview3d::State>,
    /// The pace note picked in the roadbook.
    pub note: Option<usize>,
    /// The waypoint under the pointer, and the one being dragged.
    pub hover_point: Option<usize>,
    pub dragging: Option<usize>,
    /// Where each waypoint was drawn last frame, to know what the pointer is over.
    pub marker_pos: Vec<Pos2>,
    /// Fit the map to the stage the next time it is drawn.
    pub fit_map: bool,
    pub map: MapMemory,
    /// The two maps' tiles, each taken out while the map is drawn and put back after.
    pub ign: Option<HttpTiles>,
    pub topo: Option<HttpTiles>,
    pub basemap: Basemap,
    pub tx: Sender<Msg>,
    rx: Receiver<Msg>,
    /// The build running or last run, and the switch that stops it.
    pub build_ticket: u64,
    pub cancel: Arc<AtomicBool>,
    pub events: Vec<Event>,
    pub build_started: Option<Instant>,
    pub build_error: Option<String>,
    pub install_message: Option<String>,
    /// Assetto Corsa's folder: found in Steam's libraries, or typed in once and remembered.
    pub ac: Option<PathBuf>,
    pub ac_typed: String,
    /// EVO's install, if Steam has it (looked up once).
    pub evo: Option<std::sync::Arc<gt_evo::game::Game>>,
    pub prefs: Prefs,
    /// A stage the user asked to delete, waiting for them to confirm.
    pub confirm_delete: Option<Stage>,
    /// An EVO install waiting for the user to accept that it changes the game's content.kspkg.
    pub confirm_evo: Option<(PathBuf, Arc<gt_evo::game::Game>)>,
    /// Whether routes are planned (see `Env::plan`).
    plans: bool,
    /// The paste-a-code window, when open: what's typed, and why the last try failed.
    pub import: Option<(String, Option<String>)>,
    /// When a stage code was last copied (the app's clock), for the note saying so.
    pub copied_at: Option<f64>,
    pub search: crate::search::Search,
    /// The points before each change, newest last, for undo.
    pub history: Vec<Vec<[f64; 2]>>,
    /// A start-up check (`GROUNDTRUTH_SMOKE=1`): frames drawn so far; the app shows the editor,
    /// then closes itself and says so.
    pub smoke: Option<u32>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with(&cc.egui_ctx, Env::system())
    }

    /// The app on `ctx` with what it found of the machine in `env`.
    pub fn with(ctx: &egui::Context, env: Env) -> Self {
        crate::theme::install(ctx);
        let (tx, rx) = channel();
        let (ign, topo) = if env.tiles {
            let (ign, topo) = crate::basemap::layers(ctx);
            (Some(ign), Some(topo))
        } else {
            (None, None)
        };
        let prefs = library::load_prefs();
        let ac = env.ac.or_else(|| prefs.ac_folder.clone());
        let evo = env.evo.or_else(|| {
            prefs
                .evo_folder
                .as_deref()
                .and_then(gt_evo::game::Game::at)
                .map(Arc::new)
        });
        App {
            screen: Screen::Home,
            library: library::load_all(),
            stage: Stage::new(),
            planned: None,
            ticket: 0,
            planning: false,
            plan_error: None,
            tab: SideTab::Points,
            home_tab: HomeTab::Stages,
            typed: Default::default(),
            installed: Default::default(),
            preview: None,
            note: None,
            hover_point: None,
            dragging: None,
            marker_pos: Vec::new(),
            fit_map: false,
            map: MapMemory::default(),
            ign,
            topo,
            basemap: Basemap::OpenTopo,
            tx,
            rx,
            build_ticket: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            events: Vec::new(),
            build_started: None,
            build_error: None,
            install_message: None,
            ac,
            ac_typed: String::new(),
            evo,
            plans: env.plan,
            prefs,
            confirm_delete: None,
            confirm_evo: None,
            import: None,
            copied_at: None,
            search: Default::default(),
            history: Vec::new(),
            smoke: std::env::var_os("GROUNDTRUTH_SMOKE").map(|_| 0),
        }
    }

    /// Opens `stage` in the editor, planning it again if it has a route.
    pub fn open(&mut self, stage: Stage, ctx: &egui::Context) {
        self.stage = stage;
        self.planned = None;
        // Whatever plan is still on its way belongs to another stage.
        self.ticket += 1;
        self.planning = false;
        self.plan_error = None;
        self.note = None;
        self.dragging = None;
        self.hover_point = None;
        self.tab = SideTab::Points;
        self.install_message = None;
        self.history.clear();
        self.screen = Screen::Editor;
        if let Some(p) = self.stage.waypoints.first().copied().or_else(|| {
            self.library
                .iter()
                .find_map(|s| s.summary.as_ref().and_then(|m| m.route.first().copied()))
        }) {
            self.basemap = Basemap::for_place(p[0], p[1]);
        }
        if self.stage.waypoints.len() >= 2 {
            self.fit_map = true;
            self.replan(ctx);
        } else if let Some(p) = self
            .library
            .iter()
            .find_map(|s| s.summary.as_ref().and_then(|m| m.route.get(m.route.len() / 2)))
        {
            // A new stage starts where the last one was.
            self.map.center_at(walkers::lat_lon(p[0], p[1]));
            let _ = self.map.set_zoom(12.0);
        } else {
            self.map.center_at(walkers::lat_lon(40.2, -3.7));
            let _ = self.map.set_zoom(6.0);
        }
    }

    /// Keeps the points as they are, before they change.
    pub fn remember(&mut self) {
        self.history.push(self.stage.waypoints.clone());
        if self.history.len() > 50 {
            self.history.remove(0);
        }
    }

    /// Puts the points back as they were before the last change.
    pub fn undo(&mut self, ctx: &egui::Context) {
        if let Some(points) = self.history.pop() {
            self.stage.waypoints = points;
            self.dragging = None;
            self.hover_point = None;
            self.changed(ctx);
        }
    }

    /// The waypoints or settings changed: what was built no longer matches, and the route is
    /// planned again.
    pub fn changed(&mut self, ctx: &egui::Context) {
        self.stage.built = None;
        self.replan(ctx);
    }

    pub fn replan(&mut self, ctx: &egui::Context) {
        // Any answer still on its way is for points that are no longer there.
        self.ticket += 1;
        if self.stage.waypoints.len() < 2 {
            self.planned = None;
            self.planning = false;
            self.stage.summary = None;
            self.note = None;
            return;
        }
        if !self.plans {
            return;
        }
        self.planning = true;
        self.plan_error = None;
        jobs::plan(&self.stage, self.ticket, self.tx.clone(), ctx.clone());
    }

    pub fn start_build(&mut self, ctx: &egui::Context) {
        self.events.clear();
        self.build_error = None;
        self.build_started = Some(Instant::now());
        self.screen = Screen::Building;
        self.build_ticket += 1;
        self.cancel = Arc::new(AtomicBool::new(false));
        let planned = self.planned.take().map(|p| *p);
        jobs::build(
            &self.stage,
            planned,
            self.build_ticket,
            self.cancel.clone(),
            self.tx.clone(),
            ctx.clone(),
        );
    }

    /// Stops the build at its next step and goes back to the route.
    pub fn cancel_build(&mut self, ctx: &egui::Context) {
        self.cancel.store(true, Ordering::Relaxed);
        // Its last messages are dropped.
        self.build_ticket += 1;
        let stage = self.stage.clone();
        self.open(stage, ctx);
    }

    pub fn delete(&mut self, id: &str) {
        if let Err(e) = library::delete(id) {
            self.plan_error = Some(format!("{e:#}"));
        }
        self.library = library::load_all();
    }

    /// Remembers a typed Assetto Corsa folder.
    pub fn remember_ac(&mut self, folder: PathBuf) {
        self.ac = Some(folder.clone());
        self.prefs.ac_folder = Some(folder);
        let _ = library::save_prefs(&self.prefs);
    }

    /// Saves the stage being edited and refreshes the list.
    pub fn save(&mut self) {
        self.stage.updated = library::now();
        if self.stage.id.is_empty() {
            return;
        }
        if let Err(e) = library::save(&self.stage) {
            self.plan_error = Some(format!(
                "{}: {e:#}",
                t("No se pudo guardar el tramo", "The stage couldn't be saved")
            ));
        }
        self.library = library::load_all();
    }

    /// Gives a new stage its name and id from the roads it follows, once a route is found.
    fn name_stage(&mut self, roads: &[String]) {
        if self.stage.name.trim().is_empty() {
            self.stage.name = roads
                .first()
                .cloned()
                .unwrap_or_else(|| t("Carretera real", "Real road").into());
        }
        if self.stage.id.is_empty() {
            let base = gt_build::slug(&self.stage.name);
            let taken = |id: &str| self.library.iter().any(|s| s.id == id);
            let mut id = base.clone();
            let mut n = 2;
            while taken(&id) {
                id = format!("{base}_{n}");
                n += 1;
            }
            self.stage.id = id;
        }
    }

    fn receive(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Planned(ticket, result) if ticket == self.ticket => {
                    self.planning = false;
                    match result {
                        Ok(p) => {
                            self.name_stage(&p.summary.roads);
                            self.stage.summary = Some(p.summary.clone());
                            self.note = self.note.filter(|&i| i < p.notes.len());
                            self.planned = Some(p);
                            self.save();
                        }
                        Err(e) => {
                            self.planned = None;
                            self.plan_error = Some(crate::text::plan_error(&e));
                        }
                    }
                }
                Msg::Event(ticket, e) if ticket == self.build_ticket => self.events.push(e),
                Msg::Built(ticket, result) if ticket == self.build_ticket => match result {
                    Ok(folder) => {
                        let layouts = if self.stage.settings.ways == Ways::Both {
                            2.0
                        } else {
                            1.0
                        };
                        self.stage.built = folder.map(|folder| Built {
                            folder,
                            kn5_mb: kn5_mb(&self.events) / layouts,
                            grid: grid_spots(&self.events),
                        });
                        self.save();
                        self.screen = Screen::Result;
                    }
                    Err(e) => self.build_error = Some(e),
                },
                // Answers to plans and builds since replaced or cancelled.
                Msg::Planned(..) | Msg::Event(..) | Msg::Built(..) => {}
            }
        }
    }
}

/// From the build's "<folder> (27.4 MB of KN5)" line; the folder may hold " (" itself.
fn kn5_mb(events: &[Event]) -> f64 {
    events
        .iter()
        .filter_map(|e| e.text.rsplit_once(" (")?.1.strip_suffix(" MB of KN5)")?.parse().ok())
        .next()
        .unwrap_or(0.0)
}

/// From the build's "forward: 1379 AI points, 5 grid spots" line.
fn grid_spots(events: &[Event]) -> usize {
    events
        .iter()
        .filter_map(|e| e.text.strip_suffix(" grid spots")?.rsplit(' ').next()?.parse().ok())
        .next()
        .unwrap_or(0)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

impl App {
    /// One frame: answers from the threads, then the screen.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        crate::settings::poll(self, ui.ctx());
        if let Some(n) = self.smoke.as_mut() {
            *n += 1;
            match *n {
                5 => self.open(Stage::new(), ui.ctx()),
                10 => {
                    println!("smoke ok: drew the home screen and the editor");
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                _ => {}
            }
            ui.ctx().request_repaint();
        }
        self.receive();
        self.search.receive();
        match self.screen {
            Screen::Home => crate::home::show(self, ui),
            Screen::Editor => crate::editor::show(self, ui),
            Screen::Building => crate::building::show(self, ui),
            Screen::Result => crate::result::show(self, ui),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(text: &str) -> Event {
        Event {
            stage: gt_build::Stage::Ac,
            text: text.into(),
            step: None,
        }
    }

    /// The build's real lines; a Windows folder can hold " (" too.
    #[test]
    fn size_and_grid_come_from_the_build_lines() {
        let events = [
            ev(r"C:\Users\Ana (Work)\groundtruth\tracks\gt_x (27.4 MB of KN5)"),
            ev("forward: 1379 AI points, 5 grid spots"),
        ];
        assert_eq!(kn5_mb(&events), 27.4);
        assert_eq!(grid_spots(&events), 5);
    }
}
