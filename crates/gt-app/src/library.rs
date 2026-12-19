//! Your stages: one small JSON file each, with the waypoints and settings to rebuild it and a
//! summary (route and profile, thinned) to draw its sheet on the home screen.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ways {
    Up,
    Down,
    Both,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub ways: Ways,
    pub racing_line: bool,
    pub ortho: bool,
    pub buildings: bool,
    pub building_reach: f64,
    pub trees: bool,
    pub tree_reach: f64,
    pub barriers: bool,
    pub reach: f64,
    /// Also write an Assetto Corsa EVO package (when EVO is installed).
    pub evo: bool,
    /// The first metres of the roads meeting the stage.
    pub side_roads: bool,
    /// The ground out to 3 km, seen only.
    pub far_ground: bool,
}

/// The command line's defaults.
impl Default for Settings {
    fn default() -> Self {
        Settings {
            ways: Ways::Up,
            racing_line: true,
            ortho: true,
            buildings: true,
            building_reach: 150.0,
            trees: true,
            tree_reach: 120.0,
            barriers: true,
            reach: 250.0,
            evo: false,
            side_roads: true,
            far_ground: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub length_m: f64,
    pub h_min: f64,
    pub h_max: f64,
    pub roads: Vec<String>,
    /// (lat, lon), thinned.
    pub route: Vec<[f64; 2]>,
    /// (distance, height), thinned.
    pub profile: Vec<[f64; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Built {
    pub folder: PathBuf,
    pub kn5_mb: f64,
    pub grid: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stage {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub country: String,
    /// Start, vias and finish as (lat, lon).
    pub waypoints: Vec<[f64; 2]>,
    #[serde(default)]
    pub settings: Settings,
    pub summary: Option<Summary>,
    pub built: Option<Built>,
    /// Seconds since 1970 of the last change: the home screen lists newest first.
    #[serde(default)]
    pub updated: u64,
}

impl Stage {
    pub fn new() -> Self {
        Stage {
            id: String::new(),
            name: String::new(),
            city: String::new(),
            country: String::new(),
            waypoints: Vec::new(),
            settings: Settings::default(),
            summary: None,
            built: None,
            updated: now(),
        }
    }
}

/// What the app remembers between sessions, apart from the stages.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// Assetto Corsa's folder, when it isn't in a Steam library and was typed in.
    pub ac_folder: Option<PathBuf>,
    /// EVO's folder, when Steam's libraries don't have it.
    pub evo_folder: Option<PathBuf>,
    /// The app's language; none follows the system.
    pub language: Option<crate::text::Lang>,
    /// Where built tracks go, and where downloads are kept, when not the default folders.
    pub tracks_folder: Option<PathBuf>,
    pub cache_folder: Option<PathBuf>,
}

pub fn load_prefs() -> Prefs {
    std::fs::read(data_dir().join("app.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save_prefs(prefs: &Prefs) -> anyhow::Result<()> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("app.json"), serde_json::to_vec_pretty(prefs)?)?;
    Ok(())
}

/// Deletes a stage and the track built from it in the app's folder. What is installed in the game
/// stays.
pub fn delete(id: &str) -> anyhow::Result<()> {
    anyhow::ensure!(gt_build::valid_id(id), "the stage id {id:?} is not a plain name");
    let json = stages_dir().join(format!("{id}.json"));
    if json.exists() {
        std::fs::remove_file(&json)?;
    }
    let track = tracks_dir().join(id);
    if track.join(gt_ac::install::MARKER).exists() && !track.is_symlink() {
        std::fs::remove_dir_all(&track)?;
    }
    Ok(())
}

/// Writes a stage's roadbook as `<data>/roadbooks/<id>.txt` and returns where.
pub fn save_roadbook(id: &str, text: &str) -> anyhow::Result<PathBuf> {
    anyhow::ensure!(gt_build::valid_id(id), "the stage id {id:?} is not a plain name");
    let dir = data_dir().join("roadbooks");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{id}.txt"));
    std::fs::write(&path, text)?;
    Ok(path)
}

/// Opens a file or folder with the system's default program.
pub fn open_path(path: &Path) {
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(opener).arg(path).spawn();
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The tests' own data folder, so they never touch the user's stages.
#[cfg(test)]
pub static TEST_DATA_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Where the app keeps its things: `$XDG_DATA_HOME/groundtruth`, `%APPDATA%\groundtruth` or
/// `~/.local/share/groundtruth`.
pub fn data_dir() -> PathBuf {
    #[cfg(test)]
    if let Some(d) = TEST_DATA_DIR.get() {
        return d.clone();
    }
    for var in ["XDG_DATA_HOME", "APPDATA"] {
        if let Some(d) = std::env::var_os(var).filter(|v| !v.is_empty()) {
            return PathBuf::from(d).join("groundtruth");
        }
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".local").join("share").join("groundtruth")
}

/// Built tracks: big, so on Windows in the local profile, not the roaming one with the stages.
pub fn tracks_dir() -> PathBuf {
    if let Some(d) = load_prefs().tracks_folder {
        return d;
    }
    default_tracks_dir()
}

/// Where built tracks go unless the settings say otherwise.
pub fn default_tracks_dir() -> PathBuf {
    #[cfg(test)]
    if TEST_DATA_DIR.get().is_some() {
        return data_dir().join("tracks");
    }
    if cfg!(windows)
        && std::env::var_os("XDG_DATA_HOME").is_none()
        && let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty())
    {
        return PathBuf::from(local).join("groundtruth").join("tracks");
    }
    data_dir().join("tracks")
}

/// Where downloads (map data, elevation, photos) are kept.
pub fn cache_dir() -> PathBuf {
    load_prefs()
        .cache_folder
        .unwrap_or_else(gt_geo::http::Client::default_cache_dir)
}

fn stages_dir() -> PathBuf {
    data_dir().join("stages")
}

/// Every stage that reads, newest first. A file that doesn't parse is skipped, not deleted.
pub fn load_all() -> Vec<Stage> {
    load_from(&stages_dir())
}

fn load_from(dir: &Path) -> Vec<Stage> {
    let mut out: Vec<Stage> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice::<Stage>(&std::fs::read(e.path()).ok()?).ok())
        // An id that isn't a plain name is never used as a path.
        .filter(|s| gt_build::valid_id(&s.id))
        .collect();
    out.sort_by_key(|s: &Stage| std::cmp::Reverse(s.updated));
    out
}

pub fn save(stage: &Stage) -> anyhow::Result<()> {
    save_to(&stages_dir(), stage)
}

fn save_to(dir: &Path, stage: &Stage) -> anyhow::Result<()> {
    anyhow::ensure!(
        gt_build::valid_id(&stage.id),
        "the stage id {:?} is not a plain name",
        stage.id
    );
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.json", stage.id));
    let tmp = path.with_extension("json.part");
    std::fs::write(&tmp, serde_json::to_vec_pretty(stage)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

/// Every `step`-th item of `v`, always with the last.
pub fn thin<T: Copy>(v: &[T], max: usize) -> Vec<T> {
    if v.len() <= max {
        return v.to_vec();
    }
    let step = v.len().div_ceil(max);
    let mut out: Vec<T> = v.iter().step_by(step).copied().collect();
    if !(v.len() - 1).is_multiple_of(step) {
        out.push(v[v.len() - 1]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_round_trip_newest_first() {
        let dir = std::env::temp_dir().join(format!("gt-app-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut a = Stage::new();
        a.id = "a".into();
        a.updated = 10;
        a.waypoints = vec![[28.37, -16.36], [28.40, -16.33]];
        let mut b = a.clone();
        b.id = "b".into();
        b.updated = 20;
        save_to(&dir, &a).unwrap();
        save_to(&dir, &b).unwrap();
        std::fs::write(dir.join("broken.json"), "{").unwrap();
        let got = load_from(&dir);
        assert_eq!(got.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        assert_eq!(got[1], a);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn thinning_keeps_both_ends() {
        let v: Vec<u32> = (0..1000).collect();
        let t = thin(&v, 100);
        assert!(t.len() <= 101);
        assert_eq!((t[0], *t.last().unwrap()), (0, 999));
        assert_eq!(thin(&v[..5], 100), v[..5]);
        // The last one is not repeated when the steps land on it.
        assert_eq!(thin(&v[..21], 10), [0, 3, 6, 9, 12, 15, 18, 20]);
        assert_eq!(thin(&v[..19], 9), [0, 3, 6, 9, 12, 15, 18]);
    }
}
