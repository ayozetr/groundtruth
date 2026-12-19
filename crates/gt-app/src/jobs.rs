//! Planning and building run on their own threads and report back through a channel, so the
//! window never waits on the network.

use crate::library::{Settings, Stage, Summary, Ways, thin};
use gt_build::{Event, Options, Plan};
use gt_geo::LatLon;
use gt_track::pacenotes::{self, Note};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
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
    /// From the start gate to the finish gate.
    pub timed_m: f64,
}

pub enum Msg {
    /// Progress of the build numbered so.
    Event(u64, Event),
    /// A plan for the request numbered so; older requests' answers are ignored.
    Planned(u64, Result<Box<Planned>, String>),
    Built(u64, Result<Option<PathBuf>, String>),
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
        cache: crate::library::cache_dir(),
        formats: if settings.evo {
            vec![gt_build::Format::Ac, gt_build::Format::Evo]
        } else {
            vec![gt_build::Format::Ac]
        },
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
        barriers: settings.barriers,
        side_roads: settings.side_roads,
        far_ground: settings.far_ground,
        building_reach: settings.building_reach,
        directions: match settings.ways {
            Ways::Up => gt_track::Directions::Forward,
            Ways::Down => gt_track::Directions::Reverse,
            Ways::Both => gt_track::Directions::Both,
        },
        racing_line: settings.racing_line,
        cancel: None,
        install_evo: false,
        preview: true,
    }
}

/// Finds the route for `stage` on a thread; the answer comes back as [`Msg::Planned`] with `ticket`.
/// Runs `work` and turns a panic into an error, so the window always gets an answer.
fn guarded<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|panic| {
        let what = panic
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        Err(format!("internal error: {what}"))
    })
}

/// Finds the route for `stage` on a thread; the answer comes back as [`Msg::Planned`] with `ticket`.
pub fn plan(stage: &Stage, ticket: u64, tx: Sender<Msg>, ctx: egui::Context) {
    let o = options(stage, &stage.settings);
    let ways = stage.settings.ways;
    std::thread::spawn(move || {
        let result = guarded(|| {
            let mut quiet = |_: Event| {};
            let plan = gt_build::plan(&o, &mut quiet).map_err(|e| format!("{e:#}"))?;
            Ok(planned(plan, &o, ways))
        });
        let _ = tx.send(Msg::Planned(ticket, result));
        ctx.request_repaint();
    });
}

fn planned(plan: Plan, o: &Options, ways: Ways) -> Box<Planned> {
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
    // The roadbook reads the way the stage is driven; both ways, the way it was marked.
    let reversed;
    let driven = if ways == Ways::Down {
        reversed = p.reversed();
        &reversed
    } else {
        p
    };
    let line = gt_track::AiPath::build_with(driven, plan.h_ref, o.racing_line);
    // As the co-driver reads them: from the start gate to the finish gate.
    let start = gt_track::layout::START_GATE_M;
    let finish = driven.length() - gt_track::layout::runoff(driven.length());
    let notes = pacenotes::timed(&pacenotes::notes(&line), start, finish);
    let note_at = notes
        .iter()
        .map(|n| {
            let i = driven.s.partition_point(|&s| s < n.start + start).min(driven.len() - 1);
            plan.frame.to_latlon(driven.east[i], driven.north[i])
        })
        .collect();
    Box::new(Planned {
        plan,
        reach: o.reach,
        summary,
        notes,
        note_at,
        timed_m: finish - start,
    })
}

/// Builds on a thread, from `planned` when it still fits the settings, else from scratch. Its
/// messages carry `ticket`; `cancel` stops it at its next step.
pub fn build(
    stage: &Stage,
    planned: Option<Planned>,
    ticket: u64,
    cancel: Arc<AtomicBool>,
    tx: Sender<Msg>,
    ctx: egui::Context,
) {
    let mut o = options(stage, &stage.settings);
    o.cancel = Some(cancel);
    std::thread::spawn(move || {
        let events = tx.clone();
        let c = ctx.clone();
        let mut report = move |e: Event| {
            let _ = events.send(Msg::Event(ticket, e));
            c.request_repaint();
        };
        let result = guarded(|| {
            let built = match planned {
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
            built.map_err(|e| format!("{e:#}"))
        });
        let _ = tx.send(Msg::Built(ticket, result));
        ctx.request_repaint();
    });
}
