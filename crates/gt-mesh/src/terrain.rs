//! The ground around the road: a regular grid out to `reach` metres from the centreline, shaped so
//! the road always sits on it.
//!
//! The terrain is continuous under the road and the road is laid on top, rather than cut in. That
//! way there are no seams where a car could fall through: under the road and out to a few metres
//! past the verge the ground is held just below the road, then eases into the DEM over `RAMP` metres
//! (cuttings and embankments). The grid triangles that span the road only have corners inside that
//! held band, so none can poke through the asphalt.

use crate::mesh::Mesh;
use crate::profile::Profile;
use crate::to_ac;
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
            base + (dem - base) * t
        }
        None => dem,
    }
}

/// Terrain meshes (`1GRASS_T###`, material `terrain`) covering everything within `reach` metres of the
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
            let mut m = Mesh::new(format!("1GRASS_T{:03}", meshes.len()), "terrain");
            let mut vid: HashMap<(usize, usize), u32> = HashMap::new();
            let mut vertex = |m: &mut Mesh, x: usize, y: usize| -> u32 {
                *vid.entry((x, y)).or_insert_with(|| {
                    let (e, n) = (origin_e + x as f64 * SPACING, origin_n + y as f64 * SPACING);
                    let h = ground_height(p, &idx, e, n, dem(e, n));
                    m.push_vertex(to_ac(e, n, h - h_ref), [(e / 8.0) as f32, (n / 8.0) as f32])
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

#[cfg(test)]
mod tests {
    use super::*;

    fn straight(len: usize) -> Profile {
        let pts = vec![(0.0, 0.0), (len as f64, 0.0)];
        Profile::build(&pts, &[6.0], |_, _| 50.0)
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
    fn terrain_stays_under_the_road_in_a_cutting() {
        // The DEM is a steep hillside rising 1 m per metre northwards: a deep cut at the road.
        let p = straight(200);
        let meshes = terrain_meshes(&p, 100.0, 0.0, |_, n| 50.0 + n.max(0.0));
        let mut checked = 0;
        for m in &meshes {
            assert!(m.positions.len() <= crate::mesh::MAX_VERTICES);
            for t in &m.triangles {
                let v = t.map(|i| m.positions[i as usize]);
                // Triangles whose plan footprint includes part of the road (|north| <= 3, AC z = -north).
                let zs = v.map(|q| q[2]);
                let (lo, hi) = (
                    zs.iter().cloned().fold(f32::MAX, f32::min),
                    zs.iter().cloned().fold(f32::MIN, f32::max),
                );
                if lo <= 3.0 && hi >= -3.0 && v.iter().all(|q| q[0] > 10.0 && q[0] < 190.0) {
                    assert!(v.iter().all(|q| q[1] < 50.0 - 0.3), "{v:?}");
                    checked += 1;
                }
            }
        }
        assert!(checked > 50, "{checked}");
    }
}
