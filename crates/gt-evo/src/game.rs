//! Finding EVO, its SDK and its mods folder, and installing a package there.
//!
//! The mods folder is `%USERPROFILE%\Saved Games\ACE\mods`; under Proton that is inside the game's
//! prefix, `steamapps/compatdata/3058630/pfx/drive_c/users/steamuser/Saved Games/ACE/mods`.
//!
//! The game reads neither the track tables nor a track's files from a package there (checked in
//! 0.10.2: a mod's tables were ignored, and a listed track found none of its spawn points). So, with
//! the user's say-so, the tables and every file of every installed track go into the game's own
//! `content.kspkg` by [`kspkg::patch`]: appended at its end with a new file table, nothing of the
//! game's moved. `Saved Games\ACE\groundtruth` keeps the packages, their registrations and the
//! lengths to undo it; Steam's file check, or an update, puts the original back.

use crate::kspkg::{self, Reader};
use crate::schema::Schemas;
use crate::track::{self, Package, Registration};
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};

pub const APP_ID: &str = "3058630";
/// Our old registry package in the mods folder (the game never read it); removed when found.
pub const REGISTRY: &str = "groundtruth_tracks_registry.kspkg";
/// Where the game's `content.kspkg` was before our tables went into it, and after.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PatchState {
    pub original_len: u64,
    pub patched_len: u64,
}
/// Beside each package, what the registry needs of it.
pub const REGISTRATION_EXT: &str = "groundtruth.json";

pub struct Game {
    /// The install folder, with `content.kspkg`.
    pub dir: PathBuf,
    /// A program with the schemas: the SDK editor if installed, else the game.
    pub schemas: PathBuf,
    pub mods: PathBuf,
}

impl Game {
    pub fn find() -> Option<Self> {
        let libraries = gt_ac::install::steam_libraries();
        let common = |name: &str| {
            libraries
                .iter()
                .map(move |l| l.join("steamapps").join("common").join(name))
                .find(|p| p.is_dir())
        };
        let dir = common("Assetto Corsa EVO").filter(|d| d.join("content.kspkg").is_file())?;
        let sdk = common("Assetto Corsa EVO SDK")
            .map(|d| d.join("AssettoCorsaEVOEditor.exe"))
            .filter(|p| p.is_file());
        Self::with(dir, sdk)
    }

    /// The game in `dir` (a folder with `content.kspkg`), when Steam's libraries don't list it.
    pub fn at(dir: &Path) -> Option<Self> {
        Self::with(dir.to_path_buf(), None).filter(|g| g.content().is_file())
    }

    fn with(dir: PathBuf, sdk: Option<PathBuf>) -> Option<Self> {
        let schemas = sdk.unwrap_or_else(|| dir.join("AssettoCorsaEVO.exe"));
        let mods = mods_dir(&dir)?;
        Some(Self { dir, schemas, mods })
    }

    pub fn content(&self) -> PathBuf {
        self.dir.join("content.kspkg")
    }

    /// The game's material our photos stand on, as JSON (read from its own package, never shipped).
    /// The game's materials ours are copied from; any that can't be read is left out, which
    /// costs looks, not the track.
    pub fn bases(&self, schemas: &Schemas) -> crate::track::Bases {
        crate::track::Bases {
            photo: self.photo_base(schemas).ok(),
            ground: self.material(schemas, crate::track::GROUND_BASE).ok(),
            asphalt: self.material(schemas, crate::track::ASPHALT_BASE).ok(),
        }
    }

    pub fn photo_base(&self, schemas: &Schemas) -> Result<serde_json::Value> {
        self.material(schemas, track::PHOTO_BASE)
    }

    /// One of the game's own materials, as JSON (read from its own package, never shipped).
    pub fn material(&self, schemas: &Schemas, path: &str) -> Result<serde_json::Value> {
        let len = self
            .patch_state()
            .map_or(std::fs::metadata(self.content())?.len(), |s| s.original_len);
        let bytes = Reader::open_at(&self.content(), len)?.read(path)?;
        schemas.to_json("MaterialData", &bytes)
    }

    /// Our folder beside the mods folder: installed packages, their registrations, the patch's
    /// lengths.
    pub fn store(&self) -> PathBuf {
        self.mods.parent().unwrap_or(&self.mods).join("groundtruth")
    }

    fn patch_state_path(&self) -> PathBuf {
        self.store().join("content_patch.json")
    }

    /// Our patch of `content.kspkg`, if it's still there (the package is the length we left it).
    pub fn patch_state(&self) -> Option<PatchState> {
        let s: PatchState = serde_json::from_slice(&std::fs::read(self.patch_state_path()).ok()?).ok()?;
        let len = std::fs::metadata(self.content()).ok()?.len();
        (len == s.patched_len).then_some(s)
    }
}

/// The mods folder: in the user's Saved Games on Windows, in the Proton prefix elsewhere.
fn mods_dir(game_dir: &Path) -> Option<PathBuf> {
    if cfg!(windows) {
        return Some(saved_games()?.join("ACE").join("mods"));
    }
    // <library>/steamapps/common/Assetto Corsa EVO -> <library>/steamapps/compatdata/<id>/pfx
    let steamapps = game_dir.parent()?.parent()?;
    let user = steamapps
        .join("compatdata")
        .join(APP_ID)
        .join("pfx/drive_c/users/steamuser");
    user.is_dir().then(|| user.join("Saved Games").join("ACE").join("mods"))
}

/// Windows' Saved Games folder, wherever the user moved it (the shell's known folder, in the
/// registry), else the default under the profile.
fn saved_games() -> Option<PathBuf> {
    let profile = std::env::var_os("USERPROFILE").map(PathBuf::from)?;
    let known = gt_ac::install::registry_value(
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
        "{4C5C32FF-BB9D-43b0-B5B4-2D72E54EAAA4}",
    )
    .map(|v| PathBuf::from(expand_profile(&v, &profile)))
    // `reg` answers in the console's code page: a name with accents may come back garbled, and
    // then doesn't exist. The default is better than a folder made up from it.
    .filter(|p| p.is_dir());
    Some(known.unwrap_or_else(|| profile.join("Saved Games")))
}

/// `%USERPROFILE%` in a registry path, replaced (case aside, the only variable the shell puts there).
fn expand_profile(v: &str, profile: &Path) -> String {
    match v.get(..13) {
        Some(head) if head.eq_ignore_ascii_case("%USERPROFILE%") => format!("{}{}", profile.display(), &v[13..]),
        _ => v.to_string(),
    }
}

/// Writes `<out>/<id>.kspkg` and `<out>/<id>.groundtruth.json`.
pub fn write(pkg: &Package, out: &Path) -> Result<(PathBuf, PathBuf)> {
    std::fs::create_dir_all(out)?;
    let mut w = kspkg::Writer::new();
    for (path, data) in &pkg.files {
        w.add(path, data.clone())?;
    }
    let kspkg = out.join(format!("{}.kspkg", pkg.id));
    w.write(&kspkg)
        .with_context(|| format!("writing {}", kspkg.display()))?;
    let reg = out.join(format!("{}.{REGISTRATION_EXT}", pkg.id));
    std::fs::write(&reg, serde_json::to_string_pretty(&pkg.registration)?)?;
    Ok((kspkg, reg))
}

/// Installs a written package: keeps it (and its registration) in our folder beside the mods
/// folder, then puts every installed Groundtruth track into `content.kspkg` (see the module's
/// notes). What an earlier version left in the mods folder goes.
pub fn install(kspkg: &Path, game: &Game) -> Result<PathBuf> {
    let reg_src = kspkg.with_extension(REGISTRATION_EXT);
    let reg: Registration = serde_json::from_str(
        &std::fs::read_to_string(&reg_src).with_context(|| format!("reading {}", reg_src.display()))?,
    )?;
    ensure!(
        kspkg.file_stem().and_then(|s| s.to_str()) == Some(reg.id.as_str()),
        "the package and its registration don't match"
    );
    // EVO keeps content.kspkg open while it runs: check before touching anything. Under Proton
    // nothing locks the file against us, so look for the game's process too.
    // (Not in tests: they mustn't depend on whether the game is open on this machine.)
    ensure!(cfg!(test) || !running(), "Assetto Corsa EVO is running: close it first");
    std::fs::OpenOptions::new()
        .append(true)
        .open(game.content())
        .with_context(|| format!("{} is in use: close Assetto Corsa EVO first", game.content().display()))?;
    let store = game.store();
    std::fs::create_dir_all(&store)?;
    let dest = store.join(format!("{}.kspkg", reg.id));
    let tmp = store.join(format!(".{}.kspkg.installing", reg.id));
    let placed = std::fs::copy(kspkg, &tmp).and_then(|_| std::fs::rename(&tmp, &dest));
    if let Err(e) = placed {
        let _ = std::fs::remove_file(&tmp);
        return Err(e).with_context(|| format!("keeping {}", dest.display()));
    }
    std::fs::copy(&reg_src, store.join(format!("{}.{REGISTRATION_EXT}", reg.id)))?;
    // Earlier versions put the package in the mods folder, where the game never read it. Only
    // what has our registration beside it is ours.
    let old_reg = game.mods.join(format!("{}.{REGISTRATION_EXT}", reg.id));
    if old_reg.is_file() {
        let _ = std::fs::remove_file(game.mods.join(format!("{}.kspkg", reg.id)));
        let _ = std::fs::remove_file(&old_reg);
    }
    let _ = std::fs::remove_file(game.mods.join(REGISTRY));
    rebuild(game)?;
    Ok(game.content())
}

/// Whether the game is running: on Windows by the process list (`tasklist`, no console shown);
/// elsewhere it runs under Proton, whose processes carry the program's name.
pub fn running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq AssettoCorsaEVO.exe", "/FO", "CSV", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| tasklist_has(&String::from_utf8_lossy(&o.stdout)))
    }
    #[cfg(not(windows))]
    {
        std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|e| {
            std::fs::read(e.path().join("cmdline")).is_ok_and(|c| {
                c.split(|b| *b == 0)
                    .next()
                    .is_some_and(|exe| exe.to_ascii_lowercase().ends_with(b"assettocorsaevo.exe"))
            })
        })
    }
}

/// Whether `tasklist /FO CSV /NH` output lists the game (with no match it prints an "INFO:" line,
/// translated, instead of rows).
#[cfg_attr(not(windows), allow(dead_code))]
fn tasklist_has(out: &str) -> bool {
    out.lines().any(|l| {
        l.trim_start()
            .to_ascii_lowercase()
            .starts_with("\"assettocorsaevo.exe\"")
    })
}

/// Puts the game's own track tables plus every kept Groundtruth track, with all its files, into
/// `content.kspkg`, always starting from the file as shipped; or takes them out when there are
/// none.
pub fn rebuild(game: &Game) -> Result<PathBuf> {
    let store = game.store();
    let mut regs = Vec::new();
    for entry in std::fs::read_dir(&store).into_iter().flatten() {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        if let Some(id) = name.strip_suffix(&format!(".{REGISTRATION_EXT}"))
            && store.join(format!("{id}.kspkg")).is_file()
        {
            regs.push(serde_json::from_str::<Registration>(&std::fs::read_to_string(&path)?)?);
        }
    }
    regs.sort_by(|a, b| a.id.cmp(&b.id));
    let content = game.content();
    let state = game.patch_state();
    let original_len = match state {
        Some(s) => s.original_len,
        None => std::fs::metadata(&content)?.len(),
    };
    if regs.is_empty() {
        if let Some(s) = state {
            kspkg::unpatch(&content, s.original_len, s.patched_len)?;
        }
        let _ = std::fs::remove_file(game.patch_state_path());
        return Ok(content);
    }
    let schemas = Schemas::from_program(&game.schemas)?;
    // Always from the game's own tables, as shipped.
    let mut original = Reader::open_at(&content, original_len)?;
    let tables = [
        original.read("system\\tracks.table")?,
        original.read("system\\track_containers.table")?,
        original.read("system\\track_layouts.table")?,
    ];
    let mut files = track::registry(&schemas, [&tables[0], &tables[1], &tables[2]], &regs)?;
    for reg in &regs {
        let mut pkg = Reader::open(&store.join(format!("{}.kspkg", reg.id)))?;
        let paths: Vec<String> = pkg
            .entries()
            .iter()
            .filter(|e| !e.is_dir)
            .map(|e| e.path.clone())
            .collect();
        for p in paths {
            // Never over one of the game's own files.
            ensure!(
                original.find(&p).is_none(),
                "{p}, of {}, is one of the game's own files; not installing over it",
                reg.id
            );
            files.push((p.clone(), pkg.read(&p)?));
        }
    }
    drop(original);
    let patched_len = kspkg::patch(&content, original_len, &files)?;
    let path = game.patch_state_path();
    std::fs::create_dir_all(path.parent().expect("a folder"))?;
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(&PatchState {
            original_len,
            patched_len,
        })?,
    )?;
    Ok(content)
}

/// The Groundtruth tracks kept for the game (installed, or to be at the next install), by name.
pub fn installed(game: &Game) -> Vec<Registration> {
    let store = game.store();
    let mut regs: Vec<Registration> = std::fs::read_dir(&store)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            let id = name.strip_suffix(&format!(".{REGISTRATION_EXT}"))?.to_string();
            store.join(format!("{id}.kspkg")).is_file().then_some(())?;
            serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok()
        })
        .collect();
    regs.sort_by_key(|r| r.name.to_lowercase());
    regs
}

/// Takes the Groundtruth track `id` out of the game: forgets its kept package and puts the rest
/// back into `content.kspkg` (or the file as shipped, if it was the last).
pub fn uninstall(game: &Game, id: &str) -> Result<()> {
    ensure!(
        !id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\\']),
        "{id:?} is not a track id"
    );
    ensure!(cfg!(test) || !running(), "Assetto Corsa EVO is running: close it first");
    let store = game.store();
    let reg = store.join(format!("{id}.{REGISTRATION_EXT}"));
    ensure!(reg.is_file(), "{id} isn't installed");
    std::fs::remove_file(&reg)?;
    let _ = std::fs::remove_file(store.join(format!("{id}.kspkg")));
    rebuild(game)?;
    Ok(())
}

/// Takes every Groundtruth track out of `content.kspkg` again (they stay kept, to install again).
/// Returns whether there was anything to undo.
pub fn unpatch(game: &Game) -> Result<bool> {
    let Some(s) = game.patch_state() else { return Ok(false) };
    let cut = kspkg::unpatch(&game.content(), s.original_len, s.patched_len)?;
    let _ = std::fs::remove_file(game.patch_state_path());
    Ok(cut)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_process_list_says_whether_the_game_runs() {
        let running = "\"AssettoCorsaEVO.exe\",\"10236\",\"Console\",\"1\",\"5.212.344 K\"\r\n";
        assert!(tasklist_has(running));
        assert!(!tasklist_has(
            "INFO: No tasks are running which match the specified criteria.\r\n"
        ));
        assert!(!tasklist_has(
            "INFORMACIÓN: no hay tareas ejecutándose que coincidan con los criterios especificados.\r\n"
        ));
        assert!(!tasklist_has(
            "\"steam.exe\",\"4410\",\"Console\",\"1\",\"80.000 K\"\r\n"
        ));
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gt-evo-game-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A package of someone else's with the same name is never replaced, and nothing is left
    /// behind by the refusal.
    #[test]
    fn install_leaves_other_packages_alone() {
        let root = scratch("foreign");
        let game = Game {
            dir: root.join("game"),
            schemas: root.join("x.exe"),
            mods: root.join("mods"),
        };
        std::fs::create_dir_all(&game.mods).unwrap();
        std::fs::write(game.mods.join("gt_x.kspkg"), b"theirs").unwrap();
        let built = root.join("built");
        std::fs::create_dir_all(&built).unwrap();
        std::fs::write(built.join("gt_x.kspkg"), b"ours").unwrap();
        let reg = Registration {
            id: "gt_x".into(),
            name: "X".into(),
            nation: "ESP".into(),
            lat: 0.0,
            lon: 0.0,
            layouts: vec![],
        };
        std::fs::write(
            built.join("gt_x.groundtruth.json"),
            serde_json::to_string(&reg).unwrap(),
        )
        .unwrap();
        // No game here (no content.kspkg): it fails, and someone else's package stays.
        assert!(install(&built.join("gt_x.kspkg"), &game).is_err());
        assert_eq!(std::fs::read(game.mods.join("gt_x.kspkg")).unwrap(), b"theirs");
        assert_eq!(std::fs::read_dir(&game.mods).unwrap().count(), 1);
        // A package of ours from an earlier version (its registration beside it) is cleared.
        std::fs::create_dir_all(&game.dir).unwrap();
        std::fs::write(game.content(), b"x").unwrap();
        std::fs::write(game.mods.join("gt_x.groundtruth.json"), b"{}").unwrap();
        let _ = install(&built.join("gt_x.kspkg"), &game);
        assert!(!game.mods.join("gt_x.kspkg").exists());
        assert!(game.store().join("gt_x.kspkg").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_profile_variable_is_expanded() {
        let p = Path::new("C:\\Users\\ana");
        assert_eq!(
            expand_profile("%USERPROFILE%\\Saved Games", p),
            "C:\\Users\\ana\\Saved Games"
        );
        assert_eq!(expand_profile("D:\\Partidas", p), "D:\\Partidas");
    }
}
