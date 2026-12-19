//! A whole AC track folder from a neutral [`Track`]: the KN5 with its logic dummies, the AI line,
//! data, map and UI files.

use crate::ai::{self, AiLine};
use crate::dds;
use crate::files::{self, UiInfo};
use crate::kn5::{self, Dummy, Kn5, Kn5Mesh, Material, ac_axes};
use crate::textures;
use anyhow::{Context, Result};
use gt_mesh::{Kind, Mesh, Surface};
use gt_track::{Pose, Track, Variant};
use std::collections::HashMap;
use std::path::Path;

fn dummy(name: impl Into<String>, p: &Pose) -> Dummy {
    Dummy::facing(name, ac_axes(p.pos), ac_axes(p.forward))
}

/// The logic dummies: grid spots (`AC_PIT_n` and `AC_START_n` on the same spots), the hot-lap start
/// and the timing gates (`AC_AB_START_L/R`, `AC_AB_FINISH_L/R`).
pub fn dummies(v: &Variant) -> Vec<Dummy> {
    let l = &v.layout;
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
        // Drivable with the road's grip, but off the track (SIDE is not valid track).
        Kind::SideRoad => (
            format!("1SIDE_{k:03}"),
            match m.surface {
                Surface::Asphalt => "road",
                Surface::Gravel => "gravel",
                Surface::Dirt => "dirt",
            },
        ),
        Kind::Verge => (format!("1GRASS_V{k:03}"), "grass"),
        // The far ground: no leading digit, seen and not solid.
        Kind::Terrain if m.style == 2 => (format!("FAR_{k:03}"), "terrain"),
        Kind::Terrain => (format!("1GRASS_T{k:03}"), "terrain"),
        // No leading digit: visual only, cars pass through.
        Kind::Tree => (format!("TREES_{k:03}"), "tree"),
        // WALL with a leading digit: solid, like the end walls.
        Kind::Building => (
            format!("1WALL_BUILDING_{k:03}"),
            ["facade_0", "facade_1", "facade_2"][m.style as usize % 3],
        ),
        Kind::Roof => (format!("ROOF_{k:03}"), "roof"),
        // No leading digit: seen, not solid, so the paint never lifts a wheel.
        Kind::Marking => (format!("MARKING_{k:03}"), "paint"),
        // No leading digit: seen, not solid. Drawn from the sign atlas (its image).
        Kind::Sign => (format!("SIGNS_{k:03}"), "roof"),
        // Solid, and seen: a rail, a stone wall, a fence or a hedge.
        Kind::Barrier => (
            format!("1WALL_{}", m.name.to_ascii_uppercase()),
            match m.style {
                0 => "rail",
                2 => "wire_fence",
                3 => "wood_fence",
                4 => "hedge",
                _ => "stone",
            },
        ),
        // No leading digit: seen, not solid. Posts, rocks and shrubs of our own.
        Kind::Prop => (
            format!("PROPS_{k:03}"),
            match m.style {
                0 => "post",
                1 => "rock",
                _ => "shrub",
            },
        ),
        // Solid, and seen: bridges.
        Kind::Structure => (format!("1WALL_{}", m.name.to_ascii_uppercase()), "concrete"),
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
        ("road.dds".to_string(), dds::encode_dxt1(&textures::road())),
        ("paint.dds".to_string(), dds::encode_dxt1(&textures::paint())),
        ("grass.dds".to_string(), dds::encode_dxt1(&textures::grass())),
        ("ground.dds".to_string(), dds::encode_dxt1(&textures::ground())),
        (
            "gravel_road.dds".to_string(),
            dds::encode_dxt1(&textures::gravel_road()),
        ),
        ("dirt_road.dds".to_string(), dds::encode_dxt1(&textures::dirt_road())),
        ("pine.dds".to_string(), dds::encode_dxt1(&gt_track::sprites::pine())),
        (
            "facade_0.dds".to_string(),
            dds::encode_dxt1(&textures::facade(textures::FACADE_COLOURS[0])),
        ),
        (
            "facade_1.dds".to_string(),
            dds::encode_dxt1(&textures::facade(textures::FACADE_COLOURS[1])),
        ),
        (
            "facade_2.dds".to_string(),
            dds::encode_dxt1(&textures::facade(textures::FACADE_COLOURS[2])),
        ),
        ("roof.dds".to_string(), dds::encode_dxt1(&textures::roof())),
        (
            "guardrail.dds".to_string(),
            dds::encode_dxt1(&gt_track::sprites::guardrail()),
        ),
        ("stone_wall.dds".to_string(), dds::encode_dxt1(&textures::stone_wall())),
        ("concrete.dds".to_string(), dds::encode_dxt1(&textures::concrete())),
        (
            "wire_fence.dds".to_string(),
            dds::encode_dxt1(&gt_track::sprites::wire_fence()),
        ),
        (
            "wood_fence.dds".to_string(),
            dds::encode_dxt1(&gt_track::sprites::wood_fence()),
        ),
        ("hedge.dds".to_string(), dds::encode_dxt1(&textures::hedge())),
        ("post.dds".to_string(), dds::encode_dxt1(&textures::marker_post())),
        ("rock.dds".to_string(), dds::encode_dxt1(&textures::rock())),
        ("shrub.dds".to_string(), dds::encode_dxt1(&gt_track::sprites::shrub())),
    ];
    let mut materials = vec![
        Material::per_pixel("road", "road.dds", 0.35, 0.42, 0.06, 28.0),
        Material::per_pixel("paint", "paint.dds", 0.38, 0.46, 0.08, 20.0),
        Material::per_pixel("grass", "grass.dds", 0.36, 0.44, 0.005, 18.0),
        Material::per_pixel("terrain", "ground.dds", 0.36, 0.44, 0.005, 18.0),
        Material::per_pixel("gravel", "gravel_road.dds", 0.36, 0.44, 0.02, 15.0),
        Material::per_pixel("dirt", "dirt_road.dds", 0.36, 0.44, 0.01, 15.0),
        Material::tree("tree", "pine.dds"),
        Material::per_pixel("facade_0", "facade_0.dds", 0.4, 0.5, 0.04, 10.0),
        Material::per_pixel("facade_1", "facade_1.dds", 0.4, 0.5, 0.04, 10.0),
        Material::per_pixel("facade_2", "facade_2.dds", 0.4, 0.5, 0.04, 10.0),
        Material::per_pixel("roof", "roof.dds", 0.4, 0.5, 0.02, 10.0),
        Material::per_pixel_cutout("rail", "guardrail.dds", 0.4, 0.5, 0.3, 30.0),
        Material::per_pixel("stone", "stone_wall.dds", 0.4, 0.5, 0.01, 8.0),
        Material::per_pixel("concrete", "concrete.dds", 0.4, 0.5, 0.03, 10.0),
        Material::per_pixel_cutout("wire_fence", "wire_fence.dds", 0.4, 0.5, 0.3, 30.0),
        Material::per_pixel_cutout("wood_fence", "wood_fence.dds", 0.4, 0.5, 0.02, 10.0),
        Material::per_pixel("hedge", "hedge.dds", 0.36, 0.44, 0.005, 12.0),
        Material::per_pixel("post", "post.dds", 0.4, 0.5, 0.1, 20.0),
        Material::per_pixel("rock", "rock.dds", 0.36, 0.44, 0.01, 8.0),
        Material::tree("shrub", "shrub.dds"),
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
pub fn ai_hints(v: &Variant) -> Vec<(f64, f64, f64)> {
    let total = v.ai.length().max(1.0);
    let finish = v.layout.finish_s();
    let mut hints: Vec<(f64, f64, f64)> = v
        .profile
        .surface_runs()
        .into_iter()
        .filter(|(a, _, s)| !s.is_sealed() && *a < finish)
        .map(|(a, b, s)| {
            let pace = if s == Surface::Dirt { 0.7 } else { 0.8 };
            (v.ai.along_line(a) / total, v.ai.along_line(b.min(finish)) / total, pace)
        })
        .filter(|(a, b, _)| b > a)
        .collect();
    hints.extend(v.ai.runoff_hints(v.ai.along_line(finish)));
    hints
}

/// The track's TV cameras in AC's axes, with an up vector square to each camera's direction.
pub fn cameras_ini(v: &Variant) -> String {
    let n = v.cameras.len();
    let cams: Vec<_> = v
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
                span: gt_track::cameras::span_on_line(c, &v.ai, k == 0, k + 1 == n),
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
    /// Per variant: name, AI line, grid spots.
    pub variants: Vec<(String, AiLine, usize)>,
}

/// Where a variant's files go: with one variant, the track's root (AC's single-layout folder);
/// with more, AC's multi-layout folder (`<variant>/`, `ui/<variant>/`, `<id>_<variant>.kn5` and a
/// `models_<variant>.ini` naming it). Each KN5 carries the full geometry and its variant's logic.
struct Paths {
    kn5: String,
    data: String,
    ui: String,
    models_ini: Option<String>,
}

fn paths(t: &Track, v: &Variant) -> Paths {
    if t.variants.len() == 1 {
        Paths {
            kn5: format!("{}.kn5", t.id),
            data: String::new(),
            ui: "ui/".into(),
            models_ini: None,
        }
    } else {
        Paths {
            kn5: format!("{}_{}.kn5", t.id, v.name),
            data: format!("{}/", v.name),
            ui: format!("ui/{}/", v.name),
            models_ini: Some(format!("models_{}.ini", v.name)),
        }
    }
}

/// Writes the AC track into `dir` (created if missing; files already there are replaced).
pub fn write_track(dir: &Path, t: &Track) -> Result<Written> {
    let (textures, materials) = materials(&t.images);
    let mut counters = HashMap::new();
    let meshes: Vec<Kn5Mesh> = t
        .meshes
        .iter()
        .map(|m| {
            let (name, material) = ac_name(m, &mut counters);
            Kn5Mesh::from_neutral(name, material, m)
        })
        .collect();
    // One KN5 value for all variants: only the logic dummies differ between them.
    let mut model = Kn5 {
        root: t.id.clone(),
        textures,
        materials,
        meshes,
        dummies: Vec::new(),
    };
    let mut written = Written {
        kn5_bytes: 0,
        variants: Vec::new(),
    };
    for v in &t.variants {
        let at = paths(t, v);
        let pits = v.layout.grid.len();
        model.dummies = dummies(v);
        let kn5 = model.to_bytes()?;
        write(dir, &at.kn5, &kn5)?;
        written.kn5_bytes += kn5.len();
        if let Some(ini) = &at.models_ini {
            write(
                dir,
                ini,
                files::ini(&[(
                    "MODEL_0".into(),
                    vec![
                        ("FILE", at.kn5.clone()),
                        ("POSITION", "0,0,0".into()),
                        ("ROTATION", "0,0,0".into()),
                    ],
                )]),
            )?;
        }

        let d = &at.data;
        let line = AiLine::from_path(&v.ai);
        write(dir, &format!("{d}ai/fast_lane.ai"), ai::write(&line))?;
        write(dir, &format!("{d}data/ai_hints.ini"), files::ai_hints_ini(&ai_hints(v)))?;
        write(dir, &format!("{d}data/surfaces.ini"), files::surfaces_ini())?;
        write(dir, &format!("{d}data/lighting.ini"), files::lighting_ini())?;
        write(dir, &format!("{d}data/groove.ini"), files::groove_ini())?;
        if !v.cameras.is_empty() {
            write(dir, &format!("{d}data/cameras.ini"), cameras_ini(v))?;
        }

        // Map images in the variant's own order, so the start marker sits at its start.
        let p = &v.profile;
        let xz: Vec<(f64, f64)> = (0..p.len()).step_by(5).map(|i| (p.east[i], -p.north[i])).collect();
        let (map_png, map_ini) = files::map(&xz)?;
        write(dir, &format!("{d}map.png"), map_png)?;
        write(dir, &format!("{d}data/map.ini"), map_ini)?;
        let (outline, preview) = files::ui_images(&xz)?;
        write(dir, &format!("{}outline.png", at.ui), outline)?;
        write(dir, &format!("{}preview.png", at.ui), preview)?;
        let m = &t.meta;
        let name = if t.variants.len() == 1 && v.name == "forward" {
            m.name.clone()
        } else {
            format!("{} ({})", m.name, v.name)
        };
        let ui = UiInfo {
            name: &name,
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
            unsealed: unsealed_share(p),
        };
        write(dir, &format!("{}ui_track.json", at.ui), files::ui_track_json(&ui))?;
        written.variants.push((v.name.clone(), line, pits));
    }
    write(dir, "ATTRIBUTION.txt", &t.attribution)?;
    write(dir, "centreline.geojson", &t.centreline_geojson)?;
    write(
        dir,
        crate::install::MARKER,
        format!("groundtruth {}\n", env!("CARGO_PKG_VERSION")),
    )?;
    Ok(written)
}

/// The variants a written track folder holds, as (kn5 file, data prefix, ui prefix, name).
fn written_variants(dir: &Path, id: &str) -> Result<Vec<(String, String, String, String)>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if let Some(v) = name.strip_prefix("models_").and_then(|n| n.strip_suffix(".ini")) {
            out.push((
                format!("{id}_{v}.kn5"),
                format!("{v}/"),
                format!("ui/{v}/"),
                v.to_string(),
            ));
        }
    }
    out.sort();
    if out.is_empty() {
        out.push((format!("{id}.kn5"), String::new(), "ui/".into(), "main".into()));
    }
    Ok(out)
}

/// Reads a written track back and checks what the game relies on, in every layout: the KN5 parses,
/// every physics mesh has a surface, each spawn and AI point stands just above a road triangle.
/// Returns the problems found, each prefixed with its layout when there are several.
pub fn validate(dir: &Path, id: &str) -> Result<Vec<String>> {
    let variants = written_variants(dir, id)?;
    let several = variants.len() > 1;
    let mut problems = Vec::new();
    for (kn5_file, data, ui, name) in variants {
        for p in validate_layout(dir, &kn5_file, &data, &ui)? {
            problems.push(if several { format!("{name}: {p}") } else { p });
        }
    }
    Ok(problems)
}

fn validate_layout(dir: &Path, kn5_file: &str, data: &str, ui: &str) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    let k = kn5::read(&std::fs::read(dir.join(kn5_file))?)?;
    let surfaces = std::fs::read_to_string(dir.join(format!("{data}data/surfaces.ini")))?;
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
    let line = ai::read(&std::fs::read(dir.join(format!("{data}ai/fast_lane.ai")))?)?;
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
    let ui: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{ui}ui_track.json")))?)?;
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
        let build = |directions| {
            let mut t = Track::new(
                "test_road".into(),
                meta.clone(),
                p.clone(),
                h_ref,
                meshes.clone(),
                vec![],
                "test".into(),
                "{}".into(),
                directions,
            )
            .unwrap();
            for v in &mut t.variants {
                v.cameras = gt_track::cameras::plan(&v.profile, t.h_ref, |_, _| 200.0, |_, _| false);
            }
            t
        };
        let t = build(gt_track::Directions::Forward);
        let dir = std::env::temp_dir()
            .join(format!("gt-test-{}", std::process::id()))
            .join("test_road");
        let written = write_track(&dir, &t).unwrap();
        assert_eq!(written.variants[0].2, 5);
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
        assert!(problems.is_empty(), "{problems:#?}");

        // Both ways: AC's multi-layout folder, each layout valid on its own.
        let both = build(gt_track::Directions::Both);
        let dir2 = dir.parent().unwrap().join("test_road_both");
        write_track(&dir2, &both).unwrap();
        for f in [
            "test_road_forward.kn5",
            "test_road_reverse.kn5",
            "models_forward.ini",
            "models_reverse.ini",
            "forward/ai/fast_lane.ai",
            "reverse/data/cameras.ini",
            "ui/reverse/ui_track.json",
            "reverse/map.png",
        ] {
            assert!(dir2.join(f).exists(), "{f} missing");
        }
        assert!(!dir2.join("test_road.kn5").exists());
        let models = std::fs::read_to_string(dir2.join("models_reverse.ini")).unwrap();
        assert!(models.contains("FILE=test_road_reverse.kn5"), "{models}");
        let ui = std::fs::read_to_string(dir2.join("ui/reverse/ui_track.json")).unwrap();
        assert!(ui.contains("Test road (reverse)"), "{ui}");
        let problems = validate(&dir2, "test_road").unwrap();
        std::fs::remove_dir_all(dir.parent().unwrap()).ok();
        assert!(problems.is_empty(), "{problems:#?}");
    }
}
