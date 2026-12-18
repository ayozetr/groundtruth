//! A whole track folder: the KN5 with its logic dummies, AI line, data, map and UI files.

use crate::ai::{self, AiLine};
use crate::dds;
use crate::files::{self, UiInfo};
use crate::kn5::{self, Dummy, Kn5, Material};
use crate::textures;
use anyhow::{Context, Result, ensure};
use gt_mesh::road::crown_height;
use gt_mesh::{Mesh, Profile, to_ac};
use std::path::Path;

/// The start gate stands this far into the road; the grid fills the road behind it.
pub const START_GATE_M: f64 = 50.0;
const GRID_SPACING_M: f64 = 8.0;
const GRID_MIN_FROM_START_M: f64 = 8.0;
const MAX_GRID: usize = 8;
const HOTLAP_BEFORE_GATE_M: f64 = 30.0;
/// Spawns stand this far above the road and drop onto it.
const SPAWN_HEIGHT: f64 = 0.3;
/// The shortest road that leaves room for the grid, the gates and a run-off.
pub const MIN_LENGTH_M: f64 = 400.0;

/// Run-off after the finish gate: 15% of the road, between 50 and 250 m.
pub fn runoff(length: f64) -> f64 {
    (0.15 * length).clamp(50.0, 250.0)
}

pub struct TrackInput<'a> {
    /// The folder name, and the KN5's: lowercase ASCII, digits and underscores.
    pub id: &'a str,
    pub profile: &'a Profile,
    pub h_ref: f64,
    /// Road, verges, terrain and walls.
    pub meshes: Vec<Mesh>,
    pub ui: UiInfo<'a>,
    pub attribution: &'a str,
    /// The centreline as GeoJSON: the OSM-derived data the track was built from (ODbL asks for it).
    pub centreline_geojson: &'a str,
}

fn spot(p: &Profile, h_ref: f64, d: f64, offset_left: f64, lift: f64) -> ([f32; 3], [f32; 3]) {
    let i = p.index_at(d);
    let (le, ln) = p.left(i);
    let (te, tn) = p.tangent[i];
    let h = p.height[i] + crown_height(p, i) * (1.0 - (offset_left.abs() / (p.width[i] / 2.0)).min(1.0)) + lift;
    (
        to_ac(p.east[i] + le * offset_left, p.north[i] + ln * offset_left, h - h_ref),
        to_ac(te, tn, 0.0),
    )
}

/// The logic dummies: grid spots (`AC_PIT_n` and `AC_START_n` on the same spots), the hot-lap start
/// and the timing gates (`AC_AB_START_L/R`, `AC_AB_FINISH_L/R`, 0.5 m outside each edge).
pub fn dummies(p: &Profile, h_ref: f64) -> Vec<Dummy> {
    let mut out = Vec::new();
    let mut k = 0;
    let mut d = START_GATE_M - GRID_SPACING_M;
    while d >= GRID_MIN_FROM_START_M && k < MAX_GRID {
        let (pos, fwd) = spot(p, h_ref, d, 0.0, SPAWN_HEIGHT);
        out.push(Dummy::facing(format!("AC_PIT_{k}"), pos, fwd));
        out.push(Dummy::facing(format!("AC_START_{k}"), pos, fwd));
        k += 1;
        d -= GRID_SPACING_M;
    }
    let (pos, fwd) = spot(p, h_ref, START_GATE_M - HOTLAP_BEFORE_GATE_M, 0.0, SPAWN_HEIGHT);
    out.push(Dummy::facing("AC_HOTLAP_START_0", pos, fwd));
    let finish = p.length() - runoff(p.length());
    for (gate, d) in [("START", START_GATE_M), ("FINISH", finish)] {
        let half = p.width[p.index_at(d)] / 2.0 + 0.5;
        for (side, off) in [("L", half), ("R", -half)] {
            let (pos, fwd) = spot(p, h_ref, d, off, 0.0);
            out.push(Dummy::facing(format!("AC_AB_{gate}_{side}"), pos, fwd));
        }
    }
    out
}

pub fn pitboxes(dummies: &[Dummy]) -> usize {
    dummies.iter().filter(|d| d.name.starts_with("AC_PIT_")).count()
}

fn materials() -> (Vec<(String, Vec<u8>)>, Vec<Material>) {
    let textures = vec![
        ("road_marked.dds".to_string(), dds::encode(&textures::road_marked())),
        ("grass.dds".to_string(), dds::encode(&textures::grass())),
        ("ground.dds".to_string(), dds::encode(&textures::ground())),
    ];
    let materials = vec![
        Material::per_pixel("road", "road_marked.dds", 0.35, 0.42, 0.06, 28.0),
        Material::per_pixel("grass", "grass.dds", 0.36, 0.44, 0.005, 18.0),
        Material::per_pixel("terrain", "ground.dds", 0.36, 0.44, 0.005, 18.0),
    ];
    (textures, materials)
}

fn write(dir: &Path, rel: &str, data: impl AsRef<[u8]>) -> Result<()> {
    let path = dir.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, data).with_context(|| format!("writing {}", path.display()))
}

pub struct Written {
    pub kn5_bytes: usize,
    pub ai: AiLine,
    pub pitboxes: usize,
}

/// Writes the track into `dir` (created if missing; files already there are replaced).
pub fn write_track(dir: &Path, t: TrackInput) -> Result<Written> {
    let p = t.profile;
    ensure!(
        t.id.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            && !t.id.is_empty(),
        "track id must be lowercase ASCII letters, digits and underscores: {:?}",
        t.id
    );
    ensure!(
        p.length() >= MIN_LENGTH_M,
        "the road is {:.0} m long; a track needs at least {MIN_LENGTH_M} m",
        p.length()
    );

    let dummies = dummies(p, t.h_ref);
    let pits = pitboxes(&dummies);
    let (textures, materials) = materials();
    let kn5 = Kn5 {
        root: t.id.to_string(),
        textures,
        materials,
        meshes: t.meshes,
        dummies,
    }
    .to_bytes()?;
    write(dir, &format!("{}.kn5", t.id), &kn5)?;

    let line = ai::build(p, t.h_ref);
    write(dir, "ai/fast_lane.ai", ai::write(&line))?;
    let finish = p.length() - runoff(p.length());
    let finish_on_line = (finish - ai::START_INSET_M).max(0.0);
    write(
        dir,
        "data/ai_hints.ini",
        files::ai_hints_ini(&ai::runoff_hints(&line, finish_on_line)),
    )?;
    write(dir, "data/surfaces.ini", files::surfaces_ini())?;
    write(dir, "data/lighting.ini", files::lighting_ini())?;
    write(dir, "data/groove.ini", files::groove_ini())?;

    let xz: Vec<(f64, f64)> = (0..p.len()).step_by(5).map(|i| (p.east[i], -p.north[i])).collect();
    let (map_png, map_ini) = files::map(&xz)?;
    write(dir, "map.png", map_png)?;
    write(dir, "data/map.ini", map_ini)?;
    let (outline, preview) = files::ui_images(&xz)?;
    write(dir, "ui/outline.png", outline)?;
    write(dir, "ui/preview.png", preview)?;
    write(
        dir,
        "ui/ui_track.json",
        files::ui_track_json(&UiInfo { pitboxes: pits, ..t.ui }),
    )?;
    write(dir, "ATTRIBUTION.txt", t.attribution)?;
    write(dir, "centreline.geojson", t.centreline_geojson)?;
    write(
        dir,
        crate::install::MARKER,
        format!("groundtruth {}\n", env!("CARGO_PKG_VERSION")),
    )?;
    Ok(Written {
        kn5_bytes: kn5.len(),
        ai: line,
        pitboxes: pits,
    })
}

/// Reads a written track back and checks what the game relies on: the KN5 parses, every physics mesh
/// has a surface, each spawn and AI point stands just above a road triangle. Returns the problems found.
pub fn validate(dir: &Path, id: &str) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    let k = kn5::read(&std::fs::read(dir.join(format!("{id}.kn5")))?)?;
    let surfaces = std::fs::read_to_string(dir.join("data/surfaces.ini"))?;
    let keys: Vec<&str> = surfaces.lines().filter_map(|l| l.strip_prefix("KEY=")).collect();
    let roads: Vec<_> = k
        .nodes
        .iter()
        .filter(|n| n.class == 2 && n.name.starts_with("1ROAD"))
        .collect();
    for n in k.nodes.iter().filter(|n| n.class == 2) {
        if n.name.starts_with(|c: char| c.is_ascii_digit()) && !n.name.contains("WALL") {
            let key = n.name.trim_start_matches(|c: char| c.is_ascii_digit());
            if !keys.iter().any(|k| key.starts_with(k)) {
                problems.push(format!("{}: no surfaces.ini KEY matches", n.name));
            }
        }
        if n.positions.len() > gt_mesh::mesh::MAX_VERTICES {
            problems.push(format!("{}: too many vertices", n.name));
        }
    }
    // Height of the road surface under (x, z), if any road triangle covers it.
    let road_under = |x: f32, z: f32| -> Option<f32> {
        for n in &roads {
            for t in n.indices.chunks_exact(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| n.positions[i as usize]);
                let d = (b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2]);
                if d.abs() < 1e-9 {
                    continue;
                }
                let u = ((x - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (z - a[2])) / d;
                let v = ((b[0] - a[0]) * (z - a[2]) - (x - a[0]) * (b[2] - a[2])) / d;
                if u >= -1e-4 && v >= -1e-4 && u + v <= 1.0 + 1e-4 {
                    return Some(a[1] + u * (b[1] - a[1]) + v * (c[1] - a[1]));
                }
            }
        }
        None
    };
    for n in k
        .nodes
        .iter()
        .filter(|n| n.class == 1 && (n.name.starts_with("AC_START") || n.name.starts_with("AC_PIT")))
    {
        let m = n.matrix.unwrap_or_default();
        match road_under(m[12], m[14]) {
            Some(h) if (0.1..0.6).contains(&(m[13] - h)) => {}
            Some(h) => problems.push(format!("{} stands {:.2} m above the road", n.name, m[13] - h)),
            None => problems.push(format!("{} is not over the road", n.name)),
        }
    }
    let line = ai::read(&std::fs::read(dir.join("ai/fast_lane.ai"))?)?;
    if !line.length.windows(2).all(|w| w[1] > w[0]) {
        problems.push("AI line distances don't increase".into());
    }
    for (i, p) in line.pos.iter().enumerate().step_by(10) {
        match road_under(p[0], p[2]) {
            Some(h) if (0.2..0.7).contains(&(p[1] - h)) => {}
            Some(h) => problems.push(format!("AI point {i} stands {:.2} m above the road", p[1] - h)),
            None => problems.push(format!("AI point {i} is not over the road")),
        }
    }
    let ui: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("ui/ui_track.json"))?)?;
    let pits = k.nodes.iter().filter(|n| n.name.starts_with("AC_PIT_")).count();
    if ui["pitboxes"] != serde_json::Value::String(pits.to_string()) {
        problems.push(format!(
            "ui_track.json pitboxes {} but {pits} AC_PIT dummies",
            ui["pitboxes"]
        ));
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gt_mesh::{road, terrain};

    /// A whole track from a synthetic S-bend on a slope, written and validated, with no network.
    #[test]
    fn writes_a_valid_track() {
        let mut pts = vec![(0.0, 0.0), (300.0, 0.0)];
        for k in 1..=90 {
            let a = (k as f64).to_radians();
            pts.push((300.0 + 60.0 * a.sin(), 60.0 - 60.0 * a.cos()));
        }
        for k in 1..=90 {
            let a = (k as f64).to_radians();
            pts.push((360.0 + 60.0 - 60.0 * a.cos(), 60.0 + 60.0 * a.sin()));
        }
        pts.push((420.0, 600.0));
        let dem = |e: f64, n: f64| 200.0 + 0.04 * e + 0.06 * n;
        let p = Profile::build(&pts, &vec![6.5; pts.len() - 1], dem);
        let h_ref = p.height[0];
        let mut meshes = road::road_meshes(&p, h_ref);
        meshes.extend(road::end_walls(&p, h_ref));
        meshes.extend(terrain::terrain_meshes(&p, 120.0, h_ref, dem));
        let dir = std::env::temp_dir().join(format!("gt-test-{}", std::process::id()));
        let written = write_track(
            &dir,
            TrackInput {
                id: "test_road",
                profile: &p,
                h_ref,
                meshes,
                ui: UiInfo {
                    name: "Test road",
                    description: "Synthetic",
                    country: "",
                    city: "",
                    lat: 28.0,
                    lon: -16.0,
                    length_m: p.length(),
                    width_m: (6.5, 6.5),
                    pitboxes: 0,
                    version: "test",
                    year: 2026,
                },
                attribution: "test",
                centreline_geojson: "{}",
            },
        )
        .unwrap();
        assert_eq!(written.pitboxes, 5);
        let problems = validate(&dir, "test_road").unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert!(problems.is_empty(), "{problems:#?}");
    }
}
