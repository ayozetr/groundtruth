//! The game-neutral track: geometry, layout (grid, gates), AI path and metadata, in the local
//! east-north-up frame. Every game exporter reads a [`Track`]; [`gltf`] and [`json`] write it as
//! a common hand-off and for inspection.

pub mod ai;
pub mod cameras;
pub mod gltf;
pub mod json;
pub mod layout;
pub mod sprites;

use gt_mesh::{Image, Mesh, Profile};

pub use ai::AiPath;
pub use layout::{Layout, Pose};

/// Descriptive data shown in game menus.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Meta {
    pub name: String,
    pub description: String,
    pub country: String,
    pub city: String,
    /// The local frame's origin.
    pub lat: f64,
    pub lon: f64,
    pub length_m: f64,
    pub width_m: (f64, f64),
    /// The roads the route runs on, as OSM names them.
    pub roads: Vec<String>,
}

pub struct Track {
    /// Folder and file name: lowercase ASCII letters, digits and underscores.
    pub id: String,
    pub meta: Meta,
    pub profile: Profile,
    /// Subtracted from every height, so the start is near 0.
    pub h_ref: f64,
    pub meshes: Vec<Mesh>,
    /// Images meshes refer to by index (`Mesh::image`): orthophotos of terrain tiles.
    pub images: Vec<Image>,
    pub layout: Layout,
    pub ai: AiPath,
    /// Replay cameras; empty until the caller plans them (they need the ground).
    pub cameras: Vec<cameras::TvCamera>,
    /// Data notices every export must carry.
    pub attribution: String,
    /// The OSM-derived centreline (ODbL asks for it to ship with derived works).
    pub centreline_geojson: String,
}

impl Track {
    // Each argument is a different part of the track; a parameter struct would only move the list.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: String,
        meta: Meta,
        profile: Profile,
        h_ref: f64,
        meshes: Vec<Mesh>,
        images: Vec<Image>,
        attribution: String,
        centreline_geojson: String,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(
            !id.is_empty()
                && id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
            "track id must be lowercase ASCII letters, digits and underscores: {id:?}"
        );
        anyhow::ensure!(
            profile.length() >= layout::MIN_LENGTH_M,
            "the road is {:.0} m long; a track needs at least {} m",
            profile.length(),
            layout::MIN_LENGTH_M
        );
        anyhow::ensure!(
            meshes.iter().filter_map(|m| m.image).all(|i| i < images.len()),
            "a mesh refers to a missing image"
        );
        let layout = Layout::plan(&profile, h_ref);
        let ai = AiPath::build(&profile, h_ref);
        Ok(Self {
            id,
            meta,
            profile,
            h_ref,
            meshes,
            images,
            layout,
            ai,
            cameras: Vec::new(),
            attribution,
            centreline_geojson,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use gt_mesh::{road, terrain};

    /// A small synthetic track: a straight into a bend on a slope.
    pub fn sample() -> Track {
        let mut pts = vec![(0.0, 0.0), (300.0, 0.0)];
        for k in 1..=90 {
            let a = (k as f64).to_radians();
            pts.push((300.0 + 60.0 * a.sin(), 60.0 - 60.0 * a.cos()));
        }
        pts.push((360.0, 500.0));
        let dem = |e: f64, n: f64| 200.0 + 0.04 * e + 0.06 * n;
        let p = Profile::build(&pts, &vec![6.5; pts.len() - 1], dem);
        let h_ref = p.height[0];
        let mut meshes = road::road_meshes(&p, h_ref);
        meshes.extend(road::end_walls(&p, h_ref));
        meshes.extend(terrain::terrain_meshes(&p, 80.0, h_ref, dem));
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
        Track::new(
            "test_road".into(),
            meta,
            p,
            h_ref,
            meshes,
            vec![],
            "test".into(),
            "{}".into(),
        )
        .unwrap()
    }

    #[test]
    fn refuses_bad_ids_and_short_roads() {
        let t = sample();
        let short = Profile::build(&[(0.0, 0.0), (200.0, 0.0)], &[6.0], |_, _| 0.0);
        assert!(
            Track::new(
                "ok".into(),
                t.meta.clone(),
                short,
                0.0,
                vec![],
                vec![],
                String::new(),
                String::new()
            )
            .is_err()
        );
        assert!(
            Track::new(
                "Bad Id".into(),
                t.meta.clone(),
                t.profile.clone(),
                0.0,
                vec![],
                vec![],
                String::new(),
                String::new()
            )
            .is_err()
        );
    }
}
