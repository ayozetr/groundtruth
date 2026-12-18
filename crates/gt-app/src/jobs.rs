//! Planning and building run on their own threads and report back through a channel, so the
//! window never waits on the network.

use crate::library::{Settings, Stage, Summary, Ways, thin};
use gt_build::{Event, Options, Plan};
use gt_geo::LatLon;
use gt_track::pacenotes::{self, Note};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

/// A planned stage, ready to review and to build.
pub struct Planned {
    pub plan: Plan,
    /// The reach the plan's heights were loaded for: building further needs a new plan.
    pub reach: f64,
    pub summary: Summary,
    pub notes: Vec<Note>,
    /// For each note, where it starts on the map.
    pub note_at: Vec<LatLon>,
}

pub enum Msg {
    Event(Event),
    /// A plan for the request numbered so; older requests' answers are ignored.
    Planned(u64, Result<Box<Planned>, String>),
    Built(Result<Option<PathBuf>, String>),
}

pub fn options(stage: &Stage, settings: &Settings) -> Options {
    Options {
        waypoints: stage.waypoints.iter().map(|p| LatLon::new(p[0], p[1])).collect(),
        name: Some(stage.name.clone()).filter(|n| !n.trim().is_empty()),
        id: Some(stage.id.clone()).filter(|n| !n.is_empty()),
        country: stage.country.clone(),
        city: stage.city.clone(),
        reach: settings.reach,
        out: crate::library::tracks_dir(),
        cache: gt_geo::http::Client::default_cache_dir(),
        formats: vec![gt_build::Format::Ac],
        elevation: gt_build::ElevationSource::Auto,
        ortho: if settings.ortho {
            gt_build::OrthoSource::Auto
        } else {
            gt_build::OrthoSource::None
        },
        ortho_res: 0.5,
        trees: settings.trees,
        tree_spacing: 7.0,
        tree_reach: settings.tree_reach,
        buildings: settings.buildings,
        building_reach: settings.building_reach,
        directions: match settings.ways {
            Ways::Up => gt_track::Directions::Forward,
            Ways::Down => gt_track::Directions::Reverse,
            Ways::Both => gt_track::Directions::Both,
        },
        racing_line: settings.racing_line,
    }
}

/// Finds the route for `stage` on a thread; the answer comes back as [`Msg::Planned`] with `ticket`.
pub fn plan(stage: &Stage, ticket: u64, tx: Sender<Msg>, ctx: egui::Context) {
    let o = options(stage, &stage.settings);
    std::thread::spawn(move || {
        let mut quiet = |_: Event| {};
        let result = gt_build::plan(&o, &mut quiet)
            .map_err(|e| format!("{e:#}"))
            .map(|plan| {
                let p = &plan.profile;
                let route: Vec<[f64; 2]> = plan.points().iter().map(|q| [q.lat, q.lon]).collect();
                let profile: Vec<[f64; 2]> = p.s.iter().zip(&p.height).map(|(s, h)| [*s, *h]).collect();
                let summary = Summary {
                    length_m: p.length(),
                    h_min: p.height.iter().copied().fold(f64::MAX, f64::min),
                    h_max: p.height.iter().copied().fold(f64::MIN, f64::max),
                    roads: plan.names.clone(),
                    route: thin(&route, 400),
                    profile: thin(&profile, 300),
                };
                let line = gt_track::AiPath::build_with(p, plan.h_ref, o.racing_line);
                let notes = pacenotes::notes(&line);
                let note_at = notes
                    .iter()
                    .map(|n| {
                        let i = p.s.partition_point(|&s| s < n.start).min(p.len() - 1);
                        plan.frame.to_latlon(p.east[i], p.north[i])
                    })
                    .collect();
                Box::new(Planned {
                    plan,
                    reach: o.reach,
                    summary,
                    notes,
                    note_at,
                })
            });
        let _ = tx.send(Msg::Planned(ticket, result));
        ctx.request_repaint();
    });
}

/// Builds on a thread, from `planned` when it still fits the settings, else from scratch.
pub fn build(stage: &Stage, planned: Option<Planned>, tx: Sender<Msg>, ctx: egui::Context) {
    let o = options(stage, &stage.settings);
    std::thread::spawn(move || {
        let events = tx.clone();
        let c = ctx.clone();
        let mut report = move |e: Event| {
            let _ = events.send(Msg::Event(e));
            c.request_repaint();
        };
        let result = match planned {
            Some(p) if p.reach >= o.reach => {
                // The plan's events were not shown while reviewing: show where it stands.
                for stage in [
                    gt_build::Stage::Roads,
                    gt_build::Stage::Elevation,
                    gt_build::Stage::Route,
                ] {
                    report(Event {
                        stage,
                        text: "ready".into(),
                        step: None,
                    });
                }
                gt_build::build(&o, p.plan, &mut report)
            }
            _ => gt_build::generate(&o, &mut report),
        };
        let _ = tx.send(Msg::Built(result.map_err(|e| format!("{e:#}"))));
        ctx.request_repaint();
    });
}
