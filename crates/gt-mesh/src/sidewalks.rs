//! Footways along the stage where OpenStreetMap maps them (`sidewalk`), each a raised kerb at the
//! carriageway's edge and a paved strip on top, so a village street reads as one. OSM's `kerb`
//! nodes (at crossings) aren't used: a stage has no crossings to drive over.

use crate::local;
use crate::markings::GAP_PROBE_M;
use crate::mesh::{Kind, Mesh};
use crate::profile::{Profile, Structure};
use crate::road::VERGE;
use crate::terrain::SINK;

/// The kerb stands this high above the road's edge...
pub const KERB_HEIGHT: f64 = 0.12;
/// ...and the footway on it is this wide.
pub const FOOTWAY_WIDTH: f64 = 1.8;
/// Stretches shorter than this are left out.
const MIN_RUN_M: f64 = 15.0;

/// Which sides (left, right, for the stage's direction) have a footway at each station: the
/// segments' (`segment_sides`), less bridges (they have their own), junctions (`gap(e, n)` asked
/// just outside the edge, as for the edge lines) and stretches under `MIN_RUN_M`.
pub fn stations(p: &Profile, segment_sides: &[(bool, bool)], gap: impl Fn(f64, f64) -> bool) -> Vec<(bool, bool)> {
    let mut out: Vec<(bool, bool)> = (0..p.len())
        .map(|i| {
            let (l, r) = segment_sides[p.segment[i]];
            let (le, ln) = p.left(i);
            let open = |side: f64| {
                let probe = side * (p.width[i] / 2.0 + GAP_PROBE_M);
                p.structure[i] != Structure::Bridge && !gap(p.east[i] + le * probe, p.north[i] + ln * probe)
            };
            (l && open(1.0), r && open(-1.0))
        })
        .collect();
    for side in 0..2 {
        let get = |v: &(bool, bool)| if side == 0 { v.0 } else { v.1 };
        let mut i = 0;
        while i < out.len() {
            if !get(&out[i]) {
                i += 1;
                continue;
            }
            let start = i;
            while i < out.len() && get(&out[i]) {
                i += 1;
            }
            if p.s[i - 1] - p.s[start] < MIN_RUN_M {
                for v in &mut out[start..i] {
                    if side == 0 { v.0 = false } else { v.1 = false }
                }
            }
        }
    }
    out
}

/// `sidewalk_###` meshes, one per stretch and side: the kerb's face, the footway's top and its
/// outer face down below the verge. Solid concrete.
pub fn sidewalk_meshes(p: &Profile, h_ref: f64, sides: &[(bool, bool)]) -> Vec<Mesh> {
    let mut out = Vec::new();
    for side in [1.0, -1.0] {
        let on = |i: usize| if side > 0.0 { sides[i].0 } else { sides[i].1 };
        let mut i = 0;
        while i < p.len() {
            if !on(i) {
                i += 1;
                continue;
            }
            let mut m = Mesh::new(format!("sidewalk_{:03}", out.len()), Kind::Structure);
            let mut prev: Option<[u32; 4]> = None;
            while i < p.len() && on(i) {
                let (le, ln) = p.left(i);
                let hw = p.width[i] / 2.0;
                let (e, n, h) = (p.east[i], p.north[i], p.height[i] - h_ref);
                let v = (p.s[i] / 4.0) as f32;
                // Out from the edge: up the kerb, across the top, down past the verge's surface.
                let section = [
                    (hw, 0.0),
                    (hw, KERB_HEIGHT),
                    (hw + FOOTWAY_WIDTH, KERB_HEIGHT),
                    (hw + FOOTWAY_WIDTH, -SINK),
                ];
                let mut u = 0.0f32;
                let row = section.map(|(off, dh)| {
                    let at = m.push_vertex(local(e + le * side * off, n + ln * side * off, h + dh), [u, v]);
                    u += 0.25;
                    at
                });
                if let Some(r0) = prev {
                    for j in 0..3 {
                        // Seen along the road the section runs anticlockwise on the left, clockwise
                        // on the right: each winding faces out of the kerb.
                        if side > 0.0 {
                            m.push_quad(r0[j], row[j], row[j + 1], r0[j + 1]);
                        } else {
                            m.push_quad(r0[j], r0[j + 1], row[j + 1], row[j]);
                        }
                    }
                }
                prev = Some(row);
                i += 1;
            }
            if m.triangles.len() >= 2 {
                m.compute_normals();
                out.push(m);
            }
        }
    }
    out
}

/// Whether the verge's surface at its outer edge is below the footway's outer foot: the footway
/// must reach down into the ground, not hang over it.
const _: () = assert!(SINK > (SINK - 0.05) * (FOOTWAY_WIDTH / VERGE));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footways_follow_the_tags_break_at_junctions_and_face_out() {
        // 300 m east in three 100 m segments: footway left on the first two, right on the last.
        let pts = [(0.0, 0.0), (100.0, 0.0), (200.0, 0.0), (300.0, 0.0)];
        let p = Profile::build(&pts, &[6.0; 3], |_, _| 50.0);
        // A side road joins on the left at 50 m; a 10 m tagged stretch is too short.
        let sides = stations(&p, &[(true, false), (true, false), (false, true)], |e, n| {
            n > 0.0 && (e - 50.0).abs() < 3.0
        });
        assert!(!sides[50].0 && sides[30].0 && sides[150].0 && !sides[150].1 && sides[250].1);
        let meshes = sidewalk_meshes(&p, 50.0, &sides);
        // Left: 0-47 and 53-200; right: 200-300.
        assert_eq!(
            meshes.len(),
            3,
            "{:?}",
            meshes.iter().map(|m| &m.name).collect::<Vec<_>>()
        );
        for m in &meshes {
            assert_eq!(m.kind, Kind::Structure);
            let top = m.positions.iter().map(|q| q[2]).fold(f32::MIN, f32::max);
            assert!((top - KERB_HEIGHT as f32).abs() < 1e-4);
            for t in &m.triangles {
                let v = t.map(|i| m.positions[i as usize]);
                let c = [0, 1, 2].map(|a| (v[0][a] + v[1][a] + v[2][a]) / 3.0);
                let (a, b) = (
                    [0, 1, 2].map(|k| v[1][k] - v[0][k]),
                    [0, 1, 2].map(|k| v[2][k] - v[0][k]),
                );
                let nrm = [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ];
                let out = c[1].signum();
                if (c[2] - KERB_HEIGHT as f32).abs() < 1e-4 {
                    assert!(nrm[2] > 0.0, "top looks up at {c:?}");
                } else if (c[1].abs() - 3.0).abs() < 1e-3 {
                    assert!(nrm[1] * out < 0.0, "kerb looks at the road at {c:?}");
                } else {
                    assert!(nrm[1] * out > 0.0, "outer face looks away at {c:?}");
                }
            }
        }
        let short = stations(&p, &[(false, false), (false, false), (true, true)], |_, _| false);
        assert!(short[250].0);
        let tiny = Profile::build(&[(0.0, 0.0), (10.0, 0.0)], &[6.0], |_, _| 0.0);
        assert!(
            stations(&tiny, &[(true, true)], |_, _| false)
                .iter()
                .all(|s| !s.0 && !s.1)
        );
    }
}
