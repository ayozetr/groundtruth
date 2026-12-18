//! Finding EVO, its SDK and its mods folder, and installing a package there.
//!
//! The mods folder is `%USERPROFILE%\Saved Games\ACE\mods`; under Proton that is inside the game's
//! prefix, `steamapps/compatdata/3058630/pfx/drive_c/users/steamuser/Saved Games/ACE/mods`.

use crate::kspkg::{self, Reader};
use crate::schema::Schemas;
use crate::track::{self, Package, Registration};
use anyhow::{Context, Result, bail, ensure};
use std::path::{Path, PathBuf};

pub const APP_ID: &str = "3058630";
/// Our registry package: the game's track tables with every Groundtruth track added.
pub const REGISTRY: &str = "groundtruth_tracks_registry.kspkg";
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
        let schemas = common("Assetto Corsa EVO SDK")
            .map(|d| d.join("AssettoCorsaEVOEditor.exe"))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| dir.join("AssettoCorsaEVO.exe"));
        let mods = mods_dir(&dir)?;
        Some(Self { dir, schemas, mods })
    }

    pub fn content(&self) -> PathBuf {
        self.dir.join("content.kspkg")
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

/// Copies a written package into the mods folder and rebuilds our registry from every Groundtruth
/// track there. Only files Groundtruth made are replaced.
pub fn install(kspkg: &Path, game: &Game) -> Result<PathBuf> {
    let reg_src = kspkg.with_extension(REGISTRATION_EXT);
    let reg: Registration = serde_json::from_str(
        &std::fs::read_to_string(&reg_src).with_context(|| format!("reading {}", reg_src.display()))?,
    )?;
    ensure!(
        kspkg.file_stem().and_then(|s| s.to_str()) == Some(reg.id.as_str()),
        "the package and its registration don't match"
    );
    std::fs::create_dir_all(&game.mods)?;
    let dest = game.mods.join(format!("{}.kspkg", reg.id));
    let dest_reg = game.mods.join(format!("{}.{REGISTRATION_EXT}", reg.id));
    if dest.exists() && !dest_reg.exists() {
        bail!("{} is there already and isn't ours; not replacing it", dest.display());
    }
    // EVO keeps its packages open while it runs; then nothing can be replaced. Check before
    // touching anything, so a running game never leaves a half-installed track.
    for f in [&dest, &game.mods.join(REGISTRY)] {
        if f.exists() {
            std::fs::OpenOptions::new()
                .append(true)
                .open(f)
                .with_context(|| format!("{} is in use: close Assetto Corsa EVO first", f.display()))?;
        }
    }
    let tmp = game.mods.join(format!(".{}.kspkg.installing", reg.id));
    let placed = std::fs::copy(kspkg, &tmp).and_then(|_| std::fs::rename(&tmp, &dest));
    if let Err(e) = placed {
        let _ = std::fs::remove_file(&tmp);
        return Err(e).with_context(|| format!("installing {} (is Assetto Corsa EVO running?)", dest.display()));
    }
    std::fs::copy(&reg_src, &dest_reg)?;
    rebuild_registry(game)?;
    Ok(dest)
}

/// The registry package from the game's own tables plus every registration in the mods folder.
pub fn rebuild_registry(game: &Game) -> Result<PathBuf> {
    let mut regs = Vec::new();
    for entry in std::fs::read_dir(&game.mods)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        if let Some(id) = name.strip_suffix(&format!(".{REGISTRATION_EXT}"))
            && game.mods.join(format!("{id}.kspkg")).is_file()
        {
            regs.push(serde_json::from_str::<Registration>(&std::fs::read_to_string(&path)?)?);
        }
    }
    regs.sort_by(|a, b| a.id.cmp(&b.id));
    let out = game.mods.join(REGISTRY);
    if regs.is_empty() {
        let _ = std::fs::remove_file(&out);
        return Ok(out);
    }
    let schemas = Schemas::from_program(&game.schemas)?;
    let mut content = Reader::open(&game.content())?;
    let tables = [
        content.read("system\\tracks.table")?,
        content.read("system\\track_containers.table")?,
        content.read("system\\track_layouts.table")?,
    ];
    let files = track::registry(&schemas, [&tables[0], &tables[1], &tables[2]], &regs)?;
    let mut w = kspkg::Writer::new();
    for (p, d) in files {
        w.add(&p, d)?;
    }
    w.write(&out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(install(&built.join("gt_x.kspkg"), &game).is_err());
        assert_eq!(std::fs::read(game.mods.join("gt_x.kspkg")).unwrap(), b"theirs");
        assert_eq!(std::fs::read_dir(&game.mods).unwrap().count(), 1);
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
