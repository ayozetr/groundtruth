//! The AI line, `ai/fast_lane.ai` (version 7), and the pace hints that stop the AI after the finish.
//!
//! Layout, as documented by mapcreator (Apache-2.0, `docs/ac-format.md`):
//!
//! ```text
//! i32 7, i32 N, i32 0, i32 0
//! N x { f32 pos[3], f32 cumulative length, i32 id }
//! i32 N, then N x 18 f32: speed (m/s), gas, brake, lateral g (0), radius,
//!     side left, side right, camber (0), direction (+-1), normal[3], length to next,
//!     forward[3], tag (0), grade
//! i32 0 (no grid: the game builds and caches it)
//! ```
//!
//! For now the line follows the centreline; a racing line is a later step.

use anyhow::{Result, ensure};
use gt_mesh::Profile;
use gt_mesh::to_ac;

pub const EXTRA_FIELDS: usize = 18;
/// Points along the line. Closer points make AC's float32 length sum drift on long tracks.
pub const POINT_SPACING_M: f64 = 5.0;
/// The line floats this far above the road; points on the surface have crashed the game elsewhere.
pub const HEIGHT_ABOVE_ROAD: f64 = 0.4;
/// The line starts this far into the road and stops this far before its end, short of the walls.
pub const START_INSET_M: f64 = 5.0;
pub const END_INSET_M: f64 = 40.0;
/// Planning grip, braking and acceleration for the speed profile (the AI sets its own, but uses this).
const GRIP: f64 = 1.05;
const BRAKE: f64 = 8.0;
const ACCEL: f64 = 3.0;
const TOP_SPEED: f64 = 130.0 / 3.6;
const G: f64 = 9.81;

#[derive(Debug, Clone)]
pub struct AiLine {
    pub pos: Vec<[f32; 3]>,
    pub length: Vec<f32>,
    pub extra: Vec<[f32; EXTRA_FIELDS]>,
}

/// Speeds every station: the grip limit for the radius, then forward (acceleration) and backward
/// (braking) passes, both allowing for the grade.
pub fn speed_profile(p: &Profile) -> Vec<f64> {
    let n = p.len();
    let mut v: Vec<f64> = (0..n)
        .map(|i| (GRIP * G / p.curvature[i].abs().max(1e-6)).sqrt().min(TOP_SPEED))
        .collect();
    let grade = |i: usize| {
        if i + 1 < n {
            (p.height[i + 1] - p.height[i]) / (p.s[i + 1] - p.s[i]).max(1e-6)
        } else {
            0.0
        }
    };
    for i in 1..n {
        let ds = p.s[i] - p.s[i - 1];
        let a = (ACCEL - G * grade(i - 1)).max(0.5);
        v[i] = v[i].min((v[i - 1].powi(2) + 2.0 * a * ds).sqrt());
    }
    for i in (0..n - 1).rev() {
        let ds = p.s[i + 1] - p.s[i];
        let b = (BRAKE + G * grade(i)).max(2.0);
        v[i] = v[i].min((v[i + 1].powi(2) + 2.0 * b * ds).sqrt());
    }
    v
}

/// The line along the centreline, from `START_INSET_M` to `END_INSET_M` before the end.
pub fn build(p: &Profile, h_ref: f64) -> AiLine {
    let v = speed_profile(p);
    let (start, end) = (START_INSET_M, p.length() - END_INSET_M);
    let count = ((end - start) / POINT_SPACING_M).floor() as usize + 1;
    let step = (end - start) / (count - 1).max(1) as f64;
    let dist: Vec<f64> = (0..count).map(|k| start + k as f64 * step).collect();
    // Positions are interpolated between stations, so the points are evenly spaced; the per-point
    // values (speed, radius...) come from the nearest station.
    let idx: Vec<usize> = dist.iter().map(|&d| p.index_at(d)).collect();
    let pos: Vec<[f32; 3]> = dist
        .iter()
        .map(|&d| {
            let crown = gt_mesh::road::CROWN * p.at(&p.width, d) / 2.0;
            to_ac(
                p.at(&p.east, d),
                p.at(&p.north, d),
                p.at(&p.height, d) + crown + HEIGHT_ABOVE_ROAD - h_ref,
            )
        })
        .collect();
    let mut length = vec![0.0f32; count];
    for k in 1..count {
        let d: f32 = (0..3).map(|j| (pos[k][j] - pos[k - 1][j]).powi(2)).sum::<f32>().sqrt();
        length[k] = length[k - 1] + d;
    }
    let extra = idx
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            let mut e = [0.0f32; EXTRA_FIELDS];
            let (te, tn) = p.tangent[i];
            let next = if k + 1 < count { idx[k + 1] } else { i };
            let accelerating = next != i && v[next] > v[i] + 0.05;
            let braking = next != i && v[next] < v[i] - 0.05;
            let half = p.width[i] / 2.0;
            let grade = if next != i {
                (p.height[next] - p.height[i]) / (p.s[next] - p.s[i])
            } else {
                0.0
            };
            e[0] = v[i] as f32;
            e[1] = if braking {
                0.0
            } else if accelerating || v[i] >= TOP_SPEED - 0.1 {
                1.0
            } else {
                0.5
            };
            e[2] = if braking { 1.0 } else { 0.0 };
            e[4] = (1.0 / p.curvature[i].abs().max(1e-3)).min(1000.0) as f32;
            e[5] = half as f32;
            e[6] = half as f32;
            // Which sign AC means by left is unconfirmed; positive here is a left-hand bend.
            e[8] = if p.curvature[i] >= 0.0 { 1.0 } else { -1.0 };
            e[10] = 1.0; // normal: up
            e[12] = if k + 1 < count { length[k + 1] - length[k] } else { 0.0 };
            let f = to_ac(te, tn, 0.0);
            e[13..16].copy_from_slice(&f);
            e[17] = grade as f32;
            e
        })
        .collect();
    AiLine { pos, length, extra }
}

pub fn write(line: &AiLine) -> Vec<u8> {
    let n = line.pos.len() as i32;
    let mut out = Vec::new();
    for v in [7, n, 0, 0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for (k, p) in line.pos.iter().enumerate() {
        for c in p {
            out.extend_from_slice(&c.to_le_bytes());
        }
        out.extend_from_slice(&line.length[k].to_le_bytes());
        out.extend_from_slice(&(k as i32).to_le_bytes());
    }
    out.extend_from_slice(&n.to_le_bytes());
    for e in &line.extra {
        for c in e {
            out.extend_from_slice(&c.to_le_bytes());
        }
    }
    out.extend_from_slice(&0i32.to_le_bytes());
    out
}

pub fn read(data: &[u8]) -> Result<AiLine> {
    let word = |o: usize| -> Result<[u8; 4]> {
        ensure!(o + 4 <= data.len(), "fast_lane.ai ends early");
        Ok(data[o..o + 4].try_into()?)
    };
    let i = |o: usize| word(o).map(i32::from_le_bytes);
    let f = |o: usize| word(o).map(f32::from_le_bytes);
    ensure!(i(0)? == 7, "fast_lane.ai version {}, expected 7", i(0)?);
    let n = i(4)? as usize;
    let mut o = 16;
    let (mut pos, mut length) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for _ in 0..n {
        pos.push([f(o)?, f(o + 4)?, f(o + 8)?]);
        length.push(f(o + 12)?);
        o += 20;
    }
    ensure!(i(o)? as usize == n, "extra count differs from point count");
    o += 4;
    let mut extra = Vec::with_capacity(n);
    for _ in 0..n {
        let mut e = [0.0; EXTRA_FIELDS];
        for (k, v) in e.iter_mut().enumerate() {
            *v = f(o + 4 * k)?;
        }
        extra.push(e);
        o += 4 * EXTRA_FIELDS;
    }
    ensure!(i(o)? == 0 && o + 4 == data.len(), "unexpected grid or trailing bytes");
    Ok(AiLine { pos, length, extra })
}

/// `data/ai_hints.ini` sections (start, end, pace) as fractions of the line, slowing the AI from the
/// finish gate to a stop before the line ends. A hint scales the AI's corner speed, so only 0 stops a
/// car on a straight: pace 0.5 from the gate, 0.2 from 150 m before the end, 0 for the last 60 m.
pub fn runoff_hints(line: &AiLine, finish_along_line: f64) -> Vec<(f64, f64, f64)> {
    let total = *line.length.last().unwrap_or(&1.0) as f64;
    let stop = (total - 60.0).max(finish_along_line + 10.0);
    let slow = (total - 150.0).max(finish_along_line).min(stop);
    let fr = |d: f64| (d / total).clamp(0.0, 1.0);
    let mut out = Vec::new();
    if slow > finish_along_line {
        out.push((fr(finish_along_line), fr(slow), 0.5));
    }
    if stop > slow {
        out.push((fr(slow), fr(stop), 0.2));
    }
    out.push((fr(stop), 1.0, 0.0));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road() -> Profile {
        let mut pts = vec![(0.0, 0.0), (400.0, 0.0)];
        for k in 1..=90 {
            let a = (k as f64).to_radians();
            pts.push((400.0 + 30.0 * a.sin(), 30.0 - 30.0 * a.cos()));
        }
        pts.push((430.0, 500.0));
        Profile::build(&pts, &vec![6.0; pts.len() - 1], |e, _| e * 0.02)
    }

    #[test]
    fn slows_for_the_bend_and_round_trips() {
        let p = road();
        let line = build(&p, 0.0);
        let speeds: Vec<f32> = line.extra.iter().map(|e| e[0]).collect();
        let min = speeds.iter().cloned().fold(f32::MAX, f32::min);
        assert!((min - (GRIP * G * 30.0).sqrt() as f32).abs() < 2.0, "{min}");
        assert!(speeds.iter().any(|&s| s > 30.0));
        let back = read(&write(&line)).unwrap();
        assert_eq!(back.pos, line.pos);
        assert_eq!(back.extra, line.extra);
        assert!(back.length.windows(2).all(|w| w[1] > w[0]));
        let gaps: Vec<f32> = back.length.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.iter().all(|g| (3.0..6.0).contains(g)), "{gaps:?}");
    }

    #[test]
    fn hints_end_in_a_stop() {
        let p = road();
        let line = build(&p, 0.0);
        let total = *line.length.last().unwrap() as f64;
        let h = runoff_hints(&line, total - 250.0);
        assert_eq!(h.last().unwrap().2, 0.0);
        assert!((h.last().unwrap().1 - 1.0).abs() < 1e-9);
        assert!(h.windows(2).all(|w| (w[0].1 - w[1].0).abs() < 1e-9), "{h:?}");
    }
}
