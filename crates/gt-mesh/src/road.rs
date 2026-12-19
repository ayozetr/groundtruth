//! The road surface, its grass verges and the invisible walls at its two ends.

use crate::local;
use crate::mesh::{Kind, Mesh};
use crate::profile::Profile;
use crate::terrain::SINK;

/// Grass verge either side of the road.
pub const VERGE: f64 = 3.0;
/// The road is cut into meshes of this length, so games can cull what's out of sight.
pub const CHUNK_M: f64 = 200.0;
/// The road texture repeats every this many metres along the road.
pub const ROAD_REPEAT_M: f64 = 12.0;

/// Height of the crown above the road's edge at station `i`: the AI line and the spawns stand on it.
pub fn crown_height(p: &Profile, i: usize) -> f64 {
    p.crown_height(i)
}

/// `road_###` and `verge_###` meshes, chunk by chunk: every `CHUNK_M`, and wherever the surface
/// changes, so each road mesh has one surface.
/// Neighbouring chunks share their boundary row, so there's no gap between them.
pub fn road_meshes(p: &Profile, h_ref: f64) -> Vec<Mesh> {
    let mut out = Vec::new();
    let n = p.len();
    let per_chunk = (CHUNK_M / crate::profile::STEP) as usize;
    let mut start = 0;
    let mut k = 0;
    while start + 1 < n {
        let mut end = (start + per_chunk).min(n - 1);
        if let Some(change) = (start + 1..=end).find(|&i| p.surface[i] != p.surface[start]) {
            end = change;
        }
        let mut road = Mesh::new(format!("road_{k:03}"), Kind::Road);
        road.surface = p.surface[start];
        let mut verge = Mesh::new(format!("verge_{k:03}"), Kind::Verge);
        let mut prev: Option<([u32; 3], [u32; 4])> = None;
        for i in start..=end {
            let (le, ln) = p.left(i);
            let hw = p.width[i] / 2.0;
            let (e, nn, h) = (p.east[i], p.north[i], p.height[i] - h_ref);
            let v = (p.s[i] / ROAD_REPEAT_M) as f32;
            let at = |off: f64, dh: f64| local(e + le * off, nn + ln * off, h + dh);
            let row = [
                road.push_vertex(at(hw, 0.0), [0.0, v]),
                road.push_vertex(at(0.0, crown_height(p, i)), [0.5, v]),
                road.push_vertex(at(-hw, 0.0), [1.0, v]),
            ];
            let gv = (p.s[i] / 4.0) as f32;
            // Left verge: outer, edge. Right verge: edge, outer. The outer edge drops to the held
            // ground; on a bridge the verge is the deck's narrow footway, level with the road.
            let (vw, vh) = if p.structure[i] == crate::profile::Structure::Bridge {
                (crate::bridges::DECK_OUT, 0.0)
            } else {
                (VERGE, -SINK + 0.05)
            };
            let vrow = [
                verge.push_vertex(at(hw + vw, vh), [0.0, gv]),
                verge.push_vertex(at(hw, 0.0), [0.75, gv]),
                verge.push_vertex(at(-hw, 0.0), [0.0, gv]),
                verge.push_vertex(at(-hw - vw, vh), [0.75, gv]),
            ];
            if let Some((r0, g0)) = prev {
                // Left is +left offset. Counter-clockwise from above: left -> centre -> next centre -> next left.
                road.push_quad(r0[0], r0[1], row[1], row[0]);
                road.push_quad(r0[1], r0[2], row[2], row[1]);
                verge.push_quad(g0[0], g0[1], vrow[1], vrow[0]);
                verge.push_quad(g0[2], g0[3], vrow[3], vrow[2]);
            }
            prev = Some((row, vrow));
        }
        road.compute_normals();
        verge.compute_normals();
        out.push(road);
        out.push(verge);
        start = end;
        k += 1;
    }
    out
}

/// Invisible double-sided walls across the road just inside each end, so a car can't drive off the
/// end of the world: `wall_end_start` and `wall_end_finish`.
pub fn end_walls(p: &Profile, h_ref: f64) -> Vec<Mesh> {
    let ends = [
        ("wall_end_start", p.index_at(1.0)),
        ("wall_end_finish", p.index_at(p.length() - 1.0)),
    ];
    ends.iter()
        .map(|(name, i)| {
            let i = *i;
            let mut m = Mesh::new(*name, Kind::Wall);
            m.renderable = false;
            m.cast_shadows = false;
            let (le, ln) = p.left(i);
            let half = p.width[i] / 2.0 + VERGE + 2.0;
            let (e, n, h) = (p.east[i], p.north[i], p.height[i] - h_ref);
            let at = |off: f64, dh: f64| local(e + le * off, n + ln * off, h + dh);
            let a = m.push_vertex(at(half, -2.0), [0.0, 0.0]);
            let b = m.push_vertex(at(-half, -2.0), [1.0, 0.0]);
            let c = m.push_vertex(at(-half, 4.0), [1.0, 1.0]);
            let d = m.push_vertex(at(half, 4.0), [0.0, 1.0]);
            m.push_quad(a, b, c, d);
            m.push_quad(a, d, c, b);
            // Normals of a double-sided quad cancel; give them the road's direction instead.
            let (te, tn) = p.tangent[i];
            let t = local(te, tn, 0.0);
            m.normals = vec![t; 4];
            m
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bend() -> Profile {
        let mut pts = vec![(0.0, 0.0)];
        for k in 0..=180 {
            let a = (k as f64).to_radians();
            pts.push((300.0 + 40.0 * a.sin(), 40.0 - 40.0 * a.cos()));
        }
        pts.push((0.0, 80.0));
        let w = vec![6.0; pts.len() - 1];
        Profile::build(&pts, &w, |e, _| 100.0 + e * 0.05)
    }

    #[test]
    fn road_faces_up_and_chunks_share_rows() {
        let p = bend();
        let meshes = road_meshes(&p, 100.0);
        assert!(meshes.len() >= 6);
        for m in &meshes {
            assert!(
                m.normals.iter().all(|n| n[2] > 0.9),
                "{} has a normal facing down",
                m.name
            );
        }
        let roads: Vec<_> = meshes.iter().filter(|m| m.kind == Kind::Road).collect();
        let last_row = &roads[0].positions[roads[0].positions.len() - 3..];
        assert_eq!(last_row, &roads[1].positions[..3]);
    }

    #[test]
    fn walls_are_invisible_and_span_the_road() {
        let p = bend();
        let walls = end_walls(&p, 100.0);
        assert_eq!(walls.len(), 2);
        assert!(walls.iter().all(|w| !w.renderable && w.kind == Kind::Wall));
    }
}
