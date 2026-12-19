//! The road's centreline sampled every metre: plan position, height, width, heading, curvature
//! and surface.
//!
//! OSM draws a road as straight segments with corners at its nodes, and a DEM has steps between its
//! samples (Copernicus, a surface model, also catches trees and buildings). Both are smoothed along
//! the road, which is what a real road's alignment and vertical profile look like.

use crate::surface::Surface;

/// Metres between stations.
pub const STEP: f64 = 1.0;
/// Plan smoothing (Gaussian sigma, metres): rounds OSM's corners without cutting real bends much.
pub const PLAN_SIGMA: f64 = 4.0;
/// Height smoothing: enough to take out 30 m DEM steps and most canopy bumps.
pub const HEIGHT_SIGMA: f64 = 15.0;
/// Width changes are eased over this distance instead of stepping where an OSM way ends.
pub const WIDTH_SIGMA: f64 = 20.0;

#[derive(Debug, Clone)]
pub struct Profile {
    /// Distance along the road of each station, 0, STEP, 2 STEP...
    pub s: Vec<f64>,
    pub east: Vec<f64>,
    pub north: Vec<f64>,
    pub height: Vec<f64>,
    pub width: Vec<f64>,
    /// Unit heading (east, north).
    pub tangent: Vec<(f64, f64)>,
    /// Signed curvature, 1/m: positive turning left.
    pub curvature: Vec<f64>,
    /// The input segment each station lies on (index into the points given to `build`).
    pub segment: Vec<usize>,
    /// What the road is made of at each station; asphalt until `set_surfaces`.
    pub surface: Vec<Surface>,
    /// What carries the road at each station; the ground until `level_structures`.
    pub structure: Vec<Structure>,
}

/// What carries the road: the ground, a bridge over it, or a tunnel through it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Structure {
    #[default]
    Ground,
    Bridge,
    Tunnel,
}

/// A bridge or tunnel is levelled between the ground this far beyond each of its ends: an abutment
/// or a portal sits on solid ground, where the DEM is right about the road.
pub const STRUCTURE_ANCHOR_M: f64 = 6.0;

/// Runs of one surface shorter than this join their longer neighbour, so a short culvert or an
/// untagged bridge doesn't make a sliver of another surface.
pub const MIN_SURFACE_RUN_M: f64 = 50.0;

impl Profile {
    /// `points` in the local frame (east, north), with `segment_width[i]` the width between points i and i+1.
    /// `height(east, north)` reads the DEM.
    pub fn build(points: &[(f64, f64)], segment_width: &[f64], height: impl Fn(f64, f64) -> f64) -> Self {
        assert!(points.len() >= 2 && segment_width.len() == points.len() - 1);
        let mut s = Vec::new();
        let (mut east, mut north, mut width, mut segment) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut cum = 0.0;
        let mut next = 0.0;
        for (i, w) in points.windows(2).enumerate() {
            let ((e0, n0), (e1, n1)) = (w[0], w[1]);
            let len = ((e1 - e0).powi(2) + (n1 - n0).powi(2)).sqrt();
            while next <= cum + len {
                let t = if len > 0.0 { (next - cum) / len } else { 0.0 };
                s.push(next);
                east.push(e0 + (e1 - e0) * t);
                north.push(n0 + (n1 - n0) * t);
                width.push(segment_width[i]);
                segment.push(i);
                next += STEP;
            }
            cum += len;
        }
        let east = smooth(&east, PLAN_SIGMA / STEP);
        let north = smooth(&north, PLAN_SIGMA / STEP);
        let width = smooth(&width, WIDTH_SIGMA / STEP);
        let raw_h: Vec<f64> = east.iter().zip(&north).map(|(e, n)| height(*e, *n)).collect();
        let height = smooth(&raw_h, HEIGHT_SIGMA / STEP);

        let n = s.len();
        let tangent: Vec<(f64, f64)> = (0..n)
            .map(|i| {
                let (a, b) = (i.saturating_sub(1), (i + 1).min(n - 1));
                let (de, dn) = (east[b] - east[a], north[b] - north[a]);
                let l = (de * de + dn * dn).sqrt().max(1e-9);
                (de / l, dn / l)
            })
            .collect();
        let heading: Vec<f64> = tangent.iter().map(|(e, n)| n.atan2(*e)).collect();
        let mut curvature = vec![0.0; n];
        for i in 1..n.saturating_sub(1) {
            let mut d = heading[i + 1] - heading[i - 1];
            while d > std::f64::consts::PI {
                d -= 2.0 * std::f64::consts::PI;
            }
            while d < -std::f64::consts::PI {
                d += 2.0 * std::f64::consts::PI;
            }
            curvature[i] = d / (2.0 * STEP);
        }
        let curvature = smooth(&curvature, 3.0 / STEP);
        // Recompute the distances along the smoothed line, which is a little shorter than OSM's corners.
        let mut s2 = vec![0.0; n];
        for i in 1..n {
            s2[i] = s2[i - 1] + ((east[i] - east[i - 1]).powi(2) + (north[i] - north[i - 1]).powi(2)).sqrt();
        }
        Self {
            s: s2,
            east,
            north,
            height,
            width,
            tangent,
            curvature,
            surface: vec![Surface::Asphalt; segment.len()],
            structure: vec![Structure::Ground; segment.len()],
            segment,
        }
    }

    /// Marks bridges and tunnels from their input segments and lays the road straight across each,
    /// from the ground at one end to the ground at the other, instead of down into the valley a DEM
    /// has under a bridge (a terrain model has no deck) or over the hill above a tunnel.
    /// `height` is the DEM, as given to `build`.
    pub fn level_structures(&mut self, segment_structure: &[Structure], height: impl Fn(f64, f64) -> f64) {
        self.structure = self.segment.iter().map(|&i| segment_structure[i]).collect();
        if self.structure.iter().all(|s| *s == Structure::Ground) {
            return;
        }
        let n = self.len();
        let mut raw: Vec<f64> = (0..n).map(|i| height(self.east[i], self.north[i])).collect();
        let anchor = (STRUCTURE_ANCHOR_M / STEP).round() as usize;
        for (a, b, _) in self.structure_runs() {
            let i0 = a.saturating_sub(anchor);
            let i1 = (b + anchor).min(n - 1);
            let (h0, h1) = (raw[i0], raw[i1]);
            let span = (self.s[i1] - self.s[i0]).max(1e-9);
            for (i, h) in raw.iter_mut().enumerate().take(i1 + 1).skip(i0) {
                *h = h0 + (h1 - h0) * (self.s[i] - self.s[i0]) / span;
            }
        }
        self.height = smooth(&raw, HEIGHT_SIGMA / STEP);
    }

    /// Runs of bridge or tunnel: (first station, last station, which), in order along the road.
    pub fn structure_runs(&self) -> Vec<(usize, usize, Structure)> {
        let mut runs: Vec<(usize, usize, Structure)> = Vec::new();
        for (i, st) in self.structure.iter().enumerate() {
            if *st == Structure::Ground {
                continue;
            }
            match runs.last_mut() {
                Some(r) if r.2 == *st && r.1 + 1 == i => r.1 = i,
                _ => runs.push((i, i, *st)),
            }
        }
        runs
    }

    pub fn len(&self) -> usize {
        self.s.len()
    }

    pub fn is_empty(&self) -> bool {
        self.s.is_empty()
    }

    pub fn length(&self) -> f64 {
        *self.s.last().unwrap_or(&0.0)
    }

    /// Unit normal pointing to the left of the driving direction, (east, north).
    pub fn left(&self, i: usize) -> (f64, f64) {
        let (te, tn) = self.tangent[i];
        (-tn, te)
    }

    /// The station at or before distance `d` and the fraction of the way to the next one.
    pub fn locate(&self, d: f64) -> (usize, f64) {
        let n = self.s.len();
        let i = self.s.partition_point(|v| *v <= d).clamp(1, n - 1) - 1;
        let span = (self.s[i + 1] - self.s[i]).max(1e-12);
        (i, ((d - self.s[i]) / span).clamp(0.0, 1.0))
    }

    /// Linear interpolation of a per-station value at distance `d`.
    pub fn at(&self, values: &[f64], d: f64) -> f64 {
        let (i, t) = self.locate(d);
        values[i] * (1.0 - t) + values[i + 1] * t
    }

    /// The same road driven the other way: stations in reverse order, distances from the other end,
    /// headings and curvature flipped (a left-hander becomes a right-hander).
    pub fn reversed(&self) -> Self {
        let len = self.length();
        let rev = |v: &Vec<f64>| v.iter().rev().copied().collect::<Vec<f64>>();
        Self {
            s: self.s.iter().rev().map(|s| len - s).collect(),
            east: rev(&self.east),
            north: rev(&self.north),
            height: rev(&self.height),
            width: rev(&self.width),
            tangent: self.tangent.iter().rev().map(|&(e, n)| (-e, -n)).collect(),
            curvature: self.curvature.iter().rev().map(|c| -c).collect(),
            segment: self.segment.iter().rev().copied().collect(),
            surface: self.surface.iter().rev().copied().collect(),
            structure: self.structure.iter().rev().copied().collect(),
        }
    }

    /// Sets each station's surface from its input segment's, then merges runs shorter than
    /// `MIN_SURFACE_RUN_M` into their longer neighbour, shortest first.
    pub fn set_surfaces(&mut self, segment_surface: &[Surface]) {
        self.surface = self.segment.iter().map(|&i| segment_surface[i]).collect();
        loop {
            let runs = self.surface_runs();
            if runs.len() < 2 {
                break;
            }
            let (k, (a, b, _)) = runs
                .iter()
                .enumerate()
                .min_by(|x, y| (x.1.1 - x.1.0).total_cmp(&(y.1.1 - y.1.0)))
                .map(|(k, r)| (k, *r))
                .expect("at least two runs");
            if b - a >= MIN_SURFACE_RUN_M {
                break;
            }
            let longer = match (k.checked_sub(1).map(|j| runs[j]), runs.get(k + 1)) {
                (Some(p), Some(n)) => {
                    if p.1 - p.0 >= n.1 - n.0 {
                        p.2
                    } else {
                        n.2
                    }
                }
                (Some(p), None) => p.2,
                (None, Some(n)) => n.2,
                (None, None) => break,
            };
            for i in 0..self.len() {
                if self.s[i] >= a && self.s[i] <= b {
                    self.surface[i] = longer;
                }
            }
        }
    }

    /// Runs of one surface: (start s, end s, surface), in order along the road.
    pub fn surface_runs(&self) -> Vec<(f64, f64, Surface)> {
        let mut runs: Vec<(f64, f64, Surface)> = Vec::new();
        for i in 0..self.len() {
            match runs.last_mut() {
                Some(r) if r.2 == self.surface[i] => r.1 = self.s[i],
                _ => runs.push((self.s[i], self.s[i], self.surface[i])),
            }
        }
        runs
    }

    /// Height of the crown above the road's edge at station `i`.
    pub fn crown_height(&self, i: usize) -> f64 {
        self.surface[i].crown() * self.width[i] / 2.0
    }

    /// Index of the station nearest to distance `d` along the road.
    pub fn index_at(&self, d: f64) -> usize {
        match self.s.binary_search_by(|v| v.total_cmp(&d)) {
            Ok(i) => i,
            Err(0) => 0,
            Err(i) if i >= self.s.len() => self.s.len() - 1,
            Err(i) => {
                if d - self.s[i - 1] < self.s[i] - d {
                    i - 1
                } else {
                    i
                }
            }
        }
    }
}

/// Gaussian smoothing with the ends extended by point reflection (2 x0 - x_k), which keeps a straight
/// line straight and the end points where they are.
pub fn smooth(v: &[f64], sigma: f64) -> Vec<f64> {
    let n = v.len();
    if n < 3 || sigma <= 0.0 {
        return v.to_vec();
    }
    let r = (3.0 * sigma).ceil() as isize;
    let kernel: Vec<f64> = (-r..=r)
        .map(|k| (-(k as f64).powi(2) / (2.0 * sigma * sigma)).exp())
        .collect();
    let total: f64 = kernel.iter().sum();
    let at = |i: isize| -> f64 {
        let last = n as isize - 1;
        if i < 0 {
            let j = (-i).min(last) as usize;
            2.0 * v[0] - v[j]
        } else if i > last {
            let j = (2 * last - i).max(0) as usize;
            2.0 * v[n - 1] - v[j]
        } else {
            v[i as usize]
        }
    };
    (0..n as isize)
        .map(|i| (-r..=r).zip(&kernel).map(|(k, w)| at(i + k) * w).sum::<f64>() / total)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversing_flips_order_headings_and_bends() {
        let mut pts = vec![(0.0, 0.0), (200.0, 0.0)];
        for k in 1..=90 {
            let a = (k as f64).to_radians();
            pts.push((200.0 + 50.0 * a.sin(), 50.0 - 50.0 * a.cos()));
        }
        pts.push((250.0, 300.0));
        let p = Profile::build(&pts, &vec![6.0; pts.len() - 1], |e, n| e + n);
        let r = p.reversed();
        assert_eq!(r.len(), p.len());
        assert_eq!(r.s[0], 0.0);
        assert!((r.length() - p.length()).abs() < 1e-9);
        assert_eq!(
            (r.east[0], r.north[0]),
            (*p.east.last().unwrap(), *p.north.last().unwrap())
        );
        assert!(r.s.windows(2).all(|w| w[1] > w[0]));
        // A left-hander forward is a right-hander backward, at the same place.
        let k = p.len() / 2;
        assert!((r.curvature[p.len() - 1 - k] + p.curvature[k]).abs() < 1e-12);
        assert_eq!(
            r.tangent[0],
            (-p.tangent.last().unwrap().0, -p.tangent.last().unwrap().1)
        );
        assert!((r.reversed().east[k] - p.east[k]).abs() < 1e-12);
    }

    #[test]
    fn short_surface_runs_join_their_longer_neighbour() {
        // Five segments: 300 m asphalt, 30 m gravel, 200 m asphalt, 400 m dirt, 20 m gravel.
        let pts = [
            (0.0, 0.0),
            (300.0, 0.0),
            (330.0, 0.0),
            (530.0, 0.0),
            (930.0, 0.0),
            (950.0, 0.0),
        ];
        let mut p = Profile::build(&pts, &[6.0; 5], |_, _| 0.0);
        use Surface::*;
        p.set_surfaces(&[Asphalt, Gravel, Asphalt, Dirt, Gravel]);
        let runs: Vec<(i64, Surface)> = p.surface_runs().iter().map(|r| (r.1.round() as i64, r.2)).collect();
        assert_eq!(runs.len(), 2, "{runs:?}");
        assert_eq!(runs[0].1, Asphalt);
        assert_eq!(runs[1].1, Dirt);
        assert!((runs[0].0 - 530).abs() <= 2, "{runs:?}");
        assert!((p.crown_height(800) - 0.045 * 3.0).abs() < 1e-9);
    }

    #[test]
    fn a_bridge_crosses_the_valley_level_instead_of_dipping_into_it() {
        // 600 m east over flat ground at 100 m, with a 40 m deep ravine from 250 to 350 m.
        let dem = |e: f64, _: f64| if (250.0..350.0).contains(&e) { 60.0 } else { 100.0 };
        let pts = [(0.0, 0.0), (240.0, 0.0), (360.0, 0.0), (600.0, 0.0)];
        let mut p = Profile::build(&pts, &[6.0; 3], dem);
        assert!(p.height[p.index_at(300.0)] < 80.0, "the DEM dips");
        p.level_structures(&[Structure::Ground, Structure::Bridge, Structure::Ground], dem);
        assert!(p.height.iter().all(|h| (h - 100.0).abs() < 1e-6), "level all the way");
        let runs = p.structure_runs();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].2, Structure::Bridge);
        assert!((p.s[runs[0].0] - 240.0).abs() < 2.0 && (p.s[runs[0].1] - 360.0).abs() < 2.0);
        assert_eq!(p.reversed().structure_runs().len(), 1);
    }

    #[test]
    fn smoothing_keeps_a_straight_ramp_and_its_ends() {
        let v: Vec<f64> = (0..50).map(|i| i as f64 * 0.5).collect();
        let s = smooth(&v, 5.0);
        for (a, b) in v.iter().zip(&s) {
            assert!((a - b).abs() < 1e-9);
        }
    }

    #[test]
    fn a_quarter_circle_has_its_radius() {
        // 100 m straight east, then a left quarter circle of radius 50 m drawn with many short segments.
        let mut pts = vec![(-100.0, 0.0)];
        for k in 0..=90 {
            let a = (k as f64).to_radians();
            pts.push((50.0 * a.sin(), 50.0 - 50.0 * a.cos()));
        }
        pts.push((50.0, 150.0));
        let w = vec![6.0; pts.len() - 1];
        let p = Profile::build(&pts, &w, |_, _| 100.0);
        let mid = p.index_at(100.0 + 50.0 * std::f64::consts::FRAC_PI_4);
        assert!(
            (1.0 / p.curvature[mid] - 50.0).abs() < 2.0,
            "radius {}",
            1.0 / p.curvature[mid]
        );
        assert!(p.height.iter().all(|h| (h - 100.0).abs() < 1e-9));
        assert!((p.length() - (100.0 + 50.0 * std::f64::consts::FRAC_PI_2 + 100.0)).abs() < 2.0);
    }
}
