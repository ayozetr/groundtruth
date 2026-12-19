//! Roadside dressing for a game that has models of its own (EVO): marker posts along the edges,
//! convex mirrors at blind junctions, street lamps through villages, and rocks and shrubs beyond
//! the verge. Neutral props, like the guardrails and trees; a game without such models (AC) leaves
//! them out. None is solid, so they stand where a car rarely goes: on the verge's outer half, or
//! beyond it.

use crate::local;
use crate::mesh::{Kind, Mesh};
use crate::profile::{Profile, Structure};
use crate::props::{Prop, PropKind};
use crate::road::VERGE;
use crate::side_roads::{SideRoad, point_at};
use crate::terrain::SINK;
use std::collections::BTreeMap;

/// Marker posts stand this far out from the carriageway's edge.
pub const POST_OUT_M: f64 = 1.0;
/// Marker posts: every 50 m on the straight, closer in bends (radius under 300 m, then 120 m).
pub const POST_STEP_M: [f64; 3] = [50.0, 25.0, 12.5];
/// No marker post this close to a junction.
const POST_JUNCTION_CLEAR_M: f64 = 12.0;
/// A junction is blind, and has a mirror, when the stage turns on a radius tighter than this, on
/// average, from `MIRROR_LOOK_M` before it to as far after.
pub const MIRROR_RADIUS_M: f64 = 60.0;
const MIRROR_LOOK_M: f64 = 30.0;
/// Street lamps: where a building stands within `VILLAGE_M` of the centreline for at least
/// `VILLAGE_MIN_M` of road, one every `LAMP_STEP_M` on the right of the forward driving direction.
pub const VILLAGE_M: f64 = 25.0;
const VILLAGE_MIN_M: f64 = 60.0;
pub const LAMP_STEP_M: f64 = 30.0;
/// Rocks and shrubs: a slot every `SCATTER_STEP_M` along each side, filled with this chance, from
/// `SCATTER_IN_M` past the verge out to `SCATTER_OUT_M` past it.
const SCATTER_STEP_M: f64 = 6.0;
const SCATTER_CHANCE: f64 = 0.35;
const SCATTER_IN_M: f64 = 1.5;
const SCATTER_OUT_M: f64 = 28.0;
/// Nearer than this past the verge, only small rocks (a car brushing the verge would hit a big one).
const BIG_ROCK_OUT_M: f64 = 6.0;
/// Ground steeper than this (a bank, a cutting) is mostly rock.
const ROCKY_DEG: f64 = 28.0;

fn hash(a: i64, b: i64, salt: u64) -> f64 {
    let mut h = (a as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (b as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f) ^ salt;
    h ^= h >> 31;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// The mean bend radius over `reach` metres either side of station `i`: the length over the turn
/// in heading. A corner OSM draws at a junction's node is a spike in the curvature, not a bend.
fn mean_radius(p: &Profile, i: usize, reach: f64) -> f64 {
    let (a, b) = (p.index_at(p.s[i] - reach), p.index_at(p.s[i] + reach));
    let turn: f64 = (a..b).map(|j| p.curvature[j] * (p.s[j + 1] - p.s[j])).sum();
    (p.s[b] - p.s[a]) / turn.abs().max(1e-6)
}

/// The verge's surface `out` metres past the edge at station `i` (absolute): it falls from the
/// road's edge to just above the held ground at its outer edge.
fn verge_height(p: &Profile, i: usize, out: f64) -> f64 {
    p.height[i] - (SINK - 0.05) * (out / VERGE).clamp(0.0, 1.0)
}

/// Marker posts both sides, facing along the road, closer together in bends; none on a bridge (it
/// has parapets), in a tunnel, along a guardrail (`rails(side, s)`: it has reflectors of its own) or by a
/// junction (`junctions`, distances along the stage).
pub fn marker_posts(p: &Profile, h_ref: f64, rails: impl Fn(f64, f64) -> bool, junctions: &[f64]) -> Vec<Prop> {
    let mut out = Vec::new();
    let mut s = POST_STEP_M[0] / 2.0;
    while s < p.length() {
        let i = p.index_at(s);
        let r = mean_radius(p, i, 15.0);
        let step = if r < 120.0 {
            POST_STEP_M[2]
        } else if r < 300.0 {
            POST_STEP_M[1]
        } else {
            POST_STEP_M[0]
        };
        let clear = junctions.iter().all(|j| (j - s).abs() > POST_JUNCTION_CLEAR_M);
        if clear && p.structure[i] == Structure::Ground {
            let (le, ln) = p.left(i);
            for side in [1.0, -1.0] {
                if rails(side, s) {
                    continue;
                }
                let off = side * (p.width[i] / 2.0 + POST_OUT_M);
                out.push(Prop {
                    kind: PropKind::MarkerPost,
                    pos: [
                        (p.east[i] + le * off) as f32,
                        (p.north[i] + ln * off) as f32,
                        (verge_height(p, i, POST_OUT_M) - h_ref) as f32,
                    ],
                    // Facing the traffic that passes it on its right-hand side.
                    heading: (-side * p.tangent[i].1).atan2(-side * p.tangent[i].0) as f32,
                    length: 1.0,
                });
            }
        }
        s += step;
    }
    out
}

/// A convex mirror across the stage from each blind junction (one where the stage bends tighter
/// than `MIRROR_RADIUS_M` close by), on the verge's outer half, facing the side road's mouth so
/// its drivers can see round the bend.
pub fn mirrors(p: &Profile, side: &[SideRoad], h_ref: f64, ground: impl Fn(f64, f64) -> f64) -> Vec<Prop> {
    let idx = crate::terrain::StationIndex::new(p);
    let mut out: Vec<Prop> = Vec::new();
    for r in side {
        let Some((i, _)) = idx.nearest(r.line[0].0, r.line[0].1, 5.0) else {
            continue;
        };
        if mean_radius(p, i, MIRROR_LOOK_M) >= MIRROR_RADIUS_M || p.structure[i] != Structure::Ground {
            continue;
        }
        // Which side the road leaves on; the mirror stands on the other.
        let (le, ln) = p.left(i);
        let q = point_at(&r.line, 10.0);
        let leaves = ((q.0 - p.east[i]) * le + (q.1 - p.north[i]) * ln).signum();
        let off = -leaves * (p.width[i] / 2.0 + VERGE * 0.75);
        let (x, y) = (p.east[i] + le * off, p.north[i] + ln * off);
        if out
            .iter()
            .any(|m| (m.pos[0] as f64 - x).hypot(m.pos[1] as f64 - y) < 10.0)
        {
            continue;
        }
        // Facing the mouth, across the road.
        let mouth = point_at(&r.line, p.width[i] / 2.0 + 2.0);
        out.push(Prop {
            kind: PropKind::Mirror,
            pos: [x as f32, y as f32, (ground(x, y) - h_ref) as f32],
            heading: (mouth.1 - y).atan2(mouth.0 - x) as f32,
            length: 1.0,
        });
    }
    out
}

/// Street lamps through villages: wherever `near_building(e, n)` holds at the centreline for at
/// least `VILLAGE_MIN_M`, one every `LAMP_STEP_M` on the right of the forward direction, on the
/// verge's outer half, or near the back of the footway where station `i` has one on the right
/// (`footway(i)`), its arm (the model's local -x) reaching over the road. `heading` is the
/// direction of the model's local +x, away from the road.
pub fn lamps(
    p: &Profile,
    h_ref: f64,
    near_building: impl Fn(f64, f64) -> bool,
    footway: impl Fn(usize) -> bool,
) -> Vec<Prop> {
    let mut runs: Vec<(f64, f64)> = Vec::new();
    for i in (0..p.len()).step_by(5) {
        if !near_building(p.east[i], p.north[i]) {
            continue;
        }
        match runs.last_mut() {
            Some(r) if p.s[i] - r.1 < 40.0 => r.1 = p.s[i],
            _ => runs.push((p.s[i], p.s[i])),
        }
    }
    let mut out = Vec::new();
    for (a, b) in runs.into_iter().filter(|r| r.1 - r.0 >= VILLAGE_MIN_M) {
        let mut s = a;
        while s <= b {
            let i = p.index_at(s);
            if p.structure[i] == Structure::Ground {
                let (le, ln) = p.left(i);
                let (out_m, base) = if footway(i) {
                    let w = crate::sidewalks::FOOTWAY_WIDTH - 0.3;
                    (w, p.height[i] + crate::sidewalks::KERB_HEIGHT)
                } else {
                    (VERGE * 0.6, verge_height(p, i, VERGE * 0.6))
                };
                let off = -(p.width[i] / 2.0 + out_m);
                out.push(Prop {
                    kind: PropKind::Lamp,
                    pos: [
                        (p.east[i] + le * off) as f32,
                        (p.north[i] + ln * off) as f32,
                        (base - h_ref) as f32,
                    ],
                    heading: (-ln).atan2(-le) as f32,
                    length: 1.0,
                });
            }
            s += LAMP_STEP_M;
        }
    }
    out
}

/// Rocks and shrubs beyond the verge, scattered (the same every time), more rocks on steep ground.
/// `length` is the height wanted. `clear(e, n)` says whether a spot is free (no building, side
/// road or tree trunk, and within the ground that was built); `ground(e, n)` is the ground as built.
pub fn scatter(
    p: &Profile,
    h_ref: f64,
    ground: impl Fn(f64, f64) -> f64,
    clear: impl Fn(f64, f64) -> bool,
) -> Vec<Prop> {
    let mut out = Vec::new();
    let slots = (p.length() / SCATTER_STEP_M) as i64;
    for k in 0..slots {
        for (si, side) in [(0i64, 1.0), (1, -1.0)] {
            if hash(k, si, 1) > SCATTER_CHANCE {
                continue;
            }
            let s = (k as f64 + hash(k, si, 2)) * SCATTER_STEP_M;
            let i = p.index_at(s);
            if p.structure[i] != Structure::Ground {
                continue;
            }
            let past = SCATTER_IN_M + hash(k, si, 3).powi(2) * (SCATTER_OUT_M - SCATTER_IN_M);
            let off = side * (p.width[i] / 2.0 + VERGE + past);
            let (le, ln) = p.left(i);
            let (x, y) = (p.east[i] + le * off, p.north[i] + ln * off);
            if !clear(x, y) {
                continue;
            }
            let z = ground(x, y);
            let slope = ((ground(x + 1.0, y) - ground(x - 1.0, y)).hypot(ground(x, y + 1.0) - ground(x, y - 1.0))
                / 2.0)
                .atan()
                .to_degrees();
            let rocky = if slope > ROCKY_DEG { 0.75 } else { 0.3 };
            let rock = hash(k, si, 4) < rocky;
            let size = hash(k, si, 5);
            let (kind, length) = if rock {
                let top = if past < BIG_ROCK_OUT_M { 0.6 } else { 1.6 };
                (PropKind::Rock, 0.3 + size * (top - 0.3))
            } else {
                (PropKind::Shrub, 0.7 + size * 0.6)
            };
            out.push(Prop {
                kind,
                pos: [x as f32, y as f32, (z - h_ref) as f32],
                heading: (hash(k, si, 6) * std::f64::consts::TAU) as f32,
                length: length as f32,
            });
        }
    }
    out
}

/// Marker posts, rocks and shrubs as meshes of our own (`props_###`, `Kind::Prop`), for a game
/// that has no models for them (AC), grouped by 250 m square and by kind. A post is a 10 cm
/// square prism 1 m tall; a rock a lumpy body of 14 faces, as tall as asked and about 1.4 times
/// as wide; a shrub two crossed sprites. Mirrors and lamps are left out.
pub fn meshes(props: &[Prop]) -> Vec<Mesh> {
    const CELL_M: f32 = 250.0;
    let mut groups: BTreeMap<(i64, i64, u8), Mesh> = BTreeMap::new();
    for (k, q) in props.iter().enumerate() {
        let style = match q.kind {
            PropKind::MarkerPost => 0,
            PropKind::Rock => 1,
            PropKind::Shrub => 2,
            _ => continue,
        };
        let key = (
            (q.pos[0] / CELL_M).floor() as i64,
            (q.pos[1] / CELL_M).floor() as i64,
            style,
        );
        let m = groups.entry(key).or_insert_with(|| {
            let mut m = Mesh::new("", Kind::Prop);
            m.style = style;
            m.cast_shadows = style == 1;
            m
        });
        let [x, y, z] = q.pos.map(f64::from);
        let a = q.heading as f64;
        match style {
            0 => post(m, x, y, z, a),
            1 => rock(m, x, y, z, a, q.length as f64, k as i64),
            _ => shrub(m, x, y, z, a, q.length as f64),
        }
    }
    let mut out = Vec::new();
    for ((_, _, style), mut m) in groups {
        m.name = format!("props_{}_{:03}", ["post", "rock", "shrub"][style as usize], out.len());
        m.compute_normals();
        if style == 2 {
            // Sprites keep an up normal, as the trees do.
            m.normals.iter_mut().for_each(|n| *n = [0.0, 0.0, 1.0]);
        }
        out.push(m);
    }
    out
}

/// A marker post: four sides (`u` round it, `v` 0 at the top) and a top.
fn post(m: &mut Mesh, x: f64, y: f64, z: f64, a: f64) {
    let r = 0.05;
    let corner = |k: usize| {
        let t = a + std::f64::consts::FRAC_PI_4 + k as f64 * std::f64::consts::FRAC_PI_2;
        (
            x + t.cos() * r * std::f64::consts::SQRT_2,
            y + t.sin() * r * std::f64::consts::SQRT_2,
        )
    };
    for k in 0..4 {
        let (c0, c1) = (corner(k), corner(k + 1));
        let u = k as f32 * 0.25;
        let q = [
            m.push_vertex(local(c0.0, c0.1, z - 0.2), [u, 1.0]),
            m.push_vertex(local(c1.0, c1.1, z - 0.2), [u + 0.25, 1.0]),
            m.push_vertex(local(c1.0, c1.1, z + 1.0), [u + 0.25, 0.0]),
            m.push_vertex(local(c0.0, c0.1, z + 1.0), [u, 0.0]),
        ];
        // Corners go anticlockwise seen from above: this winding faces out.
        m.push_quad(q[0], q[1], q[2], q[3]);
    }
    let top: Vec<u32> = (0..4)
        .map(|k| {
            let c = corner(k);
            m.push_vertex(local(c.0, c.1, z + 1.0), [0.1, 0.02])
        })
        .collect();
    m.push_quad(top[0], top[1], top[2], top[3]);
}

/// A rock: a ring of six points round its waist and three round its shoulders, a top and a foot
/// sunk in the ground, each pushed in or out a little (the same every time for the same `seed`).
fn rock(m: &mut Mesh, x: f64, y: f64, z: f64, a: f64, height: f64, seed: i64) {
    let w = height * 0.7;
    let jitter = |k: i64| 0.75 + 0.5 * hash(seed, k, 9);
    let ring = |n: usize, r: f64, h: f64, phase: f64, salt: i64| -> Vec<[f32; 3]> {
        (0..n)
            .map(|k| {
                let t = a + phase + k as f64 * std::f64::consts::TAU / n as f64;
                let rr = r * jitter(salt + k as i64);
                local(
                    x + t.cos() * rr,
                    y + t.sin() * rr,
                    z + h * jitter(salt + 20 + k as i64).min(1.1),
                )
            })
            .collect()
    };
    let waist = ring(6, w, height * 0.35, 0.0, 0);
    let shoulder = ring(3, w * 0.6, height * 0.8, 0.5, 40);
    let foot = local(x, y, z - height * 0.3);
    let top = local(x + w * 0.1 * (jitter(60) - 1.0), y, z + height);
    let uv = |p: [f32; 3]| [p[0] * 0.5, p[1] * 0.5 + p[2] * 0.5];
    let tri = |m: &mut Mesh, p: [[f32; 3]; 3]| {
        let v = p.map(|q| m.push_vertex(q, uv(q)));
        m.triangles.push(v);
    };
    for k in 0..6 {
        let (a0, a1) = (waist[k], waist[(k + 1) % 6]);
        // Down to the foot, then up to the shoulder nearest this side.
        tri(m, [a1, a0, foot]);
        let s = shoulder[k / 2];
        tri(m, [a0, a1, s]);
    }
    for k in 0..3 {
        let (s0, s1) = (shoulder[k], shoulder[(k + 1) % 3]);
        // The waist point between two shoulders fills the gap under them.
        tri(m, [s0, waist[(2 * k + 2) % 6], s1]);
        tri(m, [s0, s1, top]);
    }
}

/// A shrub: two crossed sprites `height` tall and as wide, both faces each.
fn shrub(m: &mut Mesh, x: f64, y: f64, z: f64, a: f64, height: f64) {
    let half = height / 2.0;
    for t in [a, a + std::f64::consts::FRAC_PI_2] {
        let (dx, dy) = (t.cos() * half, t.sin() * half);
        let v0 = m.push_vertex(local(x - dx, y - dy, z - 0.1), [0.0, 1.0]);
        let v1 = m.push_vertex(local(x + dx, y + dy, z - 0.1), [1.0, 1.0]);
        let v2 = m.push_vertex(local(x + dx, y + dy, z + height), [1.0, 0.0]);
        let v3 = m.push_vertex(local(x - dx, y - dy, z + height), [0.0, 0.0]);
        m.push_quad(v0, v1, v2, v3);
        m.push_quad(v0, v3, v2, v1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::Surface;

    /// 400 m straight east, then a 40 m-radius bend to the left, then 400 m north-west.
    fn stage() -> Profile {
        let mut pts = vec![(0.0, 0.0), (400.0, 0.0)];
        for k in 1..=90 {
            let a = (k as f64).to_radians();
            pts.push((400.0 + 40.0 * a.sin(), 40.0 - 40.0 * a.cos()));
        }
        pts.push((440.0, 440.0));
        let w = vec![6.0; pts.len() - 1];
        Profile::build(&pts, &w, |_, _| 100.0)
    }

    #[test]
    fn marker_posts_close_up_in_bends_and_keep_off_rails_and_junctions() {
        let p = stage();
        let posts = marker_posts(&p, 100.0, |side, s| side > 0.0 && s < 200.0, &[300.0]);
        assert!(posts.iter().all(|q| q.kind == PropKind::MarkerPost));
        // On the straight: every 50 m, on the right only before 200 m (a rail on the left).
        let straight: Vec<_> = posts
            .iter()
            .filter(|q| q.pos[0] < 380.0 && q.pos[1].abs() < 10.0)
            .collect();
        assert!(straight.iter().filter(|q| q.pos[0] < 190.0).all(|q| q.pos[1] < 0.0));
        assert!(straight.iter().all(|q| (q.pos[1].abs() - 4.0).abs() < 0.01));
        assert!(straight.iter().all(|q| (q.pos[0] - 300.0).abs() > 12.0));
        // In the bend, every 12.5 m: the middle 50 m of it has 4 or more a side.
        let bend = posts
            .iter()
            .filter(|q| q.pos[0] > 405.0 && q.pos[1] > 5.0 && q.pos[1] < 55.0)
            .count();
        assert!(bend >= 8, "{bend}");
        // On the verge, a little below the road's edge.
        assert!(posts.iter().all(|q| q.pos[2] < 0.0 && q.pos[2] > -0.35));
    }

    #[test]
    fn a_blind_junction_gets_a_mirror_across_the_road_facing_its_mouth() {
        let p = stage();
        // A side road leaving the bend's outside (south-east), and one leaving the straight.
        let i = p.index_at(400.0 + 40.0 * std::f64::consts::FRAC_PI_4);
        let (le, ln) = p.left(i);
        let (x, y) = (p.east[i], p.north[i]);
        let road = |line| SideRoad {
            line,
            width: 5.0,
            surface: Surface::Asphalt,
            source: 0,
        };
        let side = [
            road(vec![(x, y), (x - le * 40.0, y - ln * 40.0)]),
            road(vec![(200.0, 0.0), (200.0, -40.0)]),
        ];
        let m = mirrors(&p, &side, 100.0, |_, _| 99.65);
        assert_eq!(m.len(), 1);
        let q = &m[0];
        // Inside the bend (left of the road), facing back across it.
        let lateral = (q.pos[0] as f64 - x) * le + (q.pos[1] as f64 - y) * ln;
        assert!((lateral - (3.0 + VERGE * 0.75)).abs() < 0.01, "{lateral}");
        let face = (q.heading as f64).sin_cos();
        assert!(face.1 * -le + face.0 * -ln > 0.9);
    }

    #[test]
    fn lamps_light_the_villages_only() {
        let p = stage();
        let lamps = lamps(
            &p,
            100.0,
            |e, n| n.abs() < 1.0 && (100.0..250.0).contains(&e),
            |_| false,
        );
        assert!((5..=6).contains(&lamps.len()), "{}", lamps.len());
        // On the right, the arm towards the road (local +x points away: south).
        assert!(lamps.iter().all(|q| q.pos[1] < -3.0 && q.heading.sin() < -0.99));
        assert!(
            super::lamps(&p, 100.0, |e, _| (100.0..130.0).contains(&e), |_| false).is_empty(),
            "too short a village"
        );
        // On a footway: on top of it, near its back.
        let on = super::lamps(&p, 100.0, |e, n| n.abs() < 1.0 && (100.0..250.0).contains(&e), |_| true);
        assert!(
            on.iter()
                .all(|q| (q.pos[2] - crate::sidewalks::KERB_HEIGHT as f32).abs() < 1e-4)
        );
        assert!(
            on.iter()
                .all(|q| (q.pos[1] + 3.0 + crate::sidewalks::FOOTWAY_WIDTH as f32 - 0.3).abs() < 0.01)
        );
    }

    #[test]
    fn rocks_gather_on_steep_ground_and_only_small_ones_near_the_verge() {
        let p = stage();
        let flat = scatter(&p, 100.0, |_, _| 100.0, |_, _| true);
        let steep = scatter(&p, 100.0, |e, n| 100.0 + e + n, |_, _| true);
        let rocks = |v: &[Prop]| v.iter().filter(|q| q.kind == PropKind::Rock).count() as f64 / v.len() as f64;
        assert!(flat.len() > 100);
        assert!(
            rocks(&flat) < 0.45 && rocks(&steep) > 0.6,
            "{} {}",
            rocks(&flat),
            rocks(&steep)
        );
        for q in &flat {
            let i = p.index_at(q.pos[0].clamp(0.0, 400.0) as f64);
            if q.pos[0] < 390.0 && (q.pos[1].abs() as f64) < p.width[i] / 2.0 + VERGE + BIG_ROCK_OUT_M {
                assert!(q.kind != PropKind::Rock || q.length <= 0.6);
            }
            assert!((q.pos[1].abs() as f64) >= 3.0 + VERGE + SCATTER_IN_M - 0.01 || q.pos[0] > 390.0);
        }
        assert!(scatter(&p, 100.0, |_, _| 100.0, |_, _| false).is_empty());
        assert_eq!(
            flat,
            scatter(&p, 100.0, |_, _| 100.0, |_, _| true),
            "the same every time"
        );
    }

    #[test]
    fn posts_rocks_and_shrubs_become_meshes() {
        let p = stage();
        let mut props = marker_posts(&p, 100.0, |_, _| false, &[]);
        props.extend(scatter(&p, 100.0, |_, _| 100.0, |_, _| true));
        let ms = meshes(&props);
        for style in 0..3u8 {
            assert!(
                ms.iter().any(|m| m.style == style && m.kind == Kind::Prop),
                "style {style}"
            );
        }
        let rocks = props.iter().filter(|q| q.kind == PropKind::Rock).count();
        let tris: usize = ms.iter().filter(|m| m.style == 1).map(|m| m.triangles.len()).sum();
        assert_eq!(tris, rocks * 18);
    }

    #[test]
    fn a_rock_is_closed_and_faces_out() {
        let mut m = Mesh::new("r", Kind::Prop);
        rock(&mut m, 0.0, 0.0, 0.0, 0.3, 1.0, 7);
        assert_eq!(m.triangles.len(), 18);
        let mid = [0.0f32, 0.0, 0.4];
        let mut volume = 0.0f32;
        for t in &m.triangles {
            let v = t.map(|i| m.positions[i as usize]);
            let (a, b) = (
                [0, 1, 2].map(|k| v[1][k] - v[0][k]),
                [0, 1, 2].map(|k| v[2][k] - v[0][k]),
            );
            let n = [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ];
            let c = [0, 1, 2].map(|k| (v[0][k] + v[1][k] + v[2][k]) / 3.0 - mid[k]);
            assert!(n[0] * c[0] + n[1] * c[1] + n[2] * c[2] > 0.0, "a face looks in: {v:?}");
            // Signed volume against the origin: positive for a closed, outward-facing body.
            volume += (v[0][0] * (v[1][1] * v[2][2] - v[1][2] * v[2][1])
                - v[0][1] * (v[1][0] * v[2][2] - v[1][2] * v[2][0])
                + v[0][2] * (v[1][0] * v[2][1] - v[1][1] * v[2][0]))
                / 6.0;
        }
        assert!(volume > 0.1, "{volume}");
    }
}
