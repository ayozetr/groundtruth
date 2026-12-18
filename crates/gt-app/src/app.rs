//! The app's state and the screens it moves through: your stages, marking and reviewing one,
//! building it, and the finished track.

use crate::jobs::{self, Msg, Planned};
use crate::library::{self, Built, Stage};
use crate::text::t;
use egui::Pos2;
use gt_build::Event;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;
use walkers::{HttpOptions, HttpTiles, MapMemory};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Editor,
    Building,
    Result,
}

/// What the editor's side panel shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideTab {
    Points,
    Roadbook,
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
    /// Taken out while the map is drawn, put back after.
    pub tiles: Option<HttpTiles>,
    pub tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pub events: Vec<Event>,
    pub build_started: Option<Instant>,
    pub build_error: Option<String>,
    pub install_message: Option<String>,
    pub ac_folder: String,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::theme::install(&cc.egui_ctx);
        let (tx, rx) = channel();
        let options = HttpOptions {
            cache: Some(gt_geo::http::Client::default_cache_dir().join("map-tiles")),
            user_agent: Some(walkers::HeaderValue::from_static(gt_geo::http::USER_AGENT)),
            ..Default::default()
        };
        let tiles = HttpTiles::with_options(
            walkers::sources::OpenTopoMap(walkers::sources::OpenTopoServer::A),
            options,
            cc.egui_ctx.clone(),
        );
        let library = library::load_all();
        App {
            screen: Screen::Home,
            library,
            stage: Stage::new(),
            planned: None,
            ticket: 0,
            planning: false,
            plan_error: None,
            tab: SideTab::Points,
            note: None,
            hover_point: None,
            dragging: None,
            marker_pos: Vec::new(),
            fit_map: false,
            map: MapMemory::default(),
            tiles: Some(tiles),
            tx,
            rx,
            events: Vec::new(),
            build_started: None,
            build_error: None,
            install_message: None,
            ac_folder: String::new(),
        }
    }

    /// Opens `stage` in the editor, planning it again if it has a route.
    pub fn open(&mut self, stage: Stage, ctx: &egui::Context) {
        self.stage = stage;
        self.planned = None;
        self.plan_error = None;
        self.note = None;
        self.dragging = None;
        self.tab = SideTab::Points;
        self.install_message = None;
        self.screen = Screen::Editor;
        if self.stage.waypoints.len() >= 2 {
            self.fit_map = true;
            self.replan(ctx);
        } else if let Some(last) = self.library.iter().find_map(|s| s.summary.as_ref()) {
            // A new stage starts where the last one was.
            let p = last.route[last.route.len() / 2];
            self.map.center_at(walkers::lat_lon(p[0], p[1]));
            let _ = self.map.set_zoom(12.0);
        } else {
            self.map.center_at(walkers::lat_lon(40.2, -3.7));
            let _ = self.map.set_zoom(6.0);
        }
    }

    pub fn replan(&mut self, ctx: &egui::Context) {
        if self.stage.waypoints.len() < 2 {
            self.planned = None;
            self.planning = false;
            return;
        }
        self.ticket += 1;
        self.planning = true;
        self.plan_error = None;
        jobs::plan(&self.stage, self.ticket, self.tx.clone(), ctx.clone());
    }

    pub fn start_build(&mut self, ctx: &egui::Context) {
        self.events.clear();
        self.build_error = None;
        self.build_started = Some(Instant::now());
        self.screen = Screen::Building;
        let planned = self.planned.take().map(|p| *p);
        jobs::build(&self.stage, planned, self.tx.clone(), ctx.clone());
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
                            self.plan_error = Some(e);
                        }
                    }
                }
                Msg::Planned(..) => {}
                Msg::Event(e) => self.events.push(e),
                Msg::Built(Ok(folder)) => {
                    self.stage.built = folder.map(|folder| Built {
                        folder,
                        kn5_mb: self.kn5_mb(),
                        grid: self.grid_spots(),
                    });
                    self.save();
                    self.screen = Screen::Result;
                }
                Msg::Built(Err(e)) => self.build_error = Some(e),
            }
        }
    }

    /// From the build's "… (27.4 MB of KN5)" line.
    fn kn5_mb(&self) -> f64 {
        self.events
            .iter()
            .filter_map(|e| e.text.split_once(" (")?.1.split_once(" MB of KN5")?.0.parse().ok())
            .next()
            .unwrap_or(0.0)
    }

    /// From the build's "forward: 1379 AI points, 5 grid spots" line.
    fn grid_spots(&self) -> usize {
        self.events
            .iter()
            .filter_map(|e| e.text.strip_suffix(" grid spots")?.rsplit(' ').next()?.parse().ok())
            .next()
            .unwrap_or(0)
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.receive();
        match self.screen {
            Screen::Home => crate::home::show(self, ui),
            Screen::Editor => crate::editor::show(self, ui),
            Screen::Building => crate::building::show(self, ui),
            Screen::Result => crate::result::show(self, ui),
        }
    }
}
