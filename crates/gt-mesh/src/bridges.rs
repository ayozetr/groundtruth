//! Bridges: a concrete deck under the road with a parapet each side, and piers down to the valley
//! floor. The road itself is laid level across by `Profile::level_structures`, and the ground under
//! it is left as the DEM has it (`terrain::ground_height`).
//!
//! Tunnels are not drawn: the ground over them is a heightfield and can't have a hole, so the road
//! goes through an open cutting there instead.

use crate::local;
use crate::mesh::{Kind, Mesh};
use crate::profile::{Profile, Structure};

/// The deck reaches this far past the carriageway's edge (a narrow footway, instead of the verge).
pub const DECK_OUT: f64 = 1.0;
/// Depth of the deck under the road.
pub const DECK_DEPTH: f64 = 1.2;
/// The parapet: height above the road and thickness.
pub const PARAPET_HEIGHT: f64 = 0.9;
pub const PARAPET_THICK: f64 = 0.3;
/// Piers stand about this far apart, none closer than `PIER_END_M` to an end.
pub const PIER_EVERY_M: f64 = 30.0;
const PIER_END_M: f64 = 10.0;
/// A pier is this wide either way, and only where the deck is this high over the ground.
pub const PIER_SIDE: f64 = 1.6;
const PIER_MIN_CLEAR: f64 = 2.0;
/// Piers sink this far into the ground.
const PIER_SINK: f64 = 1.0;

/// `bridge_###` meshes, one per bridge: deck, parapets and piers. `dem(e, n)` is the natural
/// ground, where the piers stand.
pub fn bridge_meshes(p: &Profile, h_ref: f64, dem: impl Fn(f64, f64) -> f64) -> Vec<Mesh> {
    let mut out = Vec::new();
    for (k, (a, b, _)) in p
        .structure_runs()
        .into_iter()
        .filter(|r| r.2 == Structure::Bridge)
        .enumerate()
    {
        if b <= a {
            continue;
        }
        let mut m = Mesh::new(format!("bridge_{k:03}"), Kind::Structure);
        // The cross-section, (offset left of the centreline, height above the road's edge), going
        // round from the left footway's edge over the left parapet, under the deck and back up over
        // the right parapet.
        let section = |hw: f64| {
            let (l, t) = (hw + DECK_OUT, hw + DECK_OUT + PARAPET_THICK);
            // Points are (offset left, height); seen along the road, left is on the left.
            [
                (l, 0.0),
                (l, PARAPET_HEIGHT),
                (t, PARAPET_HEIGHT),
                (t, -DECK_DEPTH),
                (-t, -DECK_DEPTH),
                (-t, PARAPET_HEIGHT),
                (-l, PARAPET_HEIGHT),
                (-l, 0.0),
            ]
        };
        let mut prev: Option<Vec<u32>> = None;
        for i in a..=b {
            let (le, ln) = p.left(i);
            let (e, n, h) = (p.east[i], p.north[i], p.height[i] - h_ref);
            let v = p.s[i] as f32 / 4.0;
            let mut u = 0.0f32;
            let mut last = (0.0, 0.0);
            let row: Vec<u32> = section(p.width[i] / 2.0)
                .iter()
                .enumerate()
                .map(|(j, &(off, dh))| {
                    if j > 0 {
                        u += ((off - last.0) as f32).hypot((dh - last.1) as f32) / 4.0;
                    }
                    last = (off, dh);
                    m.push_vertex(local(e + le * off, n + ln * off, h + dh), [u, v])
                })
                .collect();
            if let Some(r0) = prev {
                // The section goes round anticlockwise seen along the road: this winding faces out.
                for j in 0..row.len() - 1 {
                    m.push_quad(r0[j], row[j], row[j + 1], r0[j + 1]);
                }
            }
            prev = Some(row);
        }
        // Piers, evenly between the ends.
        let (s0, s1) = (p.s[a] + PIER_END_M, p.s[b] - PIER_END_M);
        if s1 > s0 {
            let count = ((s1 - s0) / PIER_EVERY_M).round().max(0.0) as usize + 1;
            for j in 0..count {
                let s = if count == 1 {
                    (s0 + s1) / 2.0
                } else {
                    s0 + (s1 - s0) * j as f64 / (count - 1) as f64
                };
                let i = p.index_at(s);
                let (e, n) = (p.east[i], p.north[i]);
                let top = p.height[i] - DECK_DEPTH;
                let ground = dem(e, n);
                if top - ground < PIER_MIN_CLEAR {
                    continue;
                }
                pier(&mut m, p, i, top - h_ref, ground - PIER_SINK - h_ref);
            }
        }
        m.compute_normals();
        out.push(m);
    }
    out
}

/// A square pier under station `i`, turned with the road, from `top` down to `bottom`.
fn pier(m: &mut Mesh, p: &Profile, i: usize, top: f64, bottom: f64) {
    let (te, tn) = p.tangent[i];
    let (le, ln) = p.left(i);
    let r = PIER_SIDE / 2.0;
    let corners =
        [(r, r), (r, -r), (-r, -r), (-r, r)].map(|(x, y)| (p.east[i] + te * x + le * y, p.north[i] + tn * x + ln * y));
    let h = (top - bottom) as f32 / 4.0;
    for k in 0..4 {
        let (c0, c1) = (corners[k], corners[(k + 1) % 4]);
        let a = m.push_vertex(local(c0.0, c0.1, bottom), [0.0, h]);
        let b = m.push_vertex(local(c1.0, c1.1, bottom), [0.4, h]);
        let c = m.push_vertex(local(c1.0, c1.1, top), [0.4, 0.0]);
        let d = m.push_vertex(local(c0.0, c0.1, top), [0.0, 0.0]);
        // The corners go clockwise seen from above: this winding faces out.
        m.push_quad(a, d, c, b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bridge_over_a_ravine_has_a_deck_and_piers_down_to_the_floor() {
        let dem = |e: f64, _: f64| if (250.0..350.0).contains(&e) { 60.0 } else { 100.0 };
        let pts = [(0.0, 0.0), (240.0, 0.0), (360.0, 0.0), (600.0, 0.0)];
        let mut p = Profile::build(&pts, &[6.0; 3], dem);
        p.level_structures(&[Structure::Ground, Structure::Bridge, Structure::Ground], dem);
        let meshes = bridge_meshes(&p, 100.0, dem);
        assert_eq!(meshes.len(), 1);
        let m = &meshes[0];
        assert_eq!((m.name.as_str(), m.kind), ("bridge_000", Kind::Structure));
        let lowest = m.positions.iter().map(|q| q[2]).fold(f32::MAX, f32::min);
        assert!((lowest - (60.0 - PIER_SINK - 100.0) as f32).abs() < 0.01, "{lowest}");
        let highest = m.positions.iter().map(|q| q[2]).fold(f32::MIN, f32::max);
        assert!((highest - PARAPET_HEIGHT as f32).abs() < 0.01, "{highest}");
        // The underside looks down; the outer faces look away from the road; the inner faces of
        // the parapets look at it.
        let (l, t) = ((3.0 + DECK_OUT) as f32, (3.0 + DECK_OUT + PARAPET_THICK) as f32);
        let mut seen = [0; 3];
        for tri in &m.triangles {
            let v = tri.map(|i| m.positions[i as usize]);
            let c = [0, 1, 2].map(|a| (v[0][a] + v[1][a] + v[2][a]) / 3.0);
            let (u, w) = (
                [0, 1, 2].map(|a| v[1][a] - v[0][a]),
                [0, 1, 2].map(|a| v[2][a] - v[0][a]),
            );
            let nrm = [
                u[1] * w[2] - u[2] * w[1],
                u[2] * w[0] - u[0] * w[2],
                u[0] * w[1] - u[1] * w[0],
            ];
            if (c[2] + DECK_DEPTH as f32).abs() < 0.01 {
                assert!(nrm[2] < 0.0, "underside at {c:?}");
                seen[0] += 1;
            } else if (c[1].abs() - t).abs() < 0.01 && c[2] > -1.0 {
                assert!(nrm[1] * c[1] > 0.0, "outer face at {c:?}");
                seen[1] += 1;
            } else if (c[1].abs() - l).abs() < 0.01 && c[2] > 0.0 {
                assert!(nrm[1] * c[1] < 0.0, "inner face at {c:?}");
                seen[2] += 1;
            }
        }
        assert!(seen.iter().all(|&k| k > 100), "{seen:?}");
        // Nothing of the deck reaches the carriageway: the parapets stand outside it.
        assert!(
            m.positions
                .iter()
                .filter(|q| q[2] > -0.01)
                .all(|q| q[1].abs() >= (3.0 + DECK_OUT - 0.01) as f32)
        );
    }

    #[test]
    fn a_road_without_bridges_has_none() {
        let p = Profile::build(&[(0.0, 0.0), (300.0, 0.0)], &[6.0], |_, _| 10.0);
        assert!(bridge_meshes(&p, 0.0, |_, _| 10.0).is_empty());
    }
}
