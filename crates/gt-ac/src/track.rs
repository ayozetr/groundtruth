//! A whole AC track folder from a neutral [`Track`]: the KN5 with its logic dummies, the AI line,
//! data, map and UI files.

use crate::ai::{self, AiLine};
use crate::dds;
use crate::files::{self, UiInfo};
use crate::kn5::{self, Dummy, Kn5, Kn5Mesh, Material, ac_axes};
use crate::textures;
use anyhow::{Context, Result};
use gt_mesh::{Kind, Mesh, Surface};
use gt_track::{Pose, Track};
use std::collections::HashMap;
use std::path::Path;

fn dummy(name: impl Into<String>, p: &Pose) -> Dummy {
    Dummy::facing(name, ac_axes(p.pos), ac_axes(p.forward))
}

/// The logic dummies: grid spots (`AC_PIT_n` and `AC_START_n` on the same spots), the hot-lap start
/// and the timing gates (`AC_AB_START_L/R`, `AC_AB_FINISH_L/R`).
pub fn dummies(t: &Track) -> Vec<Dummy> {
    let l = &t.layout;
    let mut out = Vec::new();
    for (k, g) in l.grid.iter().enumerate() {
        out.push(dummy(format!("AC_PIT_{k}"), g));
        out.push(dummy(format!("AC_START_{k}"), g));
    }
    out.push(dummy("AC_HOTLAP_START_0", &l.hotlap_start));
    for (gate, posts) in [("START", &l.start_gate), ("FINISH", &l.finish_gate)] {
        out.push(dummy(format!("AC_AB_{gate}_L"), &posts[0]));
        out.push(dummy(format!("AC_AB_{gate}_R"), &posts[1]));
    }
    out
}

/// AC's node name and material for a neutral mesh. Physics meshes start with a digit and the
/// `surfaces.ini` KEY; walls carry WALL.
fn ac_name(m: &Mesh, counters: &mut HashMap<Kind, usize>) -> (String, String) {
    let n = counters.entry(m.kind).or_insert(0);
    *n += 1;
    let k = *n - 1;
    let (name, material) = match m.kind {
        Kind::Road => match m.surface {
            Surface::Asphalt => (format!("1ROAD_{k:03}"), "road"),
            Surface::Gravel => (format!("1GRAVEL_{k:03}"), "gravel"),
            Surface::Dirt => (format!("1DIRT_{k:03}"), "dirt"),
        },
        Kind::Verge => (format!("1GRASS_V{k:03}"), "grass"),
        Kind::Terrain => (format!("1GRASS_T{k:03}"), "terrain"),
        // No leading digit: visual only, cars pass through.
        Kind::Tree => (format!("TREES_{k:03}"), "tree"),
        // WALL with a leading digit: solid, like the end walls.
        Kind::Building => (format!("1WALL_BUILDING_{k:03}"), "facade"),
        Kind::Roof => (format!("ROOF_{k:03}"), "roof"),
        Kind::Wall => (
            format!("1WALL_{}", m.name.trim_start_matches("wall_").to_ascii_uppercase()),
            "grass",
        ),
    };
    // A mesh with its own image (an orthophoto) uses that image's material.
    (
        name,
        m.image.map(ortho_material).unwrap_or_else(|| material.to_string()),
    )
}

fn ortho_material(i: usize) -> String {
    format!("ortho_{i:03}")
}

/// Textures (DXT1) and materials: the three tiled ones, then one per image of the track.
fn materials(images: &[gt_mesh::Image]) -> (Vec<(String, Vec<u8>)>, Vec<Material>) {
    let mut textures = vec![
        (
            "road_marked.dds".to_string(),
            dds::encode_dxt1(&textures::road_marked()),
        ),
        ("grass.dds".to_string(), dds::encode_dxt1(&textures::grass())),
        ("ground.dds".to_string(), dds::encode_dxt1(&textures::ground())),
        (
            "gravel_road.dds".to_string(),
            dds::encode_dxt1(&textures::gravel_road()),
        ),
        ("dirt_road.dds".to_string(), dds::encode_dxt1(&textures::dirt_road())),
        ("pine.dds".to_string(), dds::encode_dxt1(&gt_track::sprites::pine())),
        ("facade.dds".to_string(), dds::encode_dxt1(&textures::facade())),
        ("roof.dds".to_string(), dds::encode_dxt1(&textures::roof())),
    ];
    let mut materials = vec![
        Material::per_pixel("road", "road_marked.dds", 0.35, 0.42, 0.06, 28.0),
        Material::per_pixel("grass", "grass.dds", 0.36, 0.44, 0.005, 18.0),
        Material::per_pixel("terrain", "ground.dds", 0.36, 0.44, 0.005, 18.0),
        Material::per_pixel("gravel", "gravel_road.dds", 0.36, 0.44, 0.02, 15.0),
        Material::per_pixel("dirt", "dirt_road.dds", 0.36, 0.44, 0.01, 15.0),
        Material::tree("tree", "pine.dds"),
        Material::per_pixel("facade", "facade.dds", 0.4, 0.5, 0.04, 10.0),
        Material::per_pixel("roof", "roof.dds", 0.4, 0.5, 0.02, 10.0),
    ];
    for (i, img) in images.iter().enumerate() {
        let name = ortho_material(i);
        let tex = format!("{name}.dds");
        textures.push((tex.clone(), dds::encode_dxt1(img)));
        materials.push(Material::per_pixel(&name, &tex, 0.36, 0.44, 0.005, 18.0));
    }
    (textures, materials)
}

fn write(dir: &Path, rel: &str, data: impl AsRef<[u8]>) -> Result<()> {
    let path = dir.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, data).with_context(|| format!("writing {}", path.display()))
}

/// AC's AI drives an unsealed road at tarmac pace unless told otherwise: a pace hint of 0.8 over
/// gravel and 0.7 over dirt, up to the finish (mapcreator's in-game findings), then the run-off
/// hints that stop the AI after the finish. Sorted along the line, never overlapping.
pub fn ai_hints(t: &Track) -> Vec<(f64, f64, f64)> {
    let total = t.ai.length().max(1.0);
    let finish = t.layout.finish_s();
    let mut hints: Vec<(f64, f64, f64)> = t
        .profile
        .surface_runs()
        .into_iter()
        .filter(|(a, _, s)| !s.is_sealed() && *a < finish)
        .map(|(a, b, s)| {
            let pace = if s == Surface::Dirt { 0.7 } else { 0.8 };
            (t.ai.along_line(a) / total, t.ai.along_line(b.min(finish)) / total, pace)
        })
        .filter(|(a, b, _)| b > a)
        .collect();
    hints.extend(t.ai.runoff_hints(t.ai.along_line(finish)));
    hints
}

/// The track's TV cameras in AC's axes, with an up vector square to each camera's direction.
pub fn cameras_ini(t: &Track) -> String {
    let n = t.cameras.len();
    let cams: Vec<_> = t
        .cameras
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let f = ac_axes(c.forward);
            // World up less its share along the view direction, normalised.
            let d = f[1];
            let up = [-d * f[0], 1.0 - d * f[1], -d * f[2]];
            let l = (up[0] * up[0] + up[1] * up[1] + up[2] * up[2]).sqrt().max(1e-6);
            files::AcCamera {
                pos: ac_axes(c.pos),
                forward: f,
                up: up.map(|x| x / l),
                span: gt_track::cameras::span_on_line(c, &t.ai, k == 0, k + 1 == n),
                fov: (c.min_fov, c.max_fov),
            }
        })
        .collect();
    files::cameras_ini("Groundtruth TV", &cams)
}

/// Share of the road's length that is unsealed.
pub fn unsealed_share(p: &gt_mesh::Profile) -> f64 {
    let unsealed: f64 = p
        .surface_runs()
        .iter()
        .filter(|r| !r.2.is_sealed())
        .map(|r| r.1 - r.0)
        .sum();
    unsealed / p.length().max(1.0)
}

pub struct Written {
    pub kn5_bytes: usize,
    pub ai: AiLine,
    pub pitboxes: usize,
}

/// Writes the AC track into `dir` (created if missing; files already there are replaced).
pub fn write_track(dir: &Path, t: &Track) -> Result<Written> {
    let dummies = dummies(t);
    let pits = t.layout.grid.len();
    let (textures, materials) = materials(&t.images);
    let mut counters = HashMap::new();
    let meshes = t
        .meshes
        .iter()
        .map(|m| {
            let (name, material) = ac_name(m, &mut counters);
            Kn5Mesh::from_neutral(name, material, m)
        })
        .collect();
    let kn5 = Kn5 {
        root: t.id.clone(),
        textures,
        materials,
        meshes,
        dummies,
    }
    .to_bytes()?;
    write(dir, &format!("{}.kn5", t.id), &kn5)?;

    let line = AiLine::from_path(&t.ai);
    write(dir, "ai/fast_lane.ai", ai::write(&line))?;
    let hints = ai_hints(t);
    write(dir, "data/ai_hints.ini", files::ai_hints_ini(&hints))?;
    write(dir, "data/surfaces.ini", files::surfaces_ini())?;
    write(dir, "data/lighting.ini", files::lighting_ini())?;
    write(dir, "data/groove.ini", files::groove_ini())?;
    if !t.cameras.is_empty() {
        write(dir, "data/cameras.ini", cameras_ini(t))?;
    }

    let p = &t.profile;
    let xz: Vec<(f64, f64)> = (0..p.len()).step_by(5).map(|i| (p.east[i], -p.north[i])).collect();
    let (map_png, map_ini) = files::map(&xz)?;
    write(dir, "map.png", map_png)?;
    write(dir, "data/map.ini", map_ini)?;
    let (outline, preview) = files::ui_images(&xz)?;
    write(dir, "ui/outline.png", outline)?;
    write(dir, "ui/preview.png", preview)?;
    let m = &t.meta;
    let ui = UiInfo {
        name: &m.name,
        description: &m.description,
        country: &m.country,
        city: &m.city,
        lat: m.lat,
        lon: m.lon,
        length_m: m.length_m,
        width_m: m.width_m,
        pitboxes: pits,
        version: env!("CARGO_PKG_VERSION"),
        year: 2026,
        unsealed: unsealed_share(&t.profile),
    };
    write(dir, "ui/ui_track.json", files::ui_track_json(&ui))?;
    write(dir, "ATTRIBUTION.txt", &t.attribution)?;
    write(dir, "centreline.geojson", &t.centreline_geojson)?;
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
        .filter(|n| n.class == 2 && ["1ROAD", "1GRAVEL", "1DIRT"].iter().any(|p| n.name.starts_with(p)))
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
            for t in n.indices.as_chunks::<3>().0.iter() {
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
    use gt_mesh::{Profile, road, terrain};
    use gt_track::Meta;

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
        let mut p = Profile::build(&pts, &vec![6.5; pts.len() - 1], dem);
        // Asphalt, then gravel round the first bend, then dirt to the end.
        let n = pts.len() - 1;
        let surf: Vec<Surface> = (0..n)
            .map(|i| {
                if i < 1 {
                    Surface::Asphalt
                } else if i < 91 {
                    Surface::Gravel
                } else {
                    Surface::Dirt
                }
            })
            .collect();
        p.set_surfaces(&surf);
        let h_ref = p.height[0];
        let mut meshes = road::road_meshes(&p, h_ref);
        meshes.extend(road::end_walls(&p, h_ref));
        meshes.extend(terrain::terrain_meshes(&p, 120.0, h_ref, dem));
        let meta = Meta {
            name: "Test road".into(),
            description: "Synthetic".into(),
            country: String::new(),
            city: String::new(),
            lat: 28.0,
            lon: -16.0,
            length_m: p.length(),
            width_m: (6.5, 6.5),
            roads: vec![],
        };
        let mut t = Track::new(
            "test_road".into(),
            meta,
            p,
            h_ref,
            meshes,
            vec![],
            "test".into(),
            "{}".into(),
        )
        .unwrap();
        t.cameras = gt_track::cameras::plan(&t.profile, t.h_ref, |_, _| 200.0, |_, _| false);
        let dir = std::env::temp_dir()
            .join(format!("gt-test-{}", std::process::id()))
            .join("test_road");
        let written = write_track(&dir, &t).unwrap();
        assert_eq!(written.pitboxes, 5);
        let k = kn5::read(&std::fs::read(dir.join("test_road.kn5")).unwrap()).unwrap();
        let names: Vec<&str> = k.nodes.iter().map(|n| n.name.as_str()).collect();
        for want in [
            "1GRAVEL_002",
            "1DIRT_003",
            "1GRASS_V002",
            "1ROAD_000",
            "1GRASS_V000",
            "1GRASS_T000",
            "1WALL_END_START",
            "AC_START_0",
            "AC_AB_FINISH_R",
        ] {
            assert!(names.contains(&want), "{want} missing from {names:?}");
        }
        let hints = std::fs::read_to_string(dir.join("data/ai_hints.ini")).unwrap();
        let cams = std::fs::read_to_string(dir.join("data/cameras.ini")).unwrap();
        assert!(
            cams.contains("CAMERA_COUNT=") && cams.contains("IN_POINT=0.000000") && cams.contains("OUT_POINT=1.000000"),
            "{cams}"
        );
        assert!(
            hints.contains("VALUE=0.8") && hints.contains("VALUE=0.7") && hints.contains("VALUE=0\r\n"),
            "{hints}"
        );
        let ui = std::fs::read_to_string(dir.join("ui/ui_track.json")).unwrap();
        assert!(ui.contains("\"rally\""), "{ui}");
        let problems = validate(&dir, "test_road").unwrap();
        std::fs::remove_dir_all(dir.parent().unwrap()).ok();
        assert!(problems.is_empty(), "{problems:#?}");
    }
}
