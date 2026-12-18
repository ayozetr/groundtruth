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
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(pf) = std::env::var_os(var) {
            roots.push(PathBuf::from(pf).join("Steam"));
        }
    }
    roots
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

/// AC's install folder, if Steam has it in any library.
pub fn find_ac() -> Option<PathBuf> {
    let mut libraries = Vec::new();
    for root in steam_roots() {
        libraries.push(root.clone());
        if let Ok(vdf) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
            libraries.extend(library_paths(&vdf));
        }
    }
    libraries
        .into_iter()
        .map(|l| l.join("steamapps").join("common").join("assettocorsa"))
        .find(|p| p.join("content").join("tracks").is_dir())
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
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
    if dest.exists() {
        if !dest.join(MARKER).exists() {
            bail!(
                "{} exists and wasn't made by Groundtruth; not touching it",
                dest.display()
            );
        }
        std::fs::remove_dir_all(&dest)?;
    }
    copy_dir(track, &dest)?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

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
