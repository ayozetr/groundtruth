//! Finding Assetto Corsa and installing a track into it.
//!
//! On Linux AC runs under Proton, but it's installed in a Steam library like any game: the tracks
//! folder is `<library>/steamapps/common/assettocorsa/content/tracks`, outside the Proton prefix.

use anyhow::{Context, Result, bail, ensure};
use std::path::{Path, PathBuf};

/// Every generated track carries this file, so an install only ever replaces our own tracks.
pub const MARKER: &str = ".groundtruth";

fn steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        for rel in [
            ".local/share/Steam",
            ".steam/steam",
            ".steam/root",
            ".var/app/com.valvesoftware.Steam/.local/share/Steam",
            "snap/steam/common/.local/share/Steam",
        ] {
            roots.push(home.join(rel));
        }
    }
    if cfg!(windows)
        && let Some(path) = registry_value(r"HKCU\Software\Valve\Steam", "SteamPath")
    {
        roots.push(PathBuf::from(path));
    }
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(pf) = std::env::var_os(var) {
            roots.push(PathBuf::from(pf).join("Steam"));
        }
    }
    roots
}

/// A string value from the Windows registry, read with `reg query` (no other way in without a
/// dependency); `None` anywhere else or if it isn't there.
pub fn registry_value(key: &str, name: &str) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let mut cmd = std::process::Command::new("reg");
    cmd.args(["query", key, "/v", name]);
    // From the windowed app, no console flashing up for it.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    parse_reg_query(&String::from_utf8_lossy(&out.stdout), name)
}

/// The value in `reg query` output: the line `    <name>    REG_SZ    <value>`.
pub fn parse_reg_query(out: &str, name: &str) -> Option<String> {
    out.lines().find_map(|l| {
        let l = l.trim();
        let rest = l.strip_prefix(name)?.trim_start();
        let rest = rest
            .strip_prefix("REG_EXPAND_SZ")
            .or_else(|| rest.strip_prefix("REG_SZ"))?;
        Some(rest.trim().to_string()).filter(|v| !v.is_empty())
    })
}

/// The `"path"` values of a Steam `libraryfolders.vdf`.
pub fn library_paths(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|l| {
            let mut parts = l.split('"').filter(|s| !s.trim().is_empty());
            match (parts.next(), parts.next()) {
                (Some("path"), Some(p)) => Some(PathBuf::from(p.replace("\\\\", "\\"))),
                _ => None,
            }
        })
        .collect()
}

/// Every Steam library on this machine (each holds `steamapps`).
pub fn steam_libraries() -> Vec<PathBuf> {
    let mut libraries = Vec::new();
    for root in steam_roots() {
        libraries.push(root.clone());
        if let Ok(vdf) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
            libraries.extend(library_paths(&vdf));
        }
    }
    libraries
}

/// AC's install folder, if Steam has it in any library.
pub fn find_ac() -> Option<PathBuf> {
    steam_libraries()
        .into_iter()
        .map(|l| l.join("steamapps").join("common").join("assettocorsa"))
        .find(|p| p.join("content").join("tracks").is_dir())
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            // A track folder has no links; following one could copy any file on the disk into the game.
            bail!(
                "{} is a link; a track folder shouldn't have any",
                entry.path().display()
            );
        } else if kind.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target).with_context(|| format!("copying to {}", target.display()))?;
        }
    }
    Ok(())
}

/// Copies the track folder `track` into `<ac>/content/tracks/<id>`. A folder already there is replaced
/// only if Groundtruth made it.
pub fn install(track: &Path, ac: &Path) -> Result<PathBuf> {
    ensure!(
        track.join(MARKER).exists(),
        "{} is not a Groundtruth track",
        track.display()
    );
    let tracks = ac.join("content").join("tracks");
    ensure!(tracks.is_dir(), "{} has no content/tracks folder", ac.display());
    let id = track.file_name().context("track folder has no name")?;
    let dest = tracks.join(id);
    if dest.exists() && !dest.join(MARKER).exists() {
        bail!(
            "{} exists and wasn't made by Groundtruth; not touching it",
            dest.display()
        );
    }
    // Copy beside it first, so a failed copy leaves the installed track as it was.
    let staging = tracks.join(format!(".{}.installing", id.to_string_lossy()));
    if staging.exists() {
        std::fs::remove_dir_all(&staging)?;
    }
    if let Err(e) = copy_dir(track, &staging) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }
    // Swap by renaming, which fails without touching anything while a file inside is in use
    // (Windows): the old track moves aside, the new one in, and the old one goes only after.
    let old = tracks.join(format!(".{}.old", id.to_string_lossy()));
    if old.exists() {
        std::fs::remove_dir_all(&old)?;
    }
    let in_use = || format!("replacing {} (is Assetto Corsa running?)", dest.display());
    if dest.exists()
        && let Err(e) = std::fs::rename(&dest, &old)
    {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e).with_context(in_use);
    }
    if let Err(e) = std::fs::rename(&staging, &dest) {
        if old.exists() {
            let _ = std::fs::rename(&old, &dest);
        }
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e).with_context(in_use);
    }
    if old.exists() {
        // The new track is in; a leftover would only take space.
        let _ = std::fs::remove_dir_all(&old);
    }
    Ok(dest)
}

/// The Groundtruth tracks installed in AC: folder name and the name the game shows, by name.
pub fn installed(ac: &Path) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = std::fs::read_dir(ac.join("content").join("tracks"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|d| d.join(MARKER).is_file())
        .filter_map(|d| {
            let id = d.file_name()?.to_str()?.to_string();
            // Half-done installs and the copies they leave aside start with a dot.
            if id.starts_with('.') {
                return None;
            }
            let name = ui_name(&d).unwrap_or_else(|| id.clone());
            Some((id, name))
        })
        .collect();
    out.sort_by_key(|a| a.1.to_lowercase());
    out
}

/// The name in a track's `ui/ui_track.json`, or its first layout's.
fn ui_name(track: &Path) -> Option<String> {
    let ui = track.join("ui");
    let mut files = vec![ui.join("ui_track.json")];
    let mut layouts: Vec<PathBuf> = std::fs::read_dir(&ui).ok()?.flatten().map(|e| e.path()).collect();
    layouts.sort();
    files.extend(layouts.into_iter().map(|d| d.join("ui_track.json")));
    files.iter().find_map(|f| {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(f).ok()?).ok()?;
        v.get("name")?.as_str().map(str::to_string)
    })
}

/// Removes the Groundtruth track `id` from AC: only a folder of ours, named plainly.
pub fn uninstall(ac: &Path, id: &str) -> Result<()> {
    ensure!(
        !id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\\']),
        "{id:?} is not a track's folder name"
    );
    let dir = ac.join("content").join("tracks").join(id);
    ensure!(
        dir.join(MARKER).is_file(),
        "{} wasn't made by Groundtruth; not touching it",
        dir.display()
    );
    std::fs::remove_dir_all(&dir).with_context(|| format!("removing {} (is Assetto Corsa running?)", dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_value_from_reg_query_output() {
        let out = "\r\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\r\n    SteamPath    REG_SZ    d:/games/steam\r\n\r\n";
        assert_eq!(parse_reg_query(out, "SteamPath").as_deref(), Some("d:/games/steam"));
        let shell = "    {4C5C32FF-BB9D-43b0-B5B4-2D72E54EAAA4}    REG_EXPAND_SZ    %USERPROFILE%\\Saved Games";
        assert_eq!(
            parse_reg_query(shell, "{4C5C32FF-BB9D-43b0-B5B4-2D72E54EAAA4}").as_deref(),
            Some("%USERPROFILE%\\Saved Games")
        );
        assert_eq!(parse_reg_query(out, "Other"), None);
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gt-install-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn lists_and_removes_only_its_own_tracks() {
        let ac = scratch("list");
        let tracks = ac.join("content/tracks");
        for (id, ours) in [("gt_a", true), ("ks_other", false), (".gt_a.old", true)] {
            std::fs::create_dir_all(tracks.join(id).join("ui")).unwrap();
            if ours {
                std::fs::write(tracks.join(id).join(MARKER), "groundtruth").unwrap();
            }
        }
        std::fs::write(tracks.join("gt_a/ui/ui_track.json"), r#"{"name":"Las Tablas"}"#).unwrap();
        assert_eq!(installed(&ac), vec![("gt_a".to_string(), "Las Tablas".to_string())]);
        assert!(uninstall(&ac, "ks_other").is_err());
        assert!(uninstall(&ac, "../ks_other").is_err());
        assert!(tracks.join("ks_other").is_dir());
        uninstall(&ac, "gt_a").unwrap();
        assert!(!tracks.join("gt_a").exists());
        assert!(installed(&ac).is_empty());
        let _ = std::fs::remove_dir_all(&ac);
    }

    #[test]
    fn installs_replaces_its_own_and_leaves_others() {
        let root = scratch("replace");
        let track = root.join("built").join("gt_x");
        std::fs::create_dir_all(track.join("data")).unwrap();
        std::fs::write(track.join(MARKER), "groundtruth").unwrap();
        std::fs::write(track.join("data").join("surfaces.ini"), "v2").unwrap();
        let ac = root.join("ac");
        let dest = ac.join("content").join("tracks").join("gt_x");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join(MARKER), "groundtruth").unwrap();
        std::fs::write(dest.join("stale.txt"), "old").unwrap();
        assert_eq!(install(&track, &ac).unwrap(), dest);
        assert_eq!(
            std::fs::read_to_string(dest.join("data").join("surfaces.ini")).unwrap(),
            "v2"
        );
        assert!(!dest.join("stale.txt").exists());
        // Nothing left beside it: no staging copy, no old track.
        let names: Vec<_> = std::fs::read_dir(ac.join("content").join("tracks"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["gt_x"]);
        // Someone else's folder of the same name is never touched.
        std::fs::remove_file(dest.join(MARKER)).unwrap();
        assert!(install(&track, &ac).is_err());
        assert!(dest.join("data").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_the_track_stops_the_install_and_keeps_the_old_one() {
        let root = scratch("link");
        let track = root.join("built").join("gt_x");
        std::fs::create_dir_all(&track).unwrap();
        std::fs::write(track.join(MARKER), "groundtruth").unwrap();
        std::os::unix::fs::symlink("/etc/hostname", track.join("secret")).unwrap();
        let ac = root.join("ac");
        let dest = ac.join("content").join("tracks").join("gt_x");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join(MARKER), "groundtruth").unwrap();
        std::fs::write(dest.join("kept.txt"), "installed").unwrap();
        assert!(install(&track, &ac).is_err());
        assert!(dest.join("kept.txt").exists());
        assert!(!dest.join("secret").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reads_library_paths() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/home/u/.local/share/Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Games\\\\Steam\"\n\t}\n}";
        assert_eq!(
            library_paths(vdf),
            vec![
                PathBuf::from("/home/u/.local/share/Steam"),
                PathBuf::from("D:\\Games\\Steam")
            ]
        );
    }

    #[test]
    fn installs_and_refuses_foreign_folders() {
        let base = std::env::temp_dir().join(format!("gt-install-{}", std::process::id()));
        let ac = base.join("ac");
        std::fs::create_dir_all(ac.join("content/tracks/foreign")).unwrap();
        let track = base.join("out/my_road");
        std::fs::create_dir_all(track.join("ai")).unwrap();
        std::fs::write(track.join(MARKER), "").unwrap();
        std::fs::write(track.join("ai/fast_lane.ai"), "x").unwrap();
        let dest = install(&track, &ac).unwrap();
        assert!(dest.join("ai/fast_lane.ai").exists());
        install(&track, &ac).unwrap(); // replacing our own is fine

        let foreign = base.join("out/foreign");
        std::fs::create_dir_all(&foreign).unwrap();
        std::fs::write(foreign.join(MARKER), "").unwrap();
        assert!(install(&foreign, &ac).is_err());
        std::fs::remove_dir_all(&base).ok();
    }
}
