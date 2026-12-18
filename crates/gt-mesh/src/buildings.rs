//! Buildings: footprints raised to their height, standing on the terrain, kept off the road.
//!
//! Each building is its footprint's walls, one flat quad per edge (so walls are lit flat), and a
//! flat roof triangulated by ear clipping. Walls start below the lowest ground under the footprint
//! and the roof sits the building's height above the highest, so on a slope no gap shows and the
//! roof is level.

use crate::local;
use crate::mesh::{Kind, MAX_VERTICES, Mesh};
use crate::profile::Profile;
use crate::road::VERGE;
use crate::terrain::StationIndex;
use std::collections::HashMap;

/// Storey height, metres, plus a parapet on top.
pub const FLOOR_M: f64 = 3.0;
const PARAPET_M: f64 = 0.4;
/// Walls start this far below the lowest ground under the footprint.
const SINK_M: f64 = 0.5;
/// Facade textures repeat every this many metres across (one window bay) and up (one floor).
const BAY_M: f64 = 3.0;
const CELL_M: f64 = 250.0;
/// Facade looks buildings are spread over.
pub const FACADE_STYLES: u8 = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct Footprint {
    /// Exterior ring in the local frame (east, north), either winding.
    pub ring: Vec<(f64, f64)>,
    pub floors: u32,
}

impl Footprint {
    pub fn height(&self) -> f64 {
        self.floors as f64 * FLOOR_M + PARAPET_M
    }
}

fn signed_area(r: &[(f64, f64)]) -> f64 {
    let n = r.len();
    (0..n)
        .map(|i| r[i].0 * r[(i + 1) % n].1 - r[(i + 1) % n].0 * r[i].1)
        .sum::<f64>()
        / 2.0
}

/// Triangles of a simple polygon given counter-clockwise, as index triples (ear clipping).
pub fn triangulate(r: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let mut idx: Vec<usize> = (0..r.len()).collect();
    let mut out = Vec::new();
    let cross = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let inside = |p: (f64, f64), a, b, c| cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0;
    let mut guard = 0;
    while idx.len() > 3 && guard < 10 * r.len() {
        guard += 1;
        let n = idx.len();
        let mut clipped = false;
        for k in 0..n {
            let (ia, ib, ic) = (idx[(k + n - 1) % n], idx[k], idx[(k + 1) % n]);
            let (a, b, c) = (r[ia], r[ib], r[ic]);
            if cross(a, b, c) <= 1e-12 {
                continue; // reflex or flat corner
            }
            let blocked = idx
                .iter()
                .any(|&j| j != ia && j != ib && j != ic && inside(r[j], a, b, c));
            if !blocked {
                out.push([ia, ib, ic]);
                idx.remove(k);
                clipped = true;
                break;
            }
        }
        if !clipped {
            // Degenerate input (self-touching ring): drop the flattest corner and go on.
            let n = idx.len();
            let k = (0..n)
                .min_by(|&x, &y| {
                    let f = |k: usize| cross(r[idx[(k + n - 1) % n]], r[idx[k]], r[idx[(k + 1) % n]]).abs();
                    f(x).total_cmp(&f(y))
                })
                .expect("non-empty");
            idx.remove(k);
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

/// Footprints that don't touch the road or its verges (plus `clearance`) and lie within `reach`
/// of the centreline, and how many were left out for touching the road.
pub fn keep_off_road(p: &Profile, footprints: Vec<Footprint>, reach: f64, clearance: f64) -> (Vec<Footprint>, usize) {
    let idx = StationIndex::new(p);
    let mut on_road = 0;
    let kept = footprints
        .into_iter()
        .filter(|f| {
            let mut near = false;
            for (k, &(e, n)) in f.ring.iter().enumerate() {
                // Corners, and each edge's midpoint, so a long wall across the road is caught.
                let (e2, n2) = f.ring[(k + 1) % f.ring.len()];
                for (x, y) in [(e, n), ((e + e2) / 2.0, (n + n2) / 2.0)] {
                    match idx.nearest(x, y, reach) {
                        Some((i, d)) if d < p.width[i] / 2.0 + VERGE + clearance => {
                            on_road += 1;
                            return false;
                        }
                        Some(_) => near = true,
                        None => {}
                    }
                }
            }
            near
        })
        .collect();
    (kept, on_road)
}

/// `building_walls_###` and `building_roof_###` meshes, grouped by 250 m squares. `ground(e, n)` is
/// the ground height (absolute); heights are written less `h_ref`.
pub fn building_meshes(footprints: &[Footprint], h_ref: f64, ground: impl Fn(f64, f64) -> f64) -> Vec<Mesh> {
    // Grouped by square and facade style; the style is a stable hash of the footprint's first corner.
    let mut cells: HashMap<(i64, i64, u8), Vec<&Footprint>> = HashMap::new();
    for f in footprints {
        let (e, n) = f.ring[0];
        let h =
            ((e * 10.0).round() as i64).wrapping_mul(73_856_093) ^ ((n * 10.0).round() as i64).wrapping_mul(19_349_663);
        let style = h.rem_euclid(FACADE_STYLES as i64) as u8;
        cells
            .entry(((e / CELL_M).floor() as i64, (n / CELL_M).floor() as i64, style))
            .or_default()
            .push(f);
    }
    let mut keys: Vec<_> = cells.keys().copied().collect();
    keys.sort();
    let mut out: Vec<Mesh> = Vec::new();
    let new_pair = |out: &Vec<Mesh>, style: u8| {
        let k = out.len() / 2;
        let mut walls = Mesh::new(format!("building_walls_{k:03}"), Kind::Building);
        walls.style = style;
        let mut roof = Mesh::new(format!("building_roof_{k:03}"), Kind::Roof);
        walls.cast_shadows = true;
        roof.cast_shadows = true;
        (walls, roof)
    };
    for key in keys {
        let (mut walls, mut roof) = new_pair(&out, key.2);
        for f in &cells[&key] {
            let mut ring = f.ring.clone();
            if signed_area(&ring) < 0.0 {
                ring.reverse();
            }
            if signed_area(&ring).abs() < 1.0 {
                continue; // under 1 m²: a slip of a footprint
            }
            if walls.positions.len() + 4 * ring.len() > MAX_VERTICES || roof.positions.len() + ring.len() > MAX_VERTICES
            {
                out.push(walls);
                out.push(roof);
                (walls, roof) = new_pair(&out, key.2);
            }
            let heights: Vec<f64> = ring.iter().map(|&(e, n)| ground(e, n)).collect();
            let low = heights.iter().cloned().fold(f64::MAX, f64::min) - SINK_M - h_ref;
            let top = heights.iter().cloned().fold(f64::MIN, f64::max) + f.height() - h_ref;
            let mut along = 0.0;
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                let len = (b.0 - a.0).hypot(b.1 - a.1);
                let (u0, u1) = ((along / BAY_M) as f32, ((along + len) / BAY_M) as f32);
                let (v0, v1) = (((top - low) / BAY_M) as f32, 0.0);
                // Counter-clockwise ring: outside is to the right of a -> b. Seen from outside,
                // a-bottom, b-bottom, b-top, a-top goes counter-clockwise.
                let q = [
                    walls.push_vertex(local(a.0, a.1, low), [u0, v0]),
                    walls.push_vertex(local(b.0, b.1, low), [u1, v0]),
                    walls.push_vertex(local(b.0, b.1, top), [u1, v1]),
                    walls.push_vertex(local(a.0, a.1, top), [u0, v1]),
                ];
                walls.push_quad(q[0], q[1], q[2], q[3]);
                along += len;
            }
            let base = roof.positions.len() as u32;
            for &(e, n) in &ring {
                roof.push_vertex(local(e, n, top), [(e / 4.0) as f32, (n / 4.0) as f32]);
            }
            for t in triangulate(&ring) {
                roof.triangles
                    .push([base + t[0] as u32, base + t[1] as u32, base + t[2] as u32]);
            }
        }
        out.push(walls);
        out.push(roof);
    }
    let mut out: Vec<Mesh> = out.into_iter().filter(|m| !m.triangles.is_empty()).collect();
    for m in &mut out {
        m.compute_normals();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ear_clipping_covers_an_l_shape() {
        let l = [
            (0.0, 0.0),
            (10.0, 0.0),
            (10.0, 4.0),
            (4.0, 4.0),
            (4.0, 10.0),
            (0.0, 10.0),
        ];
        let t = triangulate(&l);
        assert_eq!(t.len(), 4);
        let area: f64 = t
            .iter()
            .map(|t| {
                let (a, b, c) = (l[t[0]], l[t[1]], l[t[2]]);
                ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)) / 2.0
            })
            .sum();
        assert!((area - 64.0).abs() < 1e-9, "{area}");
    }

    #[test]
    fn walls_face_out_and_the_roof_up() {
        // A 10 x 6 box drawn clockwise, on ground sloping 1 m across.
        let f = Footprint {
            ring: vec![(0.0, 0.0), (0.0, 6.0), (10.0, 6.0), (10.0, 0.0)],
            floors: 2,
        };
        let m = building_meshes(&[f], 100.0, |e, _| 100.0 + e * 0.1);
        let walls = m.iter().find(|m| m.kind == Kind::Building).unwrap();
        let roof = m.iter().find(|m| m.kind == Kind::Roof).unwrap();
        assert!(roof.normals.iter().all(|n| n[2] > 0.99));
        assert!(roof.positions.iter().all(|p| (p[2] - (1.0 + 6.4) as f32).abs() < 1e-4));
        for (p, n) in walls.positions.iter().zip(&walls.normals) {
            // Away from the box's centre (5, 3).
            let out = (p[0] - 5.0) * n[0] + (p[1] - 3.0) * n[1];
            assert!(out > 0.0, "wall normal {n:?} at {p:?} points in");
        }
        assert!(walls.positions.iter().map(|p| p[2]).fold(f32::MAX, f32::min) < -0.49);
        assert!(walls.style < FACADE_STYLES);
    }

    #[test]
    fn buildings_on_the_road_are_dropped() {
        let p = Profile::build(&[(0.0, 0.0), (500.0, 0.0)], &[6.0], |_, _| 0.0);
        let sq = |e: f64, n: f64| Footprint {
            ring: vec![(e, n), (e + 8.0, n), (e + 8.0, n + 8.0), (e, n + 8.0)],
            floors: 1,
        };
        // On the verge, clear of it, too far, and a long one whose corners are clear but whose
        // edge crosses the road.
        let long = Footprint {
            ring: vec![(100.0, -12.0), (104.0, -12.0), (104.0, 12.0), (100.0, 12.0)],
            floors: 1,
        };
        let (kept, on_road) = keep_off_road(
            &p,
            vec![sq(50.0, 4.0), sq(200.0, 10.0), sq(300.0, 300.0), long],
            150.0,
            1.0,
        );
        assert_eq!(kept, vec![sq(200.0, 10.0)]);
        assert_eq!(on_road, 2);
    }
}
