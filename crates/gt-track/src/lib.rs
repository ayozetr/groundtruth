//! The game-neutral track: geometry, layout (grid, gates), AI path and metadata, in the local
//! east-north-up frame. Every game exporter reads a [`Track`]; [`gltf`] and [`json`] write it as
//! a common hand-off and for inspection.

pub mod ai;
pub mod cameras;
pub mod gltf;
pub mod json;
pub mod layout;
pub mod pacenotes;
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

/// One way of driving the road: its own start and finish, grid, AI path and cameras.
pub struct Variant {
    /// `forward` (the way the road was asked for) or `reverse`.
    pub name: String,
    /// The road in this variant's driving order.
    pub profile: Profile,
    pub layout: Layout,
    pub ai: AiPath,
    /// Replay cameras; empty until the caller plans them (they need the ground).
    pub cameras: Vec<cameras::TvCamera>,
}

impl Variant {
    fn new(name: &str, profile: Profile, h_ref: f64) -> Self {
        let layout = Layout::plan(&profile, h_ref);
        let ai = AiPath::build(&profile, h_ref);
        Self {
            name: name.into(),
            profile,
            layout,
            ai,
            cameras: Vec::new(),
        }
    }
}

/// Which ways the road is driven.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Directions {
    Forward,
    Reverse,
    Both,
}

pub struct Track {
    /// Folder and file name: lowercase ASCII letters, digits and underscores.
    pub id: String,
    pub meta: Meta,
    /// The road as built, in the forward direction; the geometry follows it.
    pub profile: Profile,
    /// Subtracted from every height, so the start is near 0.
    pub h_ref: f64,
    pub meshes: Vec<Mesh>,
    /// Images meshes refer to by index (`Mesh::image`): orthophotos of terrain tiles.
    pub images: Vec<Image>,
    /// Guardrail and wall sections and trees, for games that draw them with models of their own
    /// (the meshes already have them, for games that don't). Empty until the caller adds them.
    pub props: Vec<gt_mesh::props::Prop>,
    /// One or two ways of driving it, on the same geometry.
    pub variants: Vec<Variant>,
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
        directions: Directions,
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
        let mut variants = Vec::new();
        if directions != Directions::Reverse {
            variants.push(Variant::new("forward", profile.clone(), h_ref));
        }
        if directions != Directions::Forward {
            variants.push(Variant::new("reverse", profile.reversed(), h_ref));
        }
        Ok(Self {
            id,
            meta,
            profile,
            h_ref,
            meshes,
            images,
            props: Vec::new(),
            variants,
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
            Directions::Both,
        )
        .unwrap()
    }

    #[test]
    fn both_directions_share_the_geometry_and_run_opposite_ways() {
        let t = sample();
        assert_eq!(t.variants.len(), 2);
        let (f, r) = (&t.variants[0], &t.variants[1]);
        assert_eq!((f.name.as_str(), r.name.as_str()), ("forward", "reverse"));
        // Reverse starts where forward ends, and its grid stands near the far end.
        let end = (f.profile.east.last().unwrap(), f.profile.north.last().unwrap());
        assert_eq!((&r.profile.east[0], &r.profile.north[0]), end);
        let g = r.layout.grid[0].pos;
        assert!(((g[0] as f64 - end.0).hypot(g[1] as f64 - end.1) - 42.0).abs() < 2.0);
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
                String::new(),
                Directions::Forward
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
                String::new(),
                Directions::Forward
            )
            .is_err()
        );
    }
}
