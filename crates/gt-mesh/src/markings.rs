//! Painted lines on sealed roads: an edge line either side and a centre line, dashed where a
//! driver may overtake and solid where they may not.
//!
//! What OpenStreetMap says comes first (`lane_markings`, `overtaking`); where it says nothing, the
//! road's width and bends decide, as they do on the roads themselves: a lane too narrow for two cars
//! has no centre line, a narrower one no lines at all, and the centre line is solid through tight
//! bends, where a driver can't see far enough ahead to overtake.

use crate::local;
use crate::mesh::{Kind, Mesh};
use crate::profile::Profile;
use crate::road::CHUNK_M;

/// What a stretch of road's tags say about its lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    /// `lane_markings=yes` or `no`; `None` when untagged.
    pub painted: Option<bool>,
    /// `overtaking=no`: the centre line is solid.
    pub no_overtaking: bool,
}

/// The centre line at one station.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Centre {
    None,
    Dashed,
    Solid,
}

/// Roads narrower than this have no lines when their tags say nothing.
pub const MIN_PAINTED_WIDTH_M: f64 = 4.0;
/// Roads narrower than this have edge lines only: one lane, or two too tight to split.
pub const MIN_CENTRE_WIDTH_M: f64 = 5.0;
/// A bend tighter than this radius makes the centre line solid...
pub const BLIND_RADIUS_M: f64 = 150.0;
/// ...this far either side of it.
pub const BLIND_REACH_M: f64 = 60.0;
/// Dash and period of a dashed centre line: 4 m of paint every 12 m.
pub const DASH_M: f64 = 4.0;
pub const PERIOD_M: f64 = 12.0;
/// Line widths, and how far the edge line's middle sits in from the road's edge.
pub const EDGE_WIDTH_M: f64 = 0.12;
pub const CENTRE_WIDTH_M: f64 = 0.10;
pub const EDGE_INSET_M: f64 = 0.25;
/// Where a joining road is looked for: this far out from the road's edge.
pub const GAP_PROBE_M: f64 = 1.5;
/// The paint stands this far above the asphalt, so the two don't fight over which is seen.
pub const LIFT_M: f64 = 0.015;

/// The lines at each station: whether it has edge lines, and its centre line.
pub fn plan(p: &Profile, segment_marks: &[Marks]) -> Vec<(bool, Centre)> {
    let n = p.len();
    let blind_steps = (BLIND_REACH_M / crate::profile::STEP).round() as usize;
    let tight: Vec<bool> = p.curvature.iter().map(|k| k.abs() * BLIND_RADIUS_M > 1.0).collect();
    (0..n)
        .map(|i| {
            let marks = segment_marks.get(p.segment[i]).copied().unwrap_or_default();
            let painted = p.surface[i].is_sealed() && marks.painted.unwrap_or(p.width[i] >= MIN_PAINTED_WIDTH_M);
            if !painted {
                return (false, Centre::None);
            }
            if p.width[i] < MIN_CENTRE_WIDTH_M && marks.painted != Some(true) {
                return (true, Centre::None);
            }
            let (a, b) = (i.saturating_sub(blind_steps), (i + blind_steps).min(n - 1));
            let blind = tight[a..=b].iter().any(|&t| t);
            let centre = if marks.no_overtaking || blind {
                Centre::Solid
            } else {
                Centre::Dashed
            };
            (true, centre)
        })
        .collect()
}

/// `marking_###` meshes, one per `CHUNK_M` of road: seen, not solid, casting no shadow. Empty
/// chunks are left out. An edge line breaks where `gap(east, north)` says another road joins.
pub fn marking_meshes(p: &Profile, h_ref: f64, segment_marks: &[Marks], gap: impl Fn(f64, f64) -> bool) -> Vec<Mesh> {
    let lines = plan(p, segment_marks);
    let n = p.len();
    let per_chunk = (CHUNK_M / crate::profile::STEP) as usize;
    let mut out = Vec::new();
    let mut start = 0;
    let mut k = 0;
    while start + 1 < n {
        let end = (start + per_chunk).min(n - 1);
        let mut m = Mesh::new(format!("marking_{k:03}"), Kind::Marking);
        m.cast_shadows = false;
        for i in start..end {
            let j = i + 1;
            let (edges, centre) = lines[i];
            let hw = p.width[i] / 2.0;
            if edges {
                let (le, ln) = p.left(i);
                for side in [1.0, -1.0] {
                    // Asked just outside the edge: a road joining on the other side, drawn from
                    // the centreline, doesn't break this one.
                    let probe = side * (hw + GAP_PROBE_M);
                    if !gap(p.east[i] + le * probe, p.north[i] + ln * probe) {
                        strip(&mut m, p, h_ref, i, j, side * (hw - EDGE_INSET_M), EDGE_WIDTH_M);
                    }
                }
            }
            let dash = (p.s[i] % PERIOD_M) < DASH_M;
            if centre == Centre::Solid || (centre == Centre::Dashed && dash) {
                strip(&mut m, p, h_ref, i, j, 0.0, CENTRE_WIDTH_M);
            }
        }
        if !m.triangles.is_empty() {
            m.compute_normals();
            out.push(m);
        }
        start = end;
        k += 1;
    }
    out
}

/// A quad of paint `width` wide, its middle `off` metres left of the centreline, from station `i`
/// to station `j`, on the road's crowned surface.
fn strip(m: &mut Mesh, p: &Profile, h_ref: f64, i: usize, j: usize, off: f64, width: f64) {
    let at = |k: usize, o: f64| {
        let (le, ln) = p.left(k);
        let hw = p.width[k] / 2.0;
        let o = o.clamp(-hw, hw);
        let crown = p.crown_height(k) * (1.0 - o.abs() / hw.max(0.01));
        local(
            p.east[k] + le * o,
            p.north[k] + ln * o,
            p.height[k] - h_ref + crown + LIFT_M,
        )
    };
    let (l, r) = (off + width / 2.0, off - width / 2.0);
    let (vi, vj) = (p.s[i] as f32, p.s[j] as f32);
    let a = m.push_vertex(at(i, l), [0.0, vi]);
    let b = m.push_vertex(at(i, r), [1.0, vi]);
    let c = m.push_vertex(at(j, r), [1.0, vj]);
    let d = m.push_vertex(at(j, l), [0.0, vj]);
    // Counter-clockwise from above: left -> right -> next right -> next left.
    m.push_quad(a, b, c, d);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::Surface;

    /// 300 m straight, a 40 m-radius hairpin, 300 m back.
    fn bend(width: f64) -> Profile {
        let mut pts = vec![(0.0, 0.0)];
        for k in 0..=180 {
            let a = (k as f64).to_radians();
            pts.push((300.0 + 40.0 * a.sin(), 40.0 - 40.0 * a.cos()));
        }
        pts.push((0.0, 80.0));
        let w = vec![width; pts.len() - 1];
        Profile::build(&pts, &w, |_, _| 100.0)
    }

    #[test]
    fn a_wide_road_has_edges_and_a_centre_dashed_on_the_straight_and_solid_in_the_bend() {
        let p = bend(6.5);
        let lines = plan(&p, &[]);
        assert_eq!(lines[p.index_at(100.0)], (true, Centre::Dashed));
        let apex = p.index_at(300.0 + 40.0 * std::f64::consts::FRAC_PI_2);
        assert_eq!(lines[apex], (true, Centre::Solid));
        // The solid line starts before the bend does.
        assert_eq!(lines[p.index_at(300.0 - BLIND_REACH_M / 2.0)].1, Centre::Solid);
    }

    #[test]
    fn narrow_roads_lose_the_centre_then_all_their_lines() {
        assert_eq!(plan(&bend(4.5), &[])[100], (true, Centre::None));
        assert_eq!(plan(&bend(3.5), &[])[100], (false, Centre::None));
    }

    #[test]
    fn the_tags_win_and_unsealed_roads_are_never_painted() {
        let no = Marks {
            painted: Some(false),
            no_overtaking: false,
        };
        assert_eq!(plan(&bend(7.0), &vec![no; 200])[100], (false, Centre::None));
        let solid = Marks {
            painted: None,
            no_overtaking: true,
        };
        assert_eq!(plan(&bend(7.0), &vec![solid; 200])[100], (true, Centre::Solid));
        let mut p = bend(7.0);
        p.set_surfaces(&[Surface::Gravel; 200]);
        assert!(plan(&p, &[]).iter().all(|l| *l == (false, Centre::None)));
    }

    #[test]
    fn the_paint_lies_just_above_the_road_facing_up_and_the_dashes_leave_gaps() {
        let p = bend(6.5);
        let meshes = marking_meshes(&p, 100.0, &[], |_, _| false);
        assert!(!meshes.is_empty());
        for m in &meshes {
            assert_eq!(m.kind, Kind::Marking);
            assert!(m.normals.iter().all(|n| n[2] > 0.9), "{} faces down", m.name);
            assert!(m.positions.iter().all(|v| v[2] > 0.0 && v[2] < 0.2));
        }
        // On the first straight 100 m: two edges every metre, a centre a third of the time.
        let quads = meshes[0].triangles.len() / 2;
        assert!((2 * 200 + 50..2 * 200 + 90).contains(&quads), "{quads} quads");
    }

    #[test]
    fn the_edge_line_breaks_where_a_road_joins() {
        let p = bend(6.5);
        // A road joining from the left (north) 50 m in, 5 m wide.
        let joins = |e: f64, n: f64| (e - 50.0).abs() < 2.5 && n > 3.0;
        let all = marking_meshes(&p, 100.0, &[], |_, _| false)[0].triangles.len();
        let cut = marking_meshes(&p, 100.0, &[], joins)[0].triangles.len();
        assert_eq!(all - cut, 2 * 5, "five metres of one edge line, two triangles a metre");
    }
}
