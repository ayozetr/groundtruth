//! The ground around the road: a regular grid out to `reach` metres from the centreline, shaped so
//! the road always sits on it.
//!
//! The terrain is continuous under the road and the road is laid on top, rather than cut in. That
//! way there are no seams where a car could fall through: under the road and out to a few metres
//! past the verge the ground is held just below the road, then eases into the DEM over `RAMP` metres
//! (cuttings and embankments). The grid triangles that span the road only have corners inside that
//! held band, so none can poke through the asphalt.

use crate::local;
use crate::mesh::{Kind, Mesh};
use crate::profile::Profile;
use std::collections::HashMap;

/// Grid spacing in metres.
pub const SPACING: f64 = 4.0;
/// How far below the road's edge the ground under it is held.
pub const SINK: f64 = 0.35;
/// The held band reaches this far past the road's edge: more than a grid cell's diagonal (5.7 m), so
/// every triangle touching the road has all its corners in the band.
pub const FLAT_OUT: f64 = 6.0;
/// Over this distance past the band the ground eases from the road's level to the DEM's.
pub const RAMP: f64 = 40.0;
/// Quads per side of a terrain mesh: 65 x 65 vertices stays far under KN5's 65,535.
const TILE: usize = 64;

/// Stations bucketed on a grid, to find the nearest one to a point quickly.
pub struct StationIndex<'a> {
    profile: &'a Profile,
    cell: f64,
    buckets: HashMap<(i64, i64), Vec<u32>>,
}

impl<'a> StationIndex<'a> {
    pub fn new(profile: &'a Profile) -> Self {
        let cell = 10.0;
        let mut buckets: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
        for i in 0..profile.len() {
            let k = (
                (profile.east[i] / cell).floor() as i64,
                (profile.north[i] / cell).floor() as i64,
            );
            buckets.entry(k).or_default().push(i as u32);
        }
        Self { profile, cell, buckets }
    }

    /// The nearest station within `max_r` metres, and its distance.
    pub fn nearest(&self, e: f64, n: f64, max_r: f64) -> Option<(usize, f64)> {
        let r = (max_r / self.cell).ceil() as i64;
        let (ce, cn) = ((e / self.cell).floor() as i64, (n / self.cell).floor() as i64);
        let mut best: Option<(usize, f64)> = None;
        for de in -r..=r {
            for dn in -r..=r {
                if let Some(v) = self.buckets.get(&(ce + de, cn + dn)) {
                    for &i in v {
                        let i = i as usize;
                        let d2 = (self.profile.east[i] - e).powi(2) + (self.profile.north[i] - n).powi(2);
                        if d2 <= max_r * max_r && best.is_none_or(|(_, b)| d2 < b) {
                            best = Some((i, d2));
                        }
                    }
                }
            }
        }
        best.map(|(i, d2)| (i, d2.sqrt()))
    }
}

fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The ground's height at (e, n), given the DEM's `dem` there.
pub fn ground_height(p: &Profile, idx: &StationIndex, e: f64, n: f64, dem: f64) -> f64 {
    let max_half = p.width.iter().cloned().fold(0.0, f64::max) / 2.0;
    match idx.nearest(e, n, max_half + FLAT_OUT + RAMP) {
        Some((i, d)) => {
            let base = p.height[i] - SINK;
            let t = smoothstep((d - p.width[i] / 2.0 - FLAT_OUT) / RAMP);
            let held = base + (dem - base) * t;
            match p.structure[i] {
                // A bridge leaves the valley under it as it is; only ground that would rise into
                // the deck is held down.
                crate::profile::Structure::Bridge => held.min(dem),
                // A tunnel leaves the hill over it as it is, where there's enough of it over the
                // tube; nearer its mouths the road runs in a cutting.
                crate::profile::Structure::Tunnel if dem - p.height[i] >= crate::bridges::TUNNEL_COVER_M => dem,
                _ => held,
            }
        }
        None => dem,
    }
}

/// Terrain meshes (`terrain_###`) covering everything within `reach` metres of the
/// centreline. `dem(e, n)` is the raw elevation; `h_ref` is subtracted from every height.
pub fn terrain_meshes(p: &Profile, reach: f64, h_ref: f64, dem: impl Fn(f64, f64) -> f64) -> Vec<Mesh> {
    let idx = StationIndex::new(p);
    let (mut e0, mut n0, mut e1, mut n1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for i in 0..p.len() {
        e0 = e0.min(p.east[i]);
        e1 = e1.max(p.east[i]);
        n0 = n0.min(p.north[i]);
        n1 = n1.max(p.north[i]);
    }
    let origin_e = ((e0 - reach) / SPACING).floor() * SPACING;
    let origin_n = ((n0 - reach) / SPACING).floor() * SPACING;
    let cols = (((e1 + reach) - origin_e) / SPACING).ceil() as usize;
    let rows = (((n1 + reach) - origin_n) / SPACING).ceil() as usize;

    // Which quads are within reach: a coarse raster stamped from every 4th station.
    let coarse = 16.0;
    let (cc, cr) = (
        (cols as f64 * SPACING / coarse).ceil() as usize + 1,
        (rows as f64 * SPACING / coarse).ceil() as usize + 1,
    );
    let mut near = vec![false; cc * cr];
    let rad = (reach / coarse).ceil() as i64 + 1;
    for i in (0..p.len()).step_by(4) {
        let (ce, cn) = (
            ((p.east[i] - origin_e) / coarse) as i64,
            ((p.north[i] - origin_n) / coarse) as i64,
        );
        for dn in -rad..=rad {
            for de in -rad..=rad {
                let (x, y) = (ce + de, cn + dn);
                if x < 0 || y < 0 || x as usize >= cc || y as usize >= cr {
                    continue;
                }
                let (cx, cy) = (
                    origin_e + (x as f64 + 0.5) * coarse,
                    origin_n + (y as f64 + 0.5) * coarse,
                );
                if (cx - p.east[i]).powi(2) + (cy - p.north[i]).powi(2) <= reach * reach {
                    near[y as usize * cc + x as usize] = true;
                }
            }
        }
    }
    let quad_in = |x: usize, y: usize| {
        let (cx, cy) = ((x as f64 + 0.5) * SPACING, (y as f64 + 0.5) * SPACING);
        near[(cy / coarse) as usize * cc + (cx / coarse) as usize]
    };

    let mut meshes = Vec::new();
    for ty in (0..rows).step_by(TILE) {
        for tx in (0..cols).step_by(TILE) {
            let mut m = Mesh::new(format!("terrain_{:03}", meshes.len()), Kind::Terrain);
            let mut vid: HashMap<(usize, usize), u32> = HashMap::new();
            let mut vertex = |m: &mut Mesh, x: usize, y: usize| -> u32 {
                *vid.entry((x, y)).or_insert_with(|| {
                    let (e, n) = (origin_e + x as f64 * SPACING, origin_n + y as f64 * SPACING);
                    let h = ground_height(p, &idx, e, n, dem(e, n));
                    m.push_vertex(local(e, n, h - h_ref), [(e / 8.0) as f32, (n / 8.0) as f32])
                })
            };
            for y in ty..(ty + TILE).min(rows) {
                for x in tx..(tx + TILE).min(cols) {
                    if !quad_in(x, y) {
                        continue;
                    }
                    let a = vertex(&mut m, x, y);
                    let b = vertex(&mut m, x + 1, y);
                    let c = vertex(&mut m, x + 1, y + 1);
                    let d = vertex(&mut m, x, y + 1);
                    if into_tunnel(p, &idx, &m, [a, b, c, d], h_ref) {
                        continue;
                    }
                    m.push_quad(a, b, c, d);
                }
            }
            if !m.is_empty() {
                m.compute_normals();
                meshes.push(m);
            }
        }
    }
    meshes
}

/// Whether a ground quad (its corners) at a tunnel's mouth reaches from below the tube's crown to
/// above it, over the tunnel: a slope that would close the mouth. The portal stands in its place.
fn into_tunnel(p: &Profile, idx: &StationIndex, m: &Mesh, q: [u32; 4], h_ref: f64) -> bool {
    use crate::bridges::{PORTAL_HALF_M, TUBE_CROWN_M};
    let corners = q.map(|v| m.positions[v as usize]);
    let (ce, cn) = (
        corners.iter().map(|c| c[0] as f64).sum::<f64>() / 4.0,
        corners.iter().map(|c| c[1] as f64).sum::<f64>() / 4.0,
    );
    let max_half = p.width.iter().cloned().fold(0.0, f64::max) / 2.0;
    let Some((i, d)) = idx.nearest(ce, cn, max_half + PORTAL_HALF_M) else {
        return false;
    };
    if p.structure[i] != crate::profile::Structure::Tunnel || d > p.width[i] / 2.0 + PORTAL_HALF_M {
        return false;
    }
    let crown = p.height[i] - h_ref + TUBE_CROWN_M;
    let (lo, hi) = corners.iter().fold((f64::MAX, f64::MIN), |(lo, hi), c| {
        (lo.min(c[2] as f64), hi.max(c[2] as f64))
    });
    lo < crown + 0.5 && hi > crown
}

/// The far ground: out to this from the route, so the world doesn't end at the modelled ground's
/// edge (the sky showing past it, or no sea beside a coast road).
pub const FAR_M: f64 = 3000.0;
/// Its grid, coarse: it is only ever seen from afar.
const FAR_SPACING: f64 = 32.0;
/// Its quads per tile side (a tile is about 1 km).
const FAR_TILE: usize = 32;
/// It starts this far inside the modelled ground's edge and lies this far below the DEM, so it
/// hides under the modelled ground where they overlap.
const FAR_OVERLAP: f64 = 40.0;
const FAR_SINK: f64 = 1.0;

/// `far_###` meshes: the ground from `reach - FAR_OVERLAP` out to `far` around the route, straight
/// from the DEM (no road shaping), sunk a little. Kind `Terrain`, style 2: seen, not solid.
pub fn far_terrain(p: &Profile, reach: f64, far: f64, h_ref: f64, dem: impl Fn(f64, f64) -> f64) -> Vec<Mesh> {
    let (mut e0, mut n0, mut e1, mut n1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for i in 0..p.len() {
        e0 = e0.min(p.east[i]);
        e1 = e1.max(p.east[i]);
        n0 = n0.min(p.north[i]);
        n1 = n1.max(p.north[i]);
    }
    let origin_e = ((e0 - far) / FAR_SPACING).floor() * FAR_SPACING;
    let origin_n = ((n0 - far) / FAR_SPACING).floor() * FAR_SPACING;
    let cols = (((e1 + far) - origin_e) / FAR_SPACING).ceil() as usize;
    let rows = (((n1 + far) - origin_n) / FAR_SPACING).ceil() as usize;
    // Quads whose centre is within `reach - FAR_OVERLAP` of the route belong to the modelled
    // ground: stamped from the stations every half cell.
    let inner = (reach - FAR_OVERLAP).max(0.0);
    let mut taken = vec![false; cols * rows];
    let rad = (inner / FAR_SPACING).ceil() as i64 + 1;
    let mut last: Option<(f64, f64)> = None;
    for i in 0..p.len() {
        if last.is_some_and(|(e, n)| (p.east[i] - e).hypot(p.north[i] - n) < FAR_SPACING / 2.0) && i + 1 < p.len() {
            continue;
        }
        last = Some((p.east[i], p.north[i]));
        let (ce, cn) = (
            ((p.east[i] - origin_e) / FAR_SPACING) as i64,
            ((p.north[i] - origin_n) / FAR_SPACING) as i64,
        );
        for dn in -rad..=rad {
            for de in -rad..=rad {
                let (x, y) = (ce + de, cn + dn);
                if x < 0 || y < 0 || x as usize >= cols || y as usize >= rows {
                    continue;
                }
                let (cx, cy) = (
                    origin_e + (x as f64 + 0.5) * FAR_SPACING,
                    origin_n + (y as f64 + 0.5) * FAR_SPACING,
                );
                if (cx - p.east[i]).hypot(cy - p.north[i]) <= inner {
                    taken[y as usize * cols + x as usize] = true;
                }
            }
        }
    }
    let mut meshes = Vec::new();
    for ty in (0..rows).step_by(FAR_TILE) {
        for tx in (0..cols).step_by(FAR_TILE) {
            let mut m = Mesh::new(format!("far_{:03}", meshes.len()), Kind::Terrain);
            m.style = 2;
            let mut vid: HashMap<(usize, usize), u32> = HashMap::new();
            let mut vertex = |m: &mut Mesh, x: usize, y: usize| -> u32 {
                *vid.entry((x, y)).or_insert_with(|| {
                    let (e, n) = (origin_e + x as f64 * FAR_SPACING, origin_n + y as f64 * FAR_SPACING);
                    m.push_vertex(
                        local(e, n, dem(e, n) - FAR_SINK - h_ref),
                        [(e / 64.0) as f32, (n / 64.0) as f32],
                    )
                })
            };
            for y in ty..(ty + FAR_TILE).min(rows) {
                for x in tx..(tx + FAR_TILE).min(cols) {
                    if taken[y * cols + x] {
                        continue;
                    }
                    let a = vertex(&mut m, x, y);
                    let b = vertex(&mut m, x + 1, y);
                    let c = vertex(&mut m, x + 1, y + 1);
                    let d = vertex(&mut m, x, y + 1);
                    m.push_quad(a, b, c, d);
                }
            }
            if !m.is_empty() {
                m.compute_normals();
                m.cast_shadows = false;
                meshes.push(m);
            }
        }
    }
    meshes
}

/// The banks the road makes (cuttings and embankments, within its held band and ramp) get no photo
/// when steeper than this: the photo there shows the slope before the road cut it, a few pixels
/// stretched down the whole bank.
pub const PHOTO_MAX_SLOPE_DEG: f64 = 35.0;
/// Natural slopes keep their photo up to this: stretched less than two to one, it still reads as
/// the hillside it is (a mountain's flanks are often 35 to 50 degrees).
pub const PHOTO_MAX_NATURAL_SLOPE_DEG: f64 = 60.0;

/// The steepest a face at (e, n) may be and keep its photo: `PHOTO_MAX_SLOPE_DEG` where the road
/// shaped the ground, `PHOTO_MAX_NATURAL_SLOPE_DEG` beyond.
pub fn photo_max_slope(p: &Profile, idx: &StationIndex, e: f64, n: f64) -> f64 {
    let max_half = p.width.iter().cloned().fold(0.0, f64::max) / 2.0;
    match idx.nearest(e, n, max_half + FLAT_OUT + RAMP) {
        Some((i, d)) if d <= p.width[i] / 2.0 + FLAT_OUT + RAMP => PHOTO_MAX_SLOPE_DEG,
        _ => PHOTO_MAX_NATURAL_SLOPE_DEG,
    }
}

/// Splits off a photo-draped terrain tile's faces steeper than `max_deg(e, n)` (at the face's
/// middle) into a mesh of their own, named `<name>_steep`, with no image (the kind's own
/// world-projected look). The tile keeps the rest. Vertices are copied as they are, so the two
/// still meet exactly.
pub fn split_steep(m: &mut Mesh, max_deg: impl Fn(f64, f64) -> f64) -> Option<Mesh> {
    // The far ground is coarse and seen from afar: left whole.
    if m.style == 2 {
        return None;
    }
    let steep = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| m.positions[i as usize].map(f64::from));
        let min_up = max_deg((a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0)
            .to_radians()
            .cos();
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        len > 0.0 && n[2] / len < min_up
    };
    let (out, keep): (Vec<[u32; 3]>, Vec<[u32; 3]>) = m.triangles.iter().partition(|t| steep(t));
    if out.is_empty() {
        return None;
    }
    let mut s = Mesh::new(format!("{}_steep", m.name), m.kind);
    s.surface = m.surface;
    s.renderable = m.renderable;
    s.cast_shadows = m.cast_shadows;
    s.view_distance = m.view_distance;
    // A bank: exporters with a look for bare earth use it.
    s.style = 1;
    let mut map = std::collections::HashMap::new();
    for t in &out {
        let tri = t.map(|i| {
            *map.entry(i).or_insert_with(|| {
                let k = i as usize;
                let v = s.push_vertex(m.positions[k], m.uvs.get(k).copied().unwrap_or([0.0, 0.0]));
                s.normals[v as usize] = m.normals[k];
                v
            })
        });
        s.triangles.push(tri);
    }
    m.triangles = keep;
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_far_ground_rings_the_modelled_one_and_is_not_solid() {
        let p = Profile::build(&[(0.0, 0.0), (400.0, 0.0)], &[6.0], |_, _| 100.0);
        let far = far_terrain(&p, 250.0, 1000.0, 100.0, |_, _| 50.0);
        assert!(!far.is_empty());
        assert!(
            far.iter()
                .all(|m| m.kind == Kind::Terrain && m.style == 2 && m.name.starts_with("far_"))
        );
        // Nothing near the road (the modelled ground is there); out to about 1 km.
        let mut max_r: f32 = 0.0;
        for m in &far {
            for t in &m.triangles {
                let c = t.iter().fold([0.0f32; 3], |a, &i| {
                    let q = m.positions[i as usize];
                    [a[0] + q[0] / 3.0, a[1] + q[1] / 3.0, a[2] + q[2] / 3.0]
                });
                let d = if c[0] < 0.0 {
                    c[0].hypot(c[1])
                } else if c[0] > 400.0 {
                    (c[0] - 400.0).hypot(c[1])
                } else {
                    c[1].abs()
                };
                assert!(d > 250.0 - 40.0 - 32.0, "a far quad at {d} m from the road");
                max_r = max_r.max(d);
                // DEM height, sunk, with h_ref off.
                assert!((c[2] - (50.0 - 1.0 - 100.0)).abs() < 1e-3);
            }
        }
        assert!(max_r > 900.0, "{max_r}");
        // Not split into banks.
        let mut m = far[0].clone();
        assert!(split_steep(&mut m, |_, _| PHOTO_MAX_SLOPE_DEG).is_none());
    }

    #[test]
    fn steep_faces_lose_the_photo_and_flat_ones_keep_it() {
        // A flat square and, beside it, a 60 degree bank.
        let mut m = Mesh::new("terrain_000", Kind::Terrain);
        let v: Vec<u32> = [
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [10.0, 10.0, 0.0],
            [0.0, 10.0, 0.0],
            [10.0, 20.0, 17.3],
            [0.0, 20.0, 17.3],
        ]
        .iter()
        .map(|p| m.push_vertex(*p, [0.5, 0.5]))
        .collect();
        m.push_quad(v[0], v[1], v[2], v[3]);
        m.push_quad(v[3], v[2], v[4], v[5]);
        m.compute_normals();
        m.image = Some(4);
        let steep = split_steep(&mut m, |_, _| PHOTO_MAX_SLOPE_DEG).expect("a bank");
        assert_eq!((m.triangles.len(), steep.triangles.len()), (2, 2));
        assert_eq!(
            (steep.image, steep.kind, steep.name.as_str()),
            (None, Kind::Terrain, "terrain_000_steep")
        );
        assert_eq!(steep.positions.len(), 4, "only the bank's own vertices");
        assert_eq!(steep.style, 1, "marked as a bank");
        // Flat ground alone: nothing split off.
        let mut flat = Mesh::new("t", Kind::Terrain);
        let f: Vec<u32> = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]]
            .iter()
            .map(|p| flat.push_vertex(*p, [0.0, 0.0]))
            .collect();
        flat.triangles.push([f[0], f[1], f[2]]);
        assert!(split_steep(&mut flat, |_, _| PHOTO_MAX_SLOPE_DEG).is_none());
    }

    fn straight(len: usize) -> Profile {
        let pts = vec![(0.0, 0.0), (len as f64, 0.0)];
        Profile::build(&pts, &[6.0], |_, _| 50.0)
    }

    #[test]
    fn only_the_roads_own_banks_lose_their_photo_at_35_degrees() {
        let p = straight(300);
        let idx = StationIndex::new(&p);
        assert_eq!(
            photo_max_slope(&p, &idx, 150.0, 3.0 + FLAT_OUT + 10.0),
            PHOTO_MAX_SLOPE_DEG
        );
        assert_eq!(
            photo_max_slope(&p, &idx, 150.0, 3.0 + FLAT_OUT + RAMP + 5.0),
            PHOTO_MAX_NATURAL_SLOPE_DEG
        );
        // A 45 degree hillside far out keeps its photo; the same slope by the road doesn't.
        let mut m = Mesh::new("terrain_000", Kind::Terrain);
        for (y0, k) in [(100.0f32, 0u32), (5.0, 3)] {
            m.push_vertex([0.0, y0, 0.0], [0.0; 2]);
            m.push_vertex([4.0, y0, 0.0], [0.0; 2]);
            m.push_vertex([4.0, y0 + 4.0, 4.0], [0.0; 2]);
            m.triangles.push([k, k + 1, k + 2]);
        }
        m.compute_normals();
        m.image = Some(0);
        let steep = split_steep(&mut m, |e, n| photo_max_slope(&p, &idx, e, n)).expect("the road's bank");
        assert_eq!((m.triangles.len(), steep.triangles.len()), (1, 1));
        assert!(steep.positions.iter().all(|q| q[1] < 20.0));
    }

    #[test]
    fn ground_is_held_under_the_road_and_reaches_the_dem_far_out() {
        let p = straight(300);
        let idx = StationIndex::new(&p);
        assert!((ground_height(&p, &idx, 150.0, 0.0, 80.0) - (50.0 - SINK)).abs() < 1e-9);
        assert!((ground_height(&p, &idx, 150.0, 3.0 + FLAT_OUT, 80.0) - (50.0 - SINK)).abs() < 1e-9);
        assert!((ground_height(&p, &idx, 150.0, 3.0 + FLAT_OUT + RAMP + 1.0, 80.0) - 80.0).abs() < 1e-9);
    }

    #[test]
    fn the_valley_under_a_bridge_is_left_as_it_is() {
        let dem = |e: f64, _: f64| if (100.0..200.0).contains(&e) { 20.0 } else { 50.0 };
        let mut p = Profile::build(&[(0.0, 0.0), (90.0, 0.0), (210.0, 0.0), (300.0, 0.0)], &[6.0; 3], dem);
        p.level_structures(
            &[
                crate::profile::Structure::Ground,
                crate::profile::Structure::Bridge,
                crate::profile::Structure::Ground,
            ],
            dem,
        );
        let idx = StationIndex::new(&p);
        assert!((ground_height(&p, &idx, 150.0, 0.0, 20.0) - 20.0).abs() < 1e-9);
        // Ground that would rise into the deck is still held under it.
        assert!(ground_height(&p, &idx, 150.0, 0.0, 70.0) <= 50.0 - SINK + 1e-6);
    }

    #[test]
    fn terrain_stays_under_the_road_in_a_cutting() {
        // The DEM is a steep hillside rising 1 m per metre northwards: a deep cut at the road.
        let p = straight(200);
        let meshes = terrain_meshes(&p, 100.0, 0.0, |_, n| 50.0 + n.max(0.0));
        let mut checked = 0;
        for m in &meshes {
            assert!(m.positions.len() <= crate::mesh::MAX_VERTICES);
            for t in &m.triangles {
                let v = t.map(|i| m.positions[i as usize]);
                // Triangles whose plan footprint includes part of the road (|north| <= 3).
                let zs = v.map(|q| q[1]);
                let (lo, hi) = (
                    zs.iter().cloned().fold(f32::MAX, f32::min),
                    zs.iter().cloned().fold(f32::MIN, f32::max),
                );
                if lo <= 3.0 && hi >= -3.0 && v.iter().all(|q| q[0] > 10.0 && q[0] < 190.0) {
                    assert!(v.iter().all(|q| q[2] < 50.0 - 0.3), "{v:?}");
                    checked += 1;
                }
            }
        }
        assert!(checked > 50, "{checked}");
    }
}
