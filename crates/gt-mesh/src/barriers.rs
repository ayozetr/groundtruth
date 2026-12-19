//! Roadside barriers: guardrails where the ground drops away beside the road, and walls and road
//! barriers drawn on the map. All are solid.
//!
//! No map we read has the guardrails (none are mapped along the test stages), so they follow the
//! ground: a road with a drop beside it has a rail on that side, as mountain roads do.

use crate::local;
use crate::mesh::{Kind, Mesh};
use crate::profile::Profile;
use crate::props::{self, Prop, PropKind};
use crate::road::VERGE;
use crate::terrain::StationIndex;
use std::collections::BTreeMap;

/// A guardrail's height above the road, and how far outside the carriageway's edge it stands.
pub const RAIL_HEIGHT: f64 = 0.85;
const RAIL_OUT: f64 = 0.6;
/// The drop is measured this far beyond the edge, and counts from this depth.
const PROBE_OUT: f64 = 8.0;
const DROP_M: f64 = 2.5;
/// Rails shorter than this are left out; gaps shorter than this are filled.
const MIN_RUN_M: f64 = 24.0;
const JOIN_M: f64 = 16.0;
/// Rails stop this far either side of a gate, whose posts stand just outside the edge.
const GATE_CLEAR_M: f64 = 6.0;
/// Walls from the map: height, thickness, longest piece between corners.
const WALL_HEIGHT: f64 = 1.2;
const WALL_THICK: f64 = 0.5;
const WALL_STEP_M: f64 = 4.0;
/// Props (a game's own guardrail and wall models) are sections of about this length.
const PROP_STEP_M: f64 = 4.0;
/// Walls are grouped into meshes by squares of this side.
const CELL_M: f64 = 250.0;

/// Stretches of road (distances along it) with a drop on one side: `side` 1 is left, -1 right.
/// `dem(e, n)` is the natural ground, before the road's cuttings and embankments.
pub fn drop_runs(p: &Profile, dem: impl Fn(f64, f64) -> f64, side: f64) -> Vec<(f64, f64)> {
    let mut runs: Vec<(f64, f64)> = Vec::new();
    for i in 0..p.len() {
        let (le, ln) = p.left(i);
        let off = side * (p.width[i] / 2.0 + PROBE_OUT);
        let ground = dem(p.east[i] + le * off, p.north[i] + ln * off);
        // A bridge has its parapets instead.
        if p.height[i] - ground < DROP_M || p.structure[i] == crate::profile::Structure::Bridge {
            continue;
        }
        match runs.last_mut() {
            Some(r) if p.s[i] - r.1 < JOIN_M => r.1 = p.s[i],
            _ => runs.push((p.s[i], p.s[i])),
        }
    }
    runs.retain(|r| r.1 - r.0 >= MIN_RUN_M);
    runs
}

/// `runs` less `GATE_CLEAR_M` either side of each of `gates`.
fn clear_of(runs: Vec<(f64, f64)>, gates: &[f64]) -> Vec<(f64, f64)> {
    let mut out = runs;
    for &g in gates {
        let (a, b) = (g - GATE_CLEAR_M, g + GATE_CLEAR_M);
        out = out
            .into_iter()
            .flat_map(|(s0, s1)| {
                if s1 < a || s0 > b {
                    vec![(s0, s1)]
                } else {
                    [(s0, a), (b, s1)].into_iter().filter(|(x, y)| y - x >= 4.0).collect()
                }
            })
            .collect();
    }
    out
}

/// Guardrails (`barrier_rail_###`, style 0) where the ground drops beside the road, clear of the
/// gates at the distances in `gates`.
pub fn guardrails(p: &Profile, h_ref: f64, dem: impl Fn(f64, f64) -> f64, gates: &[f64]) -> Vec<Mesh> {
    rail_lines(p, h_ref, dem, gates)
        .into_iter()
        .enumerate()
        .map(|(k, (line, inward))| {
            let mut m = Mesh::new(format!("barrier_rail_{k:03}"), Kind::Barrier);
            fence(&mut m, &line, -0.15, RAIL_HEIGHT, inward);
            m.style = 0;
            m
        })
        .collect()
}

/// The same guardrails as sections a game can draw with its own model.
pub fn guardrail_props(p: &Profile, h_ref: f64, dem: impl Fn(f64, f64) -> f64, gates: &[f64]) -> Vec<Prop> {
    rail_lines(p, h_ref, dem, gates)
        .iter()
        .flat_map(|(line, _)| props::along(line, PROP_STEP_M, PropKind::Guardrail))
        .collect()
}

/// A line of points: east, north, base height.
type Line = Vec<(f64, f64, f64)>;

/// Each guardrail's line (east, north, road height) and the way it faces the road.
fn rail_lines(p: &Profile, h_ref: f64, dem: impl Fn(f64, f64) -> f64, gates: &[f64]) -> Vec<(Line, [f32; 3])> {
    let mut out = Vec::new();
    for side in [1.0, -1.0] {
        for (s0, s1) in clear_of(drop_runs(p, &dem, side), gates) {
            let stations: Vec<usize> = (0..p.len()).filter(|&i| p.s[i] >= s0 && p.s[i] <= s1).collect();
            if stations.len() < 2 {
                continue;
            }
            let line: Vec<(f64, f64, f64)> = stations
                .iter()
                .map(|&i| {
                    let (le, ln) = p.left(i);
                    let off = side * (p.width[i] / 2.0 + RAIL_OUT);
                    (p.east[i] + le * off, p.north[i] + ln * off, p.height[i] - h_ref)
                })
                .collect();
            // Seen from the road: the toward-road side is -side times left.
            let i = stations[stations.len() / 2];
            let (le, ln) = p.left(i);
            out.push((line, [(-side * le) as f32, (-side * ln) as f32, 0.0]));
        }
    }
    out
}

/// A thin upright band along `line` (east, north, base height), from `base` to `top` above it,
/// with a face each way (separate vertices, so each lights correctly). `toward` is the side the
/// front face looks to. U runs along the line in 2 m tiles, V up.
fn fence(m: &mut Mesh, line: &[(f64, f64, f64)], base: f64, top: f64, toward: [f32; 3]) {
    let mut along = 0.0;
    let mut us = vec![0.0f32];
    for w in line.windows(2) {
        along += (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        us.push((along / 2.0) as f32);
    }
    for face in [1.0f32, -1.0] {
        let normal = toward.map(|c| c * face);
        let first = m.positions.len() as u32;
        for (k, &(e, n, h)) in line.iter().enumerate() {
            m.push_vertex(local(e, n, h + base), [us[k], 0.0]);
            m.push_vertex(local(e, n, h + top), [us[k], 1.0]);
        }
        for k in 0..line.len() as u32 - 1 {
            let (b0, t0, b1, t1) = (first + 2 * k, first + 2 * k + 1, first + 2 * k + 2, first + 2 * k + 3);
            push_facing(m, [b0, b1, t1, t0], normal);
        }
        for _ in 0..2 * line.len() {
            m.normals.pop();
        }
        m.normals.extend(std::iter::repeat_n(normal, 2 * line.len()));
    }
}

/// A quad wound so its front faces `normal`.
fn push_facing(m: &mut Mesh, q: [u32; 4], normal: [f32; 3]) {
    let p = |i: u32| m.positions[i as usize];
    let (a, b, d) = (p(q[0]), p(q[1]), p(q[3]));
    let (e1, e2) = (
        [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
        [d[0] - a[0], d[1] - a[1], d[2] - a[2]],
    );
    let cross = [
        e1[1] * e2[2] - e1[2] * e2[1],
        e1[2] * e2[0] - e1[0] * e2[2],
        e1[0] * e2[1] - e1[1] * e2[0],
    ];
    let dot: f32 = (0..3).map(|k| cross[k] * normal[k]).sum();
    if dot >= 0.0 {
        m.push_quad(q[0], q[1], q[2], q[3]);
    } else {
        m.push_quad(q[0], q[3], q[2], q[1]);
    }
}

/// What a barrier from the map is drawn as. Its mesh's style is the number: 0 a rail, 1 a stone
/// wall, 2 a wire fence, 3 a wooden fence, 4 a hedge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MapKind {
    Rail = 0,
    Wall = 1,
    WireFence = 2,
    WoodFence = 3,
    Hedge = 4,
}

impl MapKind {
    fn name(self) -> &'static str {
        match self {
            MapKind::Rail => "barrier_map_rail",
            MapKind::Wall => "barrier_wall",
            MapKind::WireFence => "barrier_fence",
            MapKind::WoodFence => "barrier_wood_fence",
            MapKind::Hedge => "barrier_hedge",
        }
    }

    fn prop(self) -> PropKind {
        match self {
            MapKind::Rail => PropKind::Guardrail,
            MapKind::Wall => PropKind::StoneWall,
            MapKind::WireFence => PropKind::WireFence,
            MapKind::WoodFence => PropKind::WoodFence,
            MapKind::Hedge => PropKind::Hedge,
        }
    }
}

/// Fences: height above the ground. Hedges: height and thickness.
pub const WIRE_FENCE_HEIGHT: f64 = 1.4;
pub const WOOD_FENCE_HEIGHT: f64 = 1.2;
pub const HEDGE_HEIGHT: f64 = 1.5;
const HEDGE_THICK: f64 = 0.8;

/// A barrier from the map: its line (east, north) and what it is.
#[derive(Debug, Clone)]
pub struct MapBarrier {
    pub line: Vec<(f64, f64)>,
    pub kind: MapKind,
}

/// Map barriers within `reach` of the road, cut back wherever they would stand on the road or its
/// verges, grouped by square and kind (`barrier_wall_###`, `barrier_fence_###`...; the style is
/// the kind). Walls and hedges are solid blocks, rails and fences a sheet with a face each side.
/// `ground(e, n)` is the ground as built (absolute height).
pub fn map_barriers(
    p: &Profile,
    barriers: &[MapBarrier],
    h_ref: f64,
    ground: impl Fn(f64, f64) -> f64,
    reach: f64,
) -> Vec<Mesh> {
    let pieces = map_pieces(p, barriers, reach);
    // Grouped by square and kind, so a mesh stays local and of one material.
    let mut groups: BTreeMap<(i64, i64, MapKind), Mesh> = BTreeMap::new();
    for (line, kind) in pieces {
        let key = (
            (line[0].0 / CELL_M).floor() as i64,
            (line[0].1 / CELL_M).floor() as i64,
            kind,
        );
        let m = groups.entry(key).or_insert_with(|| {
            let mut m = Mesh::new("", Kind::Barrier);
            m.style = kind as u8;
            m
        });
        let based: Vec<(f64, f64, f64)> = line.iter().map(|&(e, n)| (e, n, ground(e, n) - h_ref)).collect();
        let (e0, n0) = line[0];
        let (e1, n1) = line[line.len() - 1];
        let l = (e1 - e0).hypot(n1 - n0).max(1e-9);
        let toward = [(-(n1 - n0) / l) as f32, ((e1 - e0) / l) as f32, 0.0];
        match kind {
            MapKind::Rail => fence(m, &based, -0.15, RAIL_HEIGHT, toward),
            MapKind::WireFence => fence(m, &based, -0.1, WIRE_FENCE_HEIGHT, toward),
            MapKind::WoodFence => fence(m, &based, -0.1, WOOD_FENCE_HEIGHT, toward),
            MapKind::Wall => wall(m, &based, WALL_HEIGHT, WALL_THICK),
            MapKind::Hedge => wall(m, &based, HEDGE_HEIGHT, HEDGE_THICK),
        }
    }
    let mut counts: BTreeMap<MapKind, usize> = BTreeMap::new();
    let mut out = Vec::new();
    for ((_, _, kind), mut m) in groups {
        let k = counts.entry(kind).or_insert(0);
        m.name = format!("{}_{:03}", kind.name(), k);
        *k += 1;
        out.push(m);
    }
    out
}

/// The same map walls and barriers as sections a game can draw with its own models.
pub fn map_barrier_props(
    p: &Profile,
    barriers: &[MapBarrier],
    h_ref: f64,
    ground: impl Fn(f64, f64) -> f64,
    reach: f64,
) -> Vec<Prop> {
    map_pieces(p, barriers, reach)
        .iter()
        .flat_map(|(line, kind)| {
            let based: Vec<(f64, f64, f64)> = line.iter().map(|&(e, n)| (e, n, ground(e, n) - h_ref)).collect();
            props::along(&based, PROP_STEP_M, kind.prop())
        })
        .collect()
}

/// Pieces of each map barrier that stand clear of the road and its verges, as dense lines, and
/// what each is.
fn map_pieces(p: &Profile, barriers: &[MapBarrier], reach: f64) -> Vec<(Vec<(f64, f64)>, MapKind)> {
    let idx = StationIndex::new(p);
    // Pieces of each barrier that stand clear of the road, as dense lines.
    let mut pieces: Vec<(Vec<(f64, f64)>, MapKind)> = Vec::new();
    for b in barriers {
        let mut piece: Vec<(f64, f64)> = Vec::new();
        for w in b.line.windows(2) {
            let len = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
            let steps = (len / WALL_STEP_M).ceil().max(1.0) as usize;
            for k in 0..=steps {
                if k == 0 && !piece.is_empty() {
                    continue;
                }
                let t = k as f64 / steps as f64;
                let q = (w[0].0 + t * (w[1].0 - w[0].0), w[0].1 + t * (w[1].1 - w[0].1));
                let clear = match idx.nearest(q.0, q.1, reach) {
                    Some((i, d)) => d > p.width[i] / 2.0 + VERGE + 0.5,
                    None => false,
                };
                if clear {
                    piece.push(q);
                } else if piece.len() >= 2 {
                    pieces.push((std::mem::take(&mut piece), b.kind));
                } else {
                    piece.clear();
                }
            }
        }
        if piece.len() >= 2 {
            pieces.push((piece, b.kind));
        }
    }
    pieces
}

/// A block along `line` (east, north, ground height): two sides and a top, `thick` wide and
/// `height` tall (a stone wall, a hedge), its foot a little below the ground so slopes don't show
/// a gap.
fn wall(m: &mut Mesh, line: &[(f64, f64, f64)], height: f64, thick: f64) {
    let half = thick / 2.0;
    let mut along = 0.0;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        if len < 1e-6 {
            continue;
        }
        let (ne, nn) = (-(b.1 - a.1) / len, (b.0 - a.0) / len);
        let (u0, u1) = ((along / 2.0) as f32, ((along + len) / 2.0) as f32);
        along += len;
        let at = |p: (f64, f64, f64), side: f64, dz: f64| local(p.0 + ne * side, p.1 + nn * side, p.2 + dz);
        let v = (height / 2.0) as f32;
        for side in [half, -half] {
            let normal = [(ne * side.signum()) as f32, (nn * side.signum()) as f32, 0.0];
            let q = [
                m.push_vertex(at(a, side, -0.3), [u0, 0.0]),
                m.push_vertex(at(b, side, -0.3), [u1, 0.0]),
                m.push_vertex(at(b, side, height), [u1, v]),
                m.push_vertex(at(a, side, height), [u0, v]),
            ];
            for _ in 0..4 {
                m.normals.pop();
            }
            m.normals.extend([normal; 4]);
            push_facing(m, q, normal);
        }
        let up = [0.0, 0.0, 1.0];
        let q = [
            m.push_vertex(at(a, half, height), [u0, 0.0]),
            m.push_vertex(at(b, half, height), [u1, 0.0]),
            m.push_vertex(at(b, -half, height), [u1, 0.12]),
            m.push_vertex(at(a, -half, height), [u0, 0.12]),
        ];
        for _ in 0..4 {
            m.normals.pop();
        }
        m.normals.extend([up; 4]);
        push_facing(m, q, up);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn straight() -> Profile {
        Profile::build(&[(0.0, 0.0), (400.0, 0.0)], &[6.0], |_, _| 100.0)
    }

    /// The road runs east; left is north. The ground falls away to the south between 100 and
    /// 200 m, and for 10 m at 300 m.
    fn dem(e: f64, n: f64) -> f64 {
        let drop = (100.0..200.0).contains(&e) || (300.0..310.0).contains(&e);
        if n < -5.0 && drop { 90.0 } else { 100.0 }
    }

    #[test]
    fn rails_follow_long_drops_on_their_side_only() {
        let p = straight();
        assert!(drop_runs(&p, dem, 1.0).is_empty());
        let right = drop_runs(&p, dem, -1.0);
        assert_eq!(right.len(), 1, "{right:?}");
        assert!(
            (right[0].0 - 100.0).abs() < 3.0 && (right[0].1 - 200.0).abs() < 3.0,
            "{right:?}"
        );
        let rails = guardrails(&p, 100.0, dem, &[150.0]);
        // Cut round the gate at 150 m.
        assert_eq!(rails.len(), 2);
        for m in &rails {
            // South of the road, just outside its edge (3 m half width + 0.6).
            assert!(
                m.positions.iter().all(|q| (q[1] + 3.6).abs() < 0.01),
                "{:?}",
                &m.positions[..2]
            );
            assert!(m.positions.iter().all(|q| q[0] < 144.5 || q[0] > 155.5));
        }
    }

    #[test]
    fn rail_faces_look_both_ways() {
        let rails = guardrails(&straight(), 100.0, dem, &[]);
        let m = &rails[0];
        // Every triangle's winding agrees with its vertices' normal.
        for t in &m.triangles {
            let [a, b, c] = t.map(|i| m.positions[i as usize]);
            let (e1, e2) = (
                [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
                [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
            );
            let cross = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let n = m.normals[t[0] as usize];
            assert!((0..3).map(|k| cross[k] * n[k]).sum::<f32>() > 0.0);
        }
        // One face looks north (at the road), one south.
        assert!(m.normals.iter().any(|n| n[1] > 0.9) && m.normals.iter().any(|n| n[1] < -0.9));
    }

    #[test]
    fn map_walls_stop_short_of_the_road() {
        let p = straight();
        // A wall crossing the road from south to north at 200 m, and one 40 m off it.
        let crossing = MapBarrier {
            line: vec![(200.0, -60.0), (200.0, 60.0)],
            kind: MapKind::Wall,
        };
        let beside = MapBarrier {
            line: vec![(50.0, 40.0), (150.0, 40.0)],
            kind: MapKind::Wall,
        };
        let meshes = map_barriers(&p, &[crossing, beside], 100.0, |_, _| 100.0, 150.0);
        let clear = 3.0 + VERGE + 0.5 - WALL_THICK / 2.0 - 0.01;
        let mut n = 0;
        for m in &meshes {
            assert_eq!(m.style, 1);
            for q in &m.positions {
                assert!(q[1].abs() as f64 >= clear, "{q:?} stands on the road");
                n += 1;
            }
        }
        assert!(n > 0);
    }

    #[test]
    fn fences_and_hedges_from_the_map_keep_their_kind() {
        let p = straight();
        let line = |n: f64| vec![(50.0, n), (150.0, n)];
        let barriers = [
            MapBarrier {
                line: line(20.0),
                kind: MapKind::WireFence,
            },
            MapBarrier {
                line: line(30.0),
                kind: MapKind::WoodFence,
            },
            MapBarrier {
                line: line(-20.0),
                kind: MapKind::Hedge,
            },
        ];
        let meshes = map_barriers(&p, &barriers, 100.0, |_, _| 100.0, 150.0);
        let names: Vec<(&str, u8)> = meshes.iter().map(|m| (m.name.as_str(), m.style)).collect();
        assert!(names.contains(&("barrier_fence_000", 2)), "{names:?}");
        assert!(names.contains(&("barrier_wood_fence_000", 3)), "{names:?}");
        assert!(names.contains(&("barrier_hedge_000", 4)), "{names:?}");
        let top = |style: u8| {
            meshes
                .iter()
                .filter(|m| m.style == style)
                .flat_map(|m| m.positions.iter().map(|q| q[2]))
                .fold(f32::MIN, f32::max)
        };
        assert!((top(2) - WIRE_FENCE_HEIGHT as f32).abs() < 1e-4);
        assert!((top(3) - WOOD_FENCE_HEIGHT as f32).abs() < 1e-4);
        assert!((top(4) - HEDGE_HEIGHT as f32).abs() < 1e-4);
        let props = map_barrier_props(&p, &barriers, 100.0, |_, _| 100.0, 150.0);
        for kind in [PropKind::WireFence, PropKind::WoodFence, PropKind::Hedge] {
            let n = props.iter().filter(|q| q.kind == kind).count();
            assert!(n >= 25, "{kind:?}: {n}");
        }
    }
}
