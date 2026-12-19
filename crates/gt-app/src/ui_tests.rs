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
        plan: false,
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
fn opens_on_your_stages_with_the_version() {
    let (_turn, _) = fresh_data();
    let mut h = harness(offline());
    h.run();
    assert_eq!(app(&mut h).screen, Screen::Home);
    h.get_by_label("Mark a new stage");
    h.get_by_label_contains(&format!("Groundtruth {}", env!("CARGO_PKG_VERSION")));
}

#[test]
fn the_settings_hold_the_links_the_language_and_the_folders() {
    let (_turn, dir) = fresh_data();
    let mut h = harness(offline());
    h.run();
    h.get_by_label("Settings").click();
    h.run();
    for link in ["Source code on GitHub", "ayozetr", "Support the project on Ko-fi"] {
        h.get_by_label(link);
    }
    // No games on this machine: both say so.
    assert_eq!(h.get_all_by_label("Not found").count(), 2);
    // Picking a language is remembered (English: the tests' texts stay as they are).
    h.get_by_label("English").click();
    h.run();
    assert_eq!(library::load_prefs().language, Some(crate::text::Lang::En));
    // A folder that isn't Assetto Corsa's is refused, and nothing is saved.
    app(&mut h).typed.ac = dir.join("nowhere").display().to_string();
    h.run();
    h.get_all_by_label("Use").next().expect("AC's").click();
    h.run();
    h.get_by_label_contains("doesn't look like Assetto Corsa's");
    assert_eq!(library::load_prefs().ac_folder, None);
    // A new folder for built tracks is used from then on.
    let tracks = dir.join("elsewhere");
    app(&mut h).typed.tracks = tracks.display().to_string();
    h.run();
    h.get_all_by_label("Use").nth(2).expect("tracks'").click();
    h.run();
    assert_eq!(library::tracks_dir(), tracks);
    h.get_by_label("Your stages").click();
    h.run();
    h.get_by_label("Mark a new stage");
}

#[test]
fn installed_tracks_are_listed_and_removed_after_a_yes() {
    let (_turn, dir) = fresh_data();
    let ac = dir.join("ac");
    let track = ac.join("content/tracks/gt_tablas");
    std::fs::create_dir_all(track.join("ui")).unwrap();
    std::fs::write(track.join(gt_ac::install::MARKER), "groundtruth").unwrap();
    std::fs::write(track.join("ui/ui_track.json"), r#"{"name":"Las Tablas"}"#).unwrap();
    std::fs::create_dir_all(ac.join("content/tracks/ks_other")).unwrap();
    let mut h = harness(Env {
        ac: Some(ac.clone()),
        ..offline()
    });
    h.run();
    h.get_by_label("Installed").click();
    h.run();
    h.get_by_label("Las Tablas");
    // EVO isn't on this machine.
    h.get_by_label("Not found. Pick its folder in Settings.");
    h.get_by_label("Remove").click();
    h.run();
    // Nothing goes before the yes.
    assert!(track.is_dir());
    h.get_by_label("Yes, remove").click();
    // The spinner repaints while the thread works: step, don't wait to settle.
    for _ in 0..100 {
        h.step();
        if app(&mut h).installed.working.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.run();
    assert!(!track.exists());
    assert!(ac.join("content/tracks/ks_other").is_dir());
    h.get_by_label("Removed: Las Tablas.");
    h.get_by_label("None yet.");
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
    h.get_by_label("Guardrails, walls and signs");
    // No EVO on this machine: no EVO option.
    assert!(h.query_by_label_contains("for EVO").is_none());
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
    h.get_by_label("Also for EVO (experimental)").click();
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
    // Its sheet is the first card, right of the side rail; a click opens it.
    let card = pos2(385.0, 150.0);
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
    // EVO asks first (it changes the game's content.kspkg); cancelling changes nothing.
    h.get_by_label("Install in EVO…").click();
    h.run();
    h.get_by_label_contains("adds the track and its tables at the end of that file");
    h.get_by_label("Cancel").click();
    h.run();
    assert!(app(&mut h).confirm_evo.is_none() && app(&mut h).install_message.is_none());
    h.get_by_label("Open the folder");
    h.get_by_label("Install in Assetto Corsa").click();
    h.run();
    h.get_by_label_contains("Assetto Corsa isn't in any of your Steam libraries");
    h.get_by_label("Back to the route").click();
    h.run();
    assert_eq!(app(&mut h).screen, Screen::Editor);
}

#[test]
fn a_built_track_shows_in_3d_and_turns_with_the_pointer() {
    let (_turn, dir) = fresh_data();
    let tracks = dir.join("tracks");
    let folder = tracks.join("gt_test_stage");
    std::fs::create_dir_all(&folder).unwrap();
    // A small model: a ground square and a road across it.
    let mut ground = gt_mesh::Mesh::new("terrain_000", gt_mesh::Kind::Terrain);
    for y in 0..=10 {
        for x in 0..=10 {
            ground.push_vertex([x as f32 * 10.0, y as f32 * 10.0, (x * y) as f32 * 0.2], [0.0; 2]);
        }
    }
    for y in 0..10u32 {
        for x in 0..10u32 {
            let a = y * 11 + x;
            ground.push_quad(a, a + 1, a + 12, a + 11);
        }
    }
    ground.compute_normals();
    let model = gt_mesh::preview::Preview::build(&[ground], &[], &[[50.0, 50.0, 25.0, 12.0]]);
    std::fs::write(gt_build::preview_path(&tracks, "gt_test_stage"), model.encode()).unwrap();
    let mut h = harness(offline());
    h.run();
    {
        let a = app(&mut h);
        a.stage = saved_stage();
        a.stage.built = Some(Built {
            folder,
            kn5_mb: 3.0,
            grid: 5,
        });
        a.screen = Screen::Result;
    }
    h.run();
    let before = app(&mut h).preview.as_ref().expect("loaded").camera.yaw;
    // A drag across the picture turns it.
    let (from, to) = (pos2(200.0, 400.0), pos2(320.0, 400.0));
    h.event(Event::PointerMoved(from));
    h.event(Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    for k in 1..=6 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 6.0)));
        h.step();
    }
    h.event(Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run();
    let after = app(&mut h).preview.as_ref().expect("still there").camera.yaw;
    assert!((after - before).abs() > 0.3, "{before} -> {after}");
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

/// Every screen at the smallest window the app allows, a laptop's, a desktop's and a large one:
/// no control runs off the window sideways (lists scroll, so up and down is theirs), and no two
/// controls sit on each other.
#[test]
fn no_screen_spills_or_overlaps_at_any_window_size() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, by};
    let (_turn, dir) = fresh_data();
    let folder = dir.join("tracks").join("gt_test_stage");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.with_extension("kspkg"), b"package").unwrap();
    let interactive = |r: Role| {
        matches!(
            r,
            Role::Button | Role::CheckBox | Role::ComboBox | Role::TextInput | Role::Link | Role::SpinButton
        )
    };
    for (w, h) in [(960.0, 640.0), (1280.0, 800.0), (1920.0, 1080.0), (2560.0, 1440.0)] {
        for screen in [Screen::Home, Screen::Editor, Screen::Building, Screen::Result] {
            let game = gt_evo::game::Game {
                dir: dir.clone(),
                schemas: dir.join("x.exe"),
                mods: dir.join("mods"),
            };
            let mut hn = Harness::builder().with_size(vec2(w, h)).build_ui_state(
                |ui, s: &mut Ui| {
                    let env = s.env.take();
                    let app = s
                        .app
                        .get_or_insert_with(|| App::with(ui.ctx(), env.expect("first frame")));
                    app.draw(ui);
                },
                Ui {
                    env: Some(Env {
                        evo: Some(Arc::new(game)),
                        ..offline()
                    }),
                    app: None,
                },
            );
            hn.run();
            {
                let a = app(&mut hn);
                a.stage = saved_stage();
                a.library = library::load_all();
                a.stage.built = Some(Built {
                    folder: folder.clone(),
                    kn5_mb: 29.7,
                    grid: 5,
                });
                a.build_started = Some(std::time::Instant::now());
                a.install_message = Some("Installed in C:\\Program Files (x86)\\Steam\\steamapps\\common\\assettocorsa\\content\\tracks\\gt_test_stage".into());
                a.screen = screen;
            }
            hn.run();
            let nodes: Vec<(String, egui::Rect)> = hn
                .query_all(by().predicate(|n| interactive(n.role())))
                .map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect()))
                .collect();
            assert!(!nodes.is_empty(), "{screen:?} at {w}x{h} has no controls");
            for (label, r) in &nodes {
                assert!(
                    r.left() >= -0.5 && r.right() <= w + 0.5,
                    "{screen:?} at {w}x{h}: {label:?} runs off the window ({r:?})"
                );
            }
            for (i, (la, a)) in nodes.iter().enumerate() {
                for (lb, b) in &nodes[i + 1..] {
                    let overlap = a.intersect(*b);
                    let nested = a.contains_rect(*b) || b.contains_rect(*a);
                    assert!(
                        nested || overlap.width() <= 1.0 || overlap.height() <= 1.0,
                        "{screen:?} at {w}x{h}: {la:?} and {lb:?} overlap ({a:?}, {b:?})"
                    );
                }
            }
        }
    }
}

#[test]
fn a_stage_code_is_copied_and_opens_as_a_new_stage() {
    let (_turn, _dir) = fresh_data();
    let mut saved = saved_stage();
    saved.waypoints.push([28.40831, -16.33567]);
    library::save(&saved).unwrap();
    let mut h = harness(offline());
    h.run();
    // Right-click the stage, copy its code.
    click_at(&mut h, pos2(385.0, 150.0), PointerButton::Secondary);
    h.get_by_label("Copy a code to share").click();
    h.run();
    assert!(app(&mut h).copied_at.is_some());
    h.get_by_label("Code copied: paste it wherever you like");
    let code = crate::share::encode(&saved);
    // A wrong code says why and stays open.
    h.get_by_label("Paste a stage code…").click();
    h.run();
    h.get_by_label("Code").type_text("not a code");
    h.run();
    h.get_by_label("Open").click();
    h.run();
    h.get_by_label("There is no stage code here (they start with groundtruth:1:)");
    // The right one opens the editor on a new stage with its points.
    app(&mut h).import = Some((format!("look: {code}"), None));
    h.run();
    h.get_by_label("Open").click();
    h.run();
    let a = app(&mut h);
    assert_eq!(a.screen, Screen::Editor);
    assert!(a.import.is_none());
    assert_eq!(a.stage.waypoints, saved.waypoints);
    assert_eq!(a.stage.id, "", "named when its route is found");
}

#[test]
fn the_search_box_leaves_the_legend_room() {
    use crate::editor::search_width;
    // The smallest window: 960 wide less the 320 px side panel.
    let map = 640.0;
    let legend_left = map - 18.0 - (crate::editor::LEGEND_W + 36.0);
    assert!(16.0 + search_width(map) + 20.0 + 12.0 <= legend_left);
    assert_eq!(search_width(2000.0), 300.0);
}
