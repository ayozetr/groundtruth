//! Trees beside the road: where they stand and their meshes.
//!
//! Each tree is two crossed vertical sprites (four faces, so both sides show), the cheapest tree a
//! game draws well from a car. Placement is a jittered grid, deterministic for a given road, kept
//! clear of the road and its verge, and only where the caller says there's forest.

use crate::local;
use crate::mesh::{Kind, MAX_VERTICES, Mesh};
use crate::profile::Profile;
use crate::road::VERGE;
use crate::terrain::StationIndex;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy)]
pub struct Spec {
    /// Mean distance between trees in a forest, metres.
    pub spacing: f64,
    /// Trees stand up to this far from the centreline.
    pub reach: f64,
    /// Free ground kept between the verge's outer edge and the nearest trunk.
    pub clearance: f64,
}

impl Default for Spec {
    fn default() -> Self {
        Self {
            spacing: 7.0,
            reach: 120.0,
            clearance: 1.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tree {
    pub east: f64,
    pub north: f64,
    /// Height of the ground at the trunk (absolute, before `h_ref`).
    pub ground: f64,
    pub height: f64,
    /// Rotation of the sprites about the vertical, radians.
    pub angle: f64,
}

fn hash(a: i64, b: i64, salt: u64) -> f64 {
    let mut h = (a as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (b as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f) ^ salt;
    h ^= h >> 31;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Where trees stand. `forest(e, n)` says whether the ground there is forest, `canopy(e, n)` how
/// tall the trees are, `ground(e, n)` the height of the ground (the terrain mesh's, so trunks stand
/// on it).
pub fn place(
    p: &Profile,
    spec: Spec,
    mut forest: impl FnMut(f64, f64) -> bool,
    canopy: impl Fn(f64, f64) -> f64,
    ground: impl Fn(f64, f64) -> f64,
) -> Vec<Tree> {
    let idx = StationIndex::new(p);
    let (mut e0, mut n0, mut e1, mut n1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for i in 0..p.len() {
        e0 = e0.min(p.east[i]);
        e1 = e1.max(p.east[i]);
        n0 = n0.min(p.north[i]);
        n1 = n1.max(p.north[i]);
    }
    let s = spec.spacing;
    let (i0, i1) = (
        ((e0 - spec.reach) / s).floor() as i64,
        ((e1 + spec.reach) / s).ceil() as i64,
    );
    let (j0, j1) = (
        ((n0 - spec.reach) / s).floor() as i64,
        ((n1 + spec.reach) / s).ceil() as i64,
    );
    let mut out = Vec::new();
    for j in j0..=j1 {
        for i in i0..=i1 {
            let e = (i as f64 + 0.1 + 0.8 * hash(i, j, 1)) * s;
            let n = (j as f64 + 0.1 + 0.8 * hash(i, j, 2)) * s;
            let Some((k, d)) = idx.nearest(e, n, spec.reach) else {
                continue;
            };
            if d < p.width[k] / 2.0 + VERGE + spec.clearance || !forest(e, n) {
                continue;
            }
            out.push(Tree {
                east: e,
                north: n,
                ground: ground(e, n),
                height: canopy(e, n) * (0.8 + 0.35 * hash(i, j, 3)),
                angle: std::f64::consts::PI * hash(i, j, 4),
            });
        }
    }
    out
}

/// Sprite width as a share of the tree's height (a pine's crown).
const WIDTH_RATIO: f64 = 0.5;
/// Trunks start this far below the ground, so slopes don't show a gap under them.
const SINK: f64 = 0.3;
/// Trees are grouped into meshes by squares of this size, so a game can cull what's out of view.
const CELL_M: f64 = 250.0;
/// 8 vertices a tree: at most this many trees a mesh stays under 65,535 vertices.
const PER_MESH: usize = 8000;

/// `tree_###` meshes (kind `Tree`): two crossed sprites a tree, each drawn from both sides, UVs
/// covering the sprite image (top of the image at the treetop). Normals point up, the usual trick so
/// sprites are lit like a canopy rather than like a wall.
pub fn tree_meshes(trees: &[Tree], h_ref: f64, view_distance: f32) -> Vec<Mesh> {
    let mut cells: HashMap<(i64, i64), Vec<&Tree>> = HashMap::new();
    for t in trees {
        cells
            .entry(((t.east / CELL_M).floor() as i64, (t.north / CELL_M).floor() as i64))
            .or_default()
            .push(t);
    }
    let mut keys: Vec<_> = cells.keys().copied().collect();
    keys.sort();
    let mut out = Vec::new();
    for key in keys {
        for group in cells[&key].chunks(PER_MESH) {
            let mut m = Mesh::new(format!("tree_{:03}", out.len()), Kind::Tree);
            m.cast_shadows = false;
            m.view_distance = Some(view_distance);
            for t in group {
                let half = t.height * WIDTH_RATIO / 2.0;
                let (z0, z1) = (t.ground - SINK - h_ref, t.ground + t.height - h_ref);
                for a in [t.angle, t.angle + std::f64::consts::FRAC_PI_2] {
                    let (dx, dy) = (a.cos() * half, a.sin() * half);
                    let v0 = m.push_vertex(local(t.east - dx, t.north - dy, z0), [0.0, 1.0]);
                    let v1 = m.push_vertex(local(t.east + dx, t.north + dy, z0), [1.0, 1.0]);
                    let v2 = m.push_vertex(local(t.east + dx, t.north + dy, z1), [1.0, 0.0]);
                    let v3 = m.push_vertex(local(t.east - dx, t.north - dy, z1), [0.0, 0.0]);
                    m.push_quad(v0, v1, v2, v3);
                    m.push_quad(v0, v3, v2, v1);
                }
            }
            // push_vertex already gave every vertex an up normal; keep it.
            out.push(m);
        }
    }
    out
}

/// Collision for the trees a car can reach: an invisible solid square trunk, 0.6 m across and
/// 4 m tall (8 shared vertices), for every tree within `within` metres of the road's edge, in
/// `wall_trees_###` meshes.
pub fn trunk_colliders(p: &Profile, trees: &[Tree], h_ref: f64, within: f64) -> Vec<Mesh> {
    let idx = StationIndex::new(p);
    let near: Vec<&Tree> = trees
        .iter()
        .filter(|t| {
            idx.nearest(t.east, t.north, 200.0)
                .is_some_and(|(k, d)| d - p.width[k] / 2.0 < within)
        })
        .collect();
    let mut out = Vec::new();
    for group in near.chunks(MAX_VERTICES / 8) {
        let mut m = Mesh::new(format!("wall_trees_{:03}", out.len()), Kind::Wall);
        m.renderable = false;
        m.cast_shadows = false;
        for t in group {
            let (z0, z1) = (t.ground - SINK - h_ref, t.ground + 4.0 - h_ref);
            // 8 shared corners: collision needs no per-face normals.
            let c = [(-0.3, -0.3), (0.3, -0.3), (0.3, 0.3), (-0.3, 0.3)];
            let low: Vec<u32> = c
                .iter()
                .map(|d| m.push_vertex(local(t.east + d.0, t.north + d.1, z0), [0.0, 0.0]))
                .collect();
            let high: Vec<u32> = c
                .iter()
                .map(|d| m.push_vertex(local(t.east + d.0, t.north + d.1, z1), [0.0, 1.0]))
                .collect();
            for k in 0..4 {
                let j = (k + 1) % 4;
                m.push_quad(low[k], low[j], high[j], high[k]);
            }
        }
        m.compute_normals();
        out.push(m);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road() -> Profile {
        Profile::build(&[(0.0, 0.0), (600.0, 0.0)], &[6.0], |_, _| 100.0)
    }

    #[test]
    fn trees_keep_off_the_road_and_inside_the_forest() {
        let p = road();
        // Forest only north of the road.
        let trees = place(&p, Spec::default(), |_, n| n > 0.0, |_, _| 12.0, |_, _| 100.0);
        assert!(!trees.is_empty());
        // Beside the road (past its ends the nearest station is the end, so trees may stand closer
        // to the line there, away from the asphalt).
        let beside = trees.iter().filter(|t| (0.0..=600.0).contains(&t.east));
        assert!(
            beside.clone().all(|t| t.north >= 3.0 + VERGE + 1.5),
            "a tree on the verge"
        );
        assert!(trees.iter().all(|t| t.north <= 120.0 + 1.0));
        assert!(trees.iter().all(|t| (9.6..=13.8).contains(&t.height)));
        // About one tree per spacing squared over the band.
        let expected = 600.0 * (120.0 - 7.5) / 49.0;
        let n = beside.count() as f64;
        assert!(
            (n - expected).abs() < expected * 0.15,
            "{n} trees, expected about {expected}"
        );
        // Same road, same trees.
        assert_eq!(
            trees,
            place(&p, Spec::default(), |_, n| n > 0.0, |_, _| 12.0, |_, _| 100.0)
        );
    }

    #[test]
    fn only_trees_near_the_road_get_trunks() {
        let p = road();
        let trees = place(&p, Spec::default(), |_, _| true, |_, _| 12.0, |_, _| 100.0);
        let walls = trunk_colliders(&p, &trees, 100.0, 30.0);
        let n: usize = walls.iter().map(|m| m.positions.len()).sum::<usize>() / 8;
        // Distance to the road's centre segment, beyond its ends too, less the half width.
        let expected = trees
            .iter()
            .filter(|t| {
                let e = t.east.clamp(0.0, p.length());
                (t.east - e).hypot(t.north) - 3.0 < 30.0
            })
            .count();
        assert!(n.abs_diff(expected) <= 5, "{n} trunks, {expected} expected");
        assert!(
            walls
                .iter()
                .all(|m| !m.renderable && m.kind == Kind::Wall && m.name.starts_with("wall_"))
        );
    }

    #[test]
    fn meshes_stay_under_the_vertex_limit_and_face_up() {
        let p = road();
        let trees = place(
            &p,
            Spec {
                spacing: 3.0,
                reach: 60.0,
                ..Spec::default()
            },
            |_, _| true,
            |_, _| 12.0,
            |_, _| 100.0,
        );
        let meshes = tree_meshes(&trees, 100.0, 800.0);
        assert!(meshes.iter().all(|m| m.positions.len() <= crate::mesh::MAX_VERTICES));
        assert_eq!(meshes.iter().map(|m| m.positions.len()).sum::<usize>(), trees.len() * 8);
        assert!(
            meshes
                .iter()
                .all(|m| m.normals.iter().all(|n| n[2] > 0.99) && m.view_distance == Some(800.0))
        );
    }
}
