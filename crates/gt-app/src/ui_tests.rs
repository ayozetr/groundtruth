//! The app driven as a user would, headless: it opens, each screen shows what it should, and the
//! buttons do what they say. Nothing here goes to the network (no map tiles, no route planning)
//! and the stages live in a folder of the tests' own. Texts are the English ones (no language is
//! picked in tests).

use crate::app::{App, Env, Screen};
use crate::library::{self, Built, Stage, Summary};
use egui::{Event, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// Tests share the data folder, so they take turns, each starting from an empty one.
static TURN: Mutex<()> = Mutex::new(());

fn fresh_data() -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = library::TEST_DATA_DIR
        .get_or_init(|| std::env::temp_dir().join(format!("gt-app-ui-tests-{}", std::process::id())))
        .clone();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    (guard, dir)
}

fn offline() -> Env {
    Env {
        tiles: false,
        ac: None,
        evo: None,
    }
}

/// The app in a window the size it opens at, built on the harness's own context.
struct Ui {
    env: Option<Env>,
    app: Option<App>,
}

fn harness(env: Env) -> Harness<'static, Ui> {
    Harness::builder().with_size(vec2(1280.0, 820.0)).build_ui_state(
        |ui, s: &mut Ui| {
            let env = s.env.take();
            let app = s
                .app
                .get_or_insert_with(|| App::with(ui.ctx(), env.expect("first frame")));
            app.draw(ui);
        },
        Ui {
            env: Some(env),
            app: None,
        },
    )
}

fn app<'a>(h: &'a mut Harness<'static, Ui>) -> &'a mut App {
    h.state_mut().app.as_mut().expect("drawn once")
}

fn click_at(h: &mut Harness<'static, Ui>, at: Pos2, button: PointerButton) {
    h.event(Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run();
}

/// A stage as the library keeps it after a build, with one point (so opening it plans nothing).
fn saved_stage() -> Stage {
    let mut s = Stage::new();
    s.id = "gt_test_stage".into();
    s.name = "Test Stage".into();
    s.city = "Candelaria".into();
    s.country = "Spain".into();
    s.waypoints = vec![[28.37494, -16.3681]];
    s.summary = Some(Summary {
        length_m: 6950.0,
        h_min: 91.0,
        h_max: 280.0,
        roads: vec!["TF-28".into()],
        route: vec![[28.37494, -16.3681], [28.39, -16.36], [28.40831, -16.33567]],
        profile: vec![[0.0, 91.0], [3000.0, 200.0], [6950.0, 280.0]],
    });
    library::save(&s).unwrap();
    s
}

#[test]
fn opens_on_your_stages_with_the_version_and_links() {
    let (_turn, _) = fresh_data();
    let mut h = harness(offline());
    h.run();
    assert_eq!(app(&mut h).screen, Screen::Home);
    h.get_by_label("Your stages");
    h.get_by_label("Mark a new stage");
    h.get_by_label_contains(&format!("Groundtruth {}", env!("CARGO_PKG_VERSION")));
    for link in ["Source", "ayozetr", "Buy me a coffee on Ko-fi"] {
        h.get_by_label(link);
    }
}

#[test]
fn a_new_stage_opens_the_editor_with_its_legend() {
    let (_turn, _) = fresh_data();
    let mut h = harness(offline());
    h.run();
    h.get_by_label("Mark a new stage").click();
    h.run();
    assert_eq!(app(&mut h).screen, Screen::Editor);
    h.get_by_label("What the track has");
    h.get_by_label("Build the stage");
    h.get_by_label("Guardrails and walls");
    // No EVO on this machine: no EVO option.
    assert!(h.query_by_label_contains("Assetto Corsa EVO").is_none());
    // A route needs two points: building isn't offered yet.
    assert!(app(&mut h).stage.waypoints.is_empty());
}

#[test]
fn the_evo_option_shows_when_evo_is_there() {
    let (_turn, dir) = fresh_data();
    let game = gt_evo::game::Game {
        dir: dir.clone(),
        schemas: dir.join("x.exe"),
        mods: dir.join("mods"),
    };
    let mut h = harness(Env {
        evo: Some(Arc::new(game)),
        ..offline()
    });
    h.run();
    h.get_by_label("Mark a new stage").click();
    h.run();
    h.get_by_label("Also for Assetto Corsa EVO (experimental)").click();
    h.run();
    assert!(app(&mut h).stage.settings.evo);
}

#[test]
fn a_saved_stage_is_listed_opened_and_deleted() {
    let (_turn, dir) = fresh_data();
    saved_stage();
    let mut h = harness(offline());
    h.run();
    assert_eq!(app(&mut h).library.len(), 1);
    // Its sheet is the first card; a click opens it.
    let card = pos2(175.0, 150.0);
    click_at(&mut h, card, PointerButton::Primary);
    assert_eq!(app(&mut h).screen, Screen::Editor);
    assert_eq!(app(&mut h).stage.id, "gt_test_stage");
    h.get_by_label("‹ Your stages").click();
    h.run();
    assert_eq!(app(&mut h).screen, Screen::Home);
    // Right-click, delete, confirm.
    click_at(&mut h, card, PointerButton::Secondary);
    h.get_by_label("Delete this stage…").click();
    h.run();
    h.get_by_label("Delete").click();
    h.run();
    assert!(app(&mut h).library.is_empty());
    assert!(!dir.join("stages").join("gt_test_stage.json").exists());
}

#[test]
fn the_result_offers_each_install_and_says_when_ac_is_missing() {
    let (_turn, dir) = fresh_data();
    let folder = dir.join("tracks").join("gt_test_stage");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.with_extension("kspkg"), b"package").unwrap();
    let game = gt_evo::game::Game {
        dir: dir.clone(),
        schemas: dir.join("x.exe"),
        mods: dir.join("mods"),
    };
    let mut h = harness(Env {
        evo: Some(Arc::new(game)),
        ..offline()
    });
    h.run();
    {
        let a = app(&mut h);
        a.stage = saved_stage();
        a.stage.built = Some(Built {
            folder: folder.clone(),
            kn5_mb: 29.7,
            grid: 5,
        });
        a.screen = Screen::Result;
    }
    h.run();
    h.get_by_label("Install in EVO");
    h.get_by_label("Open the folder");
    h.get_by_label("Install in Assetto Corsa").click();
    h.run();
    h.get_by_label_contains("Assetto Corsa isn't in any of your Steam libraries");
    h.get_by_label("Back to the route").click();
    h.run();
    assert_eq!(app(&mut h).screen, Screen::Editor);
}

#[test]
fn cancelling_a_build_goes_back_to_the_route() {
    let (_turn, _) = fresh_data();
    let mut h = harness(offline());
    h.run();
    let cancel = {
        let a = app(&mut h);
        a.stage = saved_stage();
        a.screen = Screen::Building;
        a.build_started = Some(std::time::Instant::now());
        a.cancel.clone()
    };
    h.run();
    h.get_by_label_contains("Building Test Stage");
    h.get_by_label("Cancel").click();
    h.run();
    assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
    assert_eq!(app(&mut h).screen, Screen::Editor);
}

#[test]
fn undo_brings_back_the_points() {
    let (_turn, _) = fresh_data();
    let mut h = harness(offline());
    h.run();
    h.get_by_label("Mark a new stage").click();
    h.run();
    let ctx = h.ctx.clone();
    let a = app(&mut h);
    a.remember();
    a.stage.waypoints.push([28.4, -16.3]);
    a.undo(&ctx);
    assert!(a.stage.waypoints.is_empty());
}
