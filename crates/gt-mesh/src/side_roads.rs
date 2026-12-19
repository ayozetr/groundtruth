//! Side roads: the first metres of every road that meets the stage, so a junction looks like one
//! instead of the road ending at the verge. Drivable, but not part of the track.

use crate::local;
use crate::mesh::{Kind, Mesh};
use crate::profile::Profile;
use crate::road::{ROAD_REPEAT_M, VERGE};
use crate::surface::Surface;
use crate::terrain::StationIndex;

/// How far a side road is built from the stage's centreline.
pub const STUB_M: f64 = 40.0;
/// Its points are this far apart.
const STEP_M: f64 = 2.0;
/// Junctions this close to either end are left out: the grid, the end walls and the run-off are
/// there.
const END_CLEAR_M: f64 = 30.0;
/// Past the verge, the side road eases from the stage's height down to the ground over this.
const EASE_M: f64 = 15.0;
/// Above the ground it lies on, so the terrain's grid never pokes through it.
const LIFT_M: f64 = 0.2;

/// An OSM road as a line (east, north), with its width and surface.
pub type RoadLine = (Vec<(f64, f64)>, f64, Surface);

/// A road meeting the stage: its line from the junction (on the stage's centreline) outwards, as
/// OSM draws it, its width and its surface.
#[derive(Debug, Clone)]
pub struct SideRoad {
    pub line: Vec<(f64, f64)>,
    pub width: f64,
    pub surface: Surface,
    /// Which of the ways given to [`find`] it is part of.
    pub source: usize,
}

/// The side roads leaving the stage at its junctions. `ways` are OSM's roads as lines (east,
/// north), each with its width and surface. A way's node on the stage's centreline is a junction;
/// from it the way is followed each way, and kept where it leaves the stage (the stage's own road
/// carries on along the centreline and is left out).
pub fn find(p: &Profile, ways: &[RoadLine]) -> Vec<SideRoad> {
    let idx = StationIndex::new(p);
    let len = p.length();
    let on_stage = |q: (f64, f64), slack: f64| {
        idx.nearest(q.0, q.1, 20.0)
            .is_some_and(|(i, d)| d < p.width[i] / 2.0 + slack)
    };
    let mut out = Vec::new();
    for (source, (line, width, surface)) in ways.iter().enumerate() {
        for (k, &q) in line.iter().enumerate() {
            let Some((i, d)) = idx.nearest(q.0, q.1, 2.0) else {
                continue;
            };
            if d > 1.5 || p.s[i] < END_CLEAR_M || p.s[i] > len - END_CLEAR_M {
                continue;
            }
            for dir in [-1isize, 1] {
                let mut stub = vec![q];
                let mut along = 0.0;
                let mut j = k as isize + dir;
                while (0..line.len() as isize).contains(&j) && along < STUB_M + 10.0 {
                    let next = line[j as usize];
                    let last = *stub.last().expect("not empty");
                    along += (next.0 - last.0).hypot(next.1 - last.1);
                    stub.push(next);
                    j += dir;
                }
                // The stage itself: a few metres along, it is still on the road.
                if stub.len() < 2 || on_stage(point_at(&stub, 8.0), 1.0) {
                    continue;
                }
                out.push(SideRoad {
                    line: stub,
                    width: *width,
                    surface: *surface,
                    source,
                });
            }
        }
    }
    out
}

/// The point `d` metres along `line` (its end if shorter).
pub fn point_at(line: &[(f64, f64)], d: f64) -> (f64, f64) {
    let mut left = d;
    for w in line.windows(2) {
        let l = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        if left <= l && l > 0.0 {
            let t = left / l;
            return (w[0].0 + t * (w[1].0 - w[0].0), w[0].1 + t * (w[1].1 - w[0].1));
        }
        left -= l;
    }
    *line.last().expect("not empty")
}

/// `side_###` meshes: each side road from just inside the stage's edge out to `STUB_M`, level with
/// the stage across the verge, then easing down onto the ground. `ground(e, n)` is the ground as
/// built (absolute).
pub fn meshes(p: &Profile, roads: &[SideRoad], h_ref: f64, ground: impl Fn(f64, f64) -> f64) -> Vec<Mesh> {
    let idx = StationIndex::new(p);
    let mut out = Vec::new();
    for r in roads {
        // Points every STEP_M along it, from where it reaches the stage's edge.
        let total: f64 = r
            .line
            .windows(2)
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .sum();
        // Where it reaches the stage's edge (a little inside, so no gap shows), found finely; then
        // every STEP_M from there.
        let inside = |q: (f64, f64)| {
            idx.nearest(q.0, q.1, STUB_M + 20.0)
                .is_some_and(|(i, dist)| dist < p.width[i] / 2.0 - 0.3)
        };
        let mut start = 0.0;
        while start < total.min(STUB_M) && inside(point_at(&r.line, start)) {
            start += 0.1;
        }
        let mut pts = Vec::new();
        let mut d = start;
        let end = total.min(STUB_M);
        while d < end + STEP_M - 1e-9 {
            // The last step lands on the end exactly.
            let q = point_at(&r.line, d.min(end));
            pts.push((q, idx.nearest(q.0, q.1, STUB_M + 20.0)));
            if d >= end {
                break;
            }
            d = (d + STEP_M).min(end);
        }
        if pts.len() < 2 {
            continue;
        }
        let mut m = Mesh::new(format!("side_{:03}", out.len()), Kind::SideRoad);
        m.surface = r.surface;
        let half = r.width / 2.0;
        let mut prev: Option<[u32; 2]> = None;
        let mut along = 0.0;
        for k in 0..pts.len() {
            let ((e, n), near) = pts[k];
            if k > 0 {
                along += (e - pts[k - 1].0.0).hypot(n - pts[k - 1].0.1);
            }
            // Across the side road: perpendicular to its direction here.
            let (a, b) = (pts[k.saturating_sub(1)].0, pts[(k + 1).min(pts.len() - 1)].0);
            let l = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
            let (le, ln) = (-(b.1 - a.1) / l, (b.0 - a.0) / l);
            let height = |x: f64, y: f64| {
                let floor = ground(x, y) + LIFT_M;
                let Some((i, dist)) = near else { return floor };
                // Level with the stage's edge across its verge, then down to the ground.
                let past = (dist - p.width[i] / 2.0 - VERGE).max(0.0);
                let t = (past / EASE_M).min(1.0);
                let stage = p.height[i] + 0.02;
                (stage * (1.0 - t) + floor * t).max(floor.min(stage))
            };
            let v = (along / ROAD_REPEAT_M) as f32;
            let row = [
                m.push_vertex(
                    local(
                        e + le * half,
                        n + ln * half,
                        height(e + le * half, n + ln * half) - h_ref,
                    ),
                    [0.0, v],
                ),
                m.push_vertex(
                    local(
                        e - le * half,
                        n - ln * half,
                        height(e - le * half, n - ln * half) - h_ref,
                    ),
                    [1.0, v],
                ),
            ];
            if let Some(r0) = prev {
                // Left is +left offset: left, right, next right, next left is counter-clockwise from above.
                m.push_quad(r0[0], r0[1], row[1], row[0]);
            }
            prev = Some(row);
        }
        m.compute_normals();
        out.push(m);
    }
    out
}

/// Distances along the stage of each side road's junction, for what must leave them clear
/// (guardrails).
pub fn junctions(p: &Profile, roads: &[SideRoad]) -> Vec<f64> {
    let idx = StationIndex::new(p);
    roads
        .iter()
        .filter_map(|r| idx.nearest(r.line[0].0, r.line[0].1, 5.0).map(|(i, _)| p.s[i]))
        .collect()
}

/// Whether a building's outline (east, north) stands on a side road: a corner on it, or the road
/// running through it.
pub fn crosses(roads: &[SideRoad], ring: &[(f64, f64)]) -> bool {
    if ring.iter().any(|&(e, n)| on_any(roads, e, n, 0.5)) {
        return true;
    }
    let inside = |e: f64, n: f64| {
        let mut c = false;
        for k in 0..ring.len() {
            let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
            if (a.1 > n) != (b.1 > n) && e < a.0 + (n - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                c = !c;
            }
        }
        c
    };
    roads.iter().any(|r| {
        let total: f64 = r
            .line
            .windows(2)
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .sum();
        let mut d = 0.0;
        while d <= total.min(STUB_M) {
            let (e, n) = point_at(&r.line, d);
            if inside(e, n) {
                return true;
            }
            d += 1.0;
        }
        false
    })
}

/// Whether `(e, n)` stands on a side road, with `clear` metres to spare (trees keep off them).
pub fn on_any(roads: &[SideRoad], e: f64, n: f64, clear: f64) -> bool {
    roads.iter().any(|r| {
        let mut along = 0.0;
        r.line.windows(2).any(|w| {
            if along > STUB_M {
                return false;
            }
            let (a, b) = (w[0], w[1]);
            let l2 = (b.0 - a.0).powi(2) + (b.1 - a.1).powi(2);
            along += l2.sqrt();
            let t = if l2 > 0.0 {
                (((e - a.0) * (b.0 - a.0) + (n - a.1) * (b.1 - a.1)) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (x, y) = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
            (e - x).hypot(n - y) < r.width / 2.0 + clear
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A straight stage running east along y = 0, 400 m long, 6 m wide, on flat ground at 100 m.
    fn stage() -> Profile {
        Profile::build(&[(0.0, 0.0), (400.0, 0.0)], &[6.0], |_, _| 100.0)
    }

    #[test]
    fn a_crossing_road_gives_a_side_road_each_way_and_the_stage_none() {
        let p = stage();
        let ways = vec![
            // The stage's own road, drawn in OSM through the junction.
            (vec![(0.0, 0.0), (200.0, 0.0), (400.0, 0.0)], 6.0, Surface::Asphalt),
            // A road crossing it at 200 m, north to south.
            (
                vec![(200.0, 100.0), (200.0, 0.0), (200.0, -100.0)],
                5.0,
                Surface::Gravel,
            ),
        ];
        let roads = find(&p, &ways);
        assert_eq!(roads.len(), 2, "{roads:?}");
        assert!(roads.iter().all(|r| r.surface == Surface::Gravel && r.width == 5.0));
        let ends: Vec<f64> = roads.iter().map(|r| r.line.last().unwrap().1).collect();
        assert!(ends.iter().any(|y| *y > 0.0) && ends.iter().any(|y| *y < 0.0));
        let j = junctions(&p, &roads);
        assert!(j.iter().all(|s| (s - 200.0).abs() < 1.5), "{j:?}");
    }

    #[test]
    fn junctions_near_the_ends_are_left_out() {
        let p = stage();
        let ways = vec![(vec![(10.0, 50.0), (10.0, 0.0)], 5.0, Surface::Asphalt)];
        assert!(find(&p, &ways).is_empty());
    }

    #[test]
    fn a_side_road_starts_at_the_edge_and_meets_the_ground() {
        let p = stage();
        let road = SideRoad {
            line: vec![(200.0, 0.0), (200.0, 100.0)],
            width: 5.0,
            surface: Surface::Asphalt,
            source: 0,
        };
        let ground = |_: f64, _: f64| 95.0;
        let m = &meshes(&p, std::slice::from_ref(&road), 100.0, ground)[0];
        assert_eq!(m.kind, Kind::SideRoad);
        let ys: Vec<f32> = m.positions.iter().map(|q| q[1]).collect();
        let zs: Vec<f32> = m.positions.iter().map(|q| q[2]).collect();
        // It starts just inside the stage's 3 m half width and reaches out to 40 m.
        let (y0, y1) = (
            ys.iter().cloned().fold(f32::MAX, f32::min),
            ys.iter().cloned().fold(f32::MIN, f32::max),
        );
        assert!((2.0..3.0).contains(&y0), "{y0}");
        assert!((y1 - 40.0).abs() < 0.1, "{y1}");
        // Level with the stage near it, on the ground (5 m lower) at the far end.
        assert!((zs[0] - 0.02).abs() < 0.01, "{}", zs[0]);
        assert!(
            (zs.last().unwrap() - (-5.0 + LIFT_M as f32)).abs() < 0.01,
            "{}",
            zs.last().unwrap()
        );
        // Faces up.
        assert!(m.normals.iter().all(|nn| nn[2] > 0.9));
    }

    #[test]
    fn buildings_on_a_side_road_are_found() {
        let road = SideRoad {
            line: vec![(0.0, 0.0), (0.0, 30.0)],
            width: 4.0,
            surface: Surface::Asphalt,
            source: 0,
        };
        let roads = std::slice::from_ref(&road);
        // The road runs through it, no corner on it.
        let across = [(-10.0, 10.0), (10.0, 10.0), (10.0, 15.0), (-10.0, 15.0)];
        assert!(crosses(roads, &across));
        let beside = [(5.0, 10.0), (12.0, 10.0), (12.0, 15.0), (5.0, 15.0)];
        assert!(!crosses(roads, &beside));
    }

    #[test]
    fn trees_keep_off_side_roads() {
        let road = SideRoad {
            line: vec![(0.0, 0.0), (0.0, 30.0)],
            width: 4.0,
            surface: Surface::Asphalt,
            source: 0,
        };
        assert!(on_any(std::slice::from_ref(&road), 1.0, 10.0, 1.5));
        assert!(!on_any(std::slice::from_ref(&road), 10.0, 10.0, 1.5));
    }
}
