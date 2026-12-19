//! Bridges and tunnels. The road is laid level across or through both by
//! `Profile::level_structures`.
//!
//! A bridge: a concrete deck under the road with a parapet each side, and piers down to the valley
//! floor; the ground under it is left as the DEM has it (`terrain::ground_height`).
//!
//! A tunnel: where the hill over it is at least `TUNNEL_COVER_M` above the road, the ground is left
//! as it is and the road runs through a concrete tube (walls and a crown, seen from inside); nearer
//! its mouths it runs in a cutting. At each mouth the ground that would slope across the tube is
//! left out (`terrain`), and a portal stands there: a facade round the tube's opening and a block
//! behind it, so no gap shows where the ground was taken away.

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

/// A tunnel is a tube where the hill over the road is at least this high...
pub const TUNNEL_COVER_M: f64 = 7.0;
/// ...its walls this far outside the carriageway's edge, this high, and its crown this high over
/// the middle.
pub const TUBE_OUT_M: f64 = 0.75;
pub const TUBE_WALL_M: f64 = 4.5;
pub const TUBE_CROWN_M: f64 = 5.6;
/// The portal's facade stands this far out from where the hill is high enough, reaches this far
/// either side of the carriageway's edge, and stands this high over the crown; the block behind it
/// is this deep.
const PORTAL_OUT_M: f64 = 5.0;
pub const PORTAL_HALF_M: f64 = 12.0;
const PORTAL_ABOVE_M: f64 = 2.0;
const PORTAL_DEPTH_M: f64 = 14.0;
/// Stretches of a tunnel under enough hill closer than this are one; shorter ones are a cutting.
const COVER_JOIN_M: f64 = 15.0;
const COVER_MIN_M: f64 = 10.0;

/// The stretches of tunnel (first and last station) where the hill over the road is at least
/// `TUNNEL_COVER_M` high. `dem(e, n)` is the natural ground.
pub fn covered_runs(p: &Profile, dem: impl Fn(f64, f64) -> f64) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for i in 0..p.len() {
        if p.structure[i] != Structure::Tunnel || dem(p.east[i], p.north[i]) - p.height[i] < TUNNEL_COVER_M {
            continue;
        }
        match runs.last_mut() {
            Some(r)
                if p.s[i] - p.s[r.1] < COVER_JOIN_M && p.structure[r.1..=i].iter().all(|s| *s == Structure::Tunnel) =>
            {
                r.1 = i
            }
            _ => runs.push((i, i)),
        }
    }
    runs.retain(|r| p.s[r.1] - p.s[r.0] >= COVER_MIN_M);
    runs
}

/// A quad turned to face `normal`.
fn quad_facing(m: &mut Mesh, q: [u32; 4], normal: [f64; 3]) {
    let [a, b, c] = [q[0], q[1], q[2]].map(|v| m.positions[v as usize]);
    let (u, w) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
    let n = [
        u[1] * w[2] - u[2] * w[1],
        u[2] * w[0] - u[0] * w[2],
        u[0] * w[1] - u[1] * w[0],
    ];
    if n[0] as f64 * normal[0] + n[1] as f64 * normal[1] + n[2] as f64 * normal[2] >= 0.0 {
        m.push_quad(q[0], q[1], q[2], q[3]);
    } else {
        m.push_quad(q[0], q[3], q[2], q[1]);
    }
}

/// `tunnel_###` meshes, one per stretch under enough hill: the tube from portal to portal and the
/// two portals. Solid concrete. `dem(e, n)` is the natural ground, `ground(e, n)` the ground as
/// built (the portals reach down to it).
pub fn tunnel_meshes(
    p: &Profile,
    h_ref: f64,
    dem: impl Fn(f64, f64) -> f64,
    ground: impl Fn(f64, f64) -> f64,
) -> Vec<Mesh> {
    let mut out = Vec::new();
    for (a, b) in covered_runs(p, dem) {
        let mut m = Mesh::new(format!("tunnel_{:03}", out.len()), Kind::Structure);
        let (i0, i1) = (p.index_at(p.s[a] - PORTAL_OUT_M), p.index_at(p.s[b] + PORTAL_OUT_M));
        // The tube's section (offset left of the centreline, height over the road's edge), left
        // foot over the crown to the right foot: seen along the road it turns clockwise round
        // the air inside, so the outward winding of a deck faces in here.
        let section = |hw: f64| {
            let w = hw + TUBE_OUT_M;
            [
                (w, -0.3),
                (w, TUBE_WALL_M),
                (w * 0.55, TUBE_CROWN_M - 0.3),
                (0.0, TUBE_CROWN_M),
                (-w * 0.55, TUBE_CROWN_M - 0.3),
                (-w, TUBE_WALL_M),
                (-w, -0.3),
            ]
        };
        let mut prev: Option<Vec<u32>> = None;
        for i in i0..=i1 {
            let (le, ln) = p.left(i);
            let (e, n, h) = (p.east[i], p.north[i], p.height[i] - h_ref);
            let v = (p.s[i] / 4.0) as f32;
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
                for j in 0..row.len() - 1 {
                    m.push_quad(r0[j], row[j], row[j + 1], r0[j + 1]);
                }
            }
            prev = Some(row);
        }
        // The portals: at i0 looking back along the road, at i1 looking on.
        for (i, out_dir, inward) in [(i0, -1.0, 1.0), (i1, 1.0, -1.0)] {
            portal(
                &mut m,
                p,
                i,
                h_ref,
                out_dir,
                inward,
                &section(p.width[i] / 2.0),
                &ground,
            );
        }
        m.compute_normals();
        out.push(m);
    }
    out
}

/// A portal at station `i`: a facade facing `out_dir` along the road (1 ahead, -1 back) with the
/// tube's `section` cut out of it, and a block reaching `inward` (the other way) behind it: its two
/// sides and its top.
#[allow(clippy::too_many_arguments)]
fn portal(
    m: &mut Mesh,
    p: &Profile,
    i: usize,
    h_ref: f64,
    out_dir: f64,
    inward: f64,
    section: &[(f64, f64)],
    ground: &impl Fn(f64, f64) -> f64,
) {
    let (te, tn) = p.tangent[i];
    let (le, ln) = p.left(i);
    let (e, n, h) = (p.east[i], p.north[i], p.height[i] - h_ref);
    let half = p.width[i] / 2.0 + PORTAL_HALF_M;
    let top = TUBE_CROWN_M + PORTAL_ABOVE_M;
    let at = |off: f64, dh: f64, along: f64| local(e + le * off + te * along, n + ln * off + tn * along, h + dh);
    let facing = [te * out_dir, tn * out_dir, 0.0];
    // Its outer corners go down to the ground, a metre into it (on a hillside the downhill one is
    // well below the road).
    let d = inward * PORTAL_DEPTH_M;
    let foot = |off: f64, along: f64| {
        let (x, y) = (e + le * off + te * along, n + ln * off + tn * along);
        (ground(x, y) - h_ref - h - 1.0).min(-1.0)
    };
    // The facade: the outline's points, each joined to a point of the outer edge.
    let outer = [
        (half, foot(half, 0.0)),
        (half, top),
        (half * 0.5, top),
        (0.0, top),
        (-half * 0.5, top),
        (-half, top),
        (-half, foot(-half, 0.0)),
    ];
    let inner: Vec<u32> = section
        .iter()
        .map(|&(o, d)| m.push_vertex(at(o, d, 0.0), [0.0, 0.0]))
        .collect();
    let rim: Vec<u32> = outer
        .iter()
        .map(|&(o, d)| m.push_vertex(at(o, d, 0.0), [(o / 4.0) as f32, (d / 4.0) as f32]))
        .collect();
    for j in 0..inner.len() - 1 {
        quad_facing(m, [inner[j], rim[j], rim[j + 1], inner[j + 1]], facing);
    }
    // The block behind: sides and top, out to `PORTAL_DEPTH_M`.
    for side in [1.0, -1.0] {
        let q = [
            m.push_vertex(at(side * half, foot(side * half, 0.0), 0.0), [0.0, 0.0]),
            m.push_vertex(at(side * half, foot(side * half, d), d), [3.5, 0.0]),
            m.push_vertex(at(side * half, top, d), [3.5, 2.0]),
            m.push_vertex(at(side * half, top, 0.0), [0.0, 2.0]),
        ];
        quad_facing(m, q, [le * side, ln * side, 0.0]);
    }
    let q = [
        m.push_vertex(at(half, top, 0.0), [0.0, 0.0]),
        m.push_vertex(at(half, top, d), [3.5, 0.0]),
        m.push_vertex(at(-half, top, d), [3.5, 4.0]),
        m.push_vertex(at(-half, top, 0.0), [0.0, 4.0]),
    ];
    quad_facing(m, q, [0.0, 0.0, 1.0]);
}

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

    #[test]
    fn a_tunnel_under_a_hill_has_a_tube_and_portals_and_the_hill_stays_over_it() {
        // 600 m east; a hill 30 m over the road from 250 to 350 m, rising over 40 m either side.
        let dem =
            |e: f64, _: f64| 100.0 + 30.0 * ((e - 210.0) / 40.0).clamp(0.0, 1.0) * ((390.0 - e) / 40.0).clamp(0.0, 1.0);
        let pts = [(0.0, 0.0), (200.0, 0.0), (400.0, 0.0), (600.0, 0.0)];
        let mut p = Profile::build(&pts, &[6.0; 3], dem);
        p.level_structures(&[Structure::Ground, Structure::Tunnel, Structure::Ground], dem);
        let runs = covered_runs(&p, dem);
        assert_eq!(runs.len(), 1);
        let (a, b) = (p.s[runs[0].0], p.s[runs[0].1]);
        assert!(a > 210.0 && a < 240.0 && b > 360.0 && b < 390.0, "{a} {b}");
        let idx = crate::terrain::StationIndex::new(&p);
        let ground = |e: f64, n: f64| crate::terrain::ground_height(&p, &idx, e, n, dem(e, n));
        // Over the middle the hill is as it was; at the mouths the road is in a cutting.
        assert!((ground(300.0, 0.0) - 130.0).abs() < 1e-6);
        assert!((ground(215.0, 0.0) - (100.0 - crate::terrain::SINK)).abs() < 0.01);
        let meshes = tunnel_meshes(&p, 100.0, dem, ground);
        assert_eq!(meshes.len(), 1);
        let m = &meshes[0];
        assert_eq!((m.name.as_str(), m.kind), ("tunnel_000", Kind::Structure));
        // The tube reaches from portal to portal, and nothing of it is over the carriageway lower
        // than the walls' tops.
        let (lo, hi) = m
            .positions
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), q| (l.min(q[0]), h.max(q[0])));
        assert!(
            (lo as f64 - (a - PORTAL_OUT_M - PORTAL_DEPTH_M)).abs() < 2.0
                || (lo as f64 - (a - PORTAL_OUT_M)).abs() < 2.0,
            "{lo}"
        );
        assert!(
            (hi as f64 - (b + PORTAL_OUT_M)).abs() < 2.0
                || (hi as f64 - (b + PORTAL_OUT_M + PORTAL_DEPTH_M)).abs() < 2.0,
            "{hi}"
        );
        assert!(
            m.positions
                .iter()
                .filter(|q| q[1].abs() < 3.0 && q[0] as f64 > a && (q[0] as f64) < b)
                .all(|q| q[2] as f64 > TUBE_WALL_M - 0.01 || q[2] < 0.0)
        );
        // The ground meshes leave the mouths open: no ground triangle over the road at the
        // mouths between the road and the crown.
        let terrain = crate::terrain::terrain_meshes(&p, 60.0, 100.0, dem);
        for t in terrain
            .iter()
            .flat_map(|m| m.triangles.iter().map(move |t| t.map(|i| m.positions[i as usize])))
        {
            let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            if c[1].abs() < 3.0 && (c[0] as f64) > a - 10.0 && (c[0] as f64) < b + 10.0 {
                assert!(
                    c[2] < 0.0 || c[2] as f64 > TUBE_CROWN_M,
                    "ground across the tube at {c:?}"
                );
            }
        }
    }
}
