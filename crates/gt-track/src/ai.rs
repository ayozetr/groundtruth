//! The path the AI drives, with a planned speed profile. For now it follows the centreline; a
//! racing line is a later step.

use gt_mesh::Profile;
use gt_mesh::local;

/// Points along the line. Closer points make AC's float32 length sum drift on long tracks.
pub const POINT_SPACING_M: f64 = 5.0;
/// The line floats this far above the road; points on the surface have crashed AC elsewhere.
pub const HEIGHT_ABOVE_ROAD: f64 = 0.4;
/// The line starts this far into the road and stops this far before its end, short of the walls.
pub const START_INSET_M: f64 = 5.0;
pub const END_INSET_M: f64 = 40.0;
/// Planning grip, braking and acceleration for the speed profile.
pub const GRIP: f64 = 1.05;
const BRAKE: f64 = 8.0;
const ACCEL: f64 = 3.0;
pub const TOP_SPEED: f64 = 130.0 / 3.6;
pub const G: f64 = 9.81;

#[derive(Debug, Clone, serde::Serialize)]
pub struct AiPoint {
    /// Neutral frame (east, north, up).
    pub pos: [f32; 3],
    /// Distance along the line itself, from its first point.
    pub length: f32,
    /// Distance along the road (centreline) of the station this point stands at.
    pub road_s: f64,
    /// Planned speed, m/s.
    pub speed: f32,
    /// 1 accelerating or at top speed, 0.5 holding, 0 braking.
    pub gas: f32,
    pub brake: f32,
    /// Radius of the line here, capped at 1,000 m.
    pub radius: f32,
    /// Distances from the line to the left and right road edges.
    pub side_left: f32,
    pub side_right: f32,
    /// +1 in a left-hand bend, -1 in a right-hand one.
    pub turn: f32,
    pub forward: [f32; 3],
    /// Rise over run to the next point.
    pub grade: f32,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AiPath {
    pub points: Vec<AiPoint>,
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

impl AiPath {
    /// The line along the centreline, from `START_INSET_M` to `END_INSET_M` before the end.
    /// Positions are interpolated between stations, so points are evenly spaced; the other values
    /// come from the nearest station.
    pub fn build(p: &Profile, h_ref: f64) -> Self {
        let v = speed_profile(p);
        let (start, end) = (START_INSET_M, p.length() - END_INSET_M);
        let count = ((end - start) / POINT_SPACING_M).floor() as usize + 1;
        let step = (end - start) / (count - 1).max(1) as f64;
        let dist: Vec<f64> = (0..count).map(|k| start + k as f64 * step).collect();
        let idx: Vec<usize> = dist.iter().map(|&d| p.index_at(d)).collect();
        let pos: Vec<[f32; 3]> = dist
            .iter()
            .map(|&d| {
                let crown = gt_mesh::road::CROWN * p.at(&p.width, d) / 2.0;
                local(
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
        let points = idx
            .iter()
            .enumerate()
            .map(|(k, &i)| {
                let next = if k + 1 < count { idx[k + 1] } else { i };
                let accelerating = next != i && v[next] > v[i] + 0.05;
                let braking = next != i && v[next] < v[i] - 0.05;
                let half = (p.width[i] / 2.0) as f32;
                let (te, tn) = p.tangent[i];
                AiPoint {
                    pos: pos[k],
                    length: length[k],
                    road_s: p.s[i],
                    speed: v[i] as f32,
                    gas: if braking {
                        0.0
                    } else if accelerating || v[i] >= TOP_SPEED - 0.1 {
                        1.0
                    } else {
                        0.5
                    },
                    brake: if braking { 1.0 } else { 0.0 },
                    radius: (1.0 / p.curvature[i].abs().max(1e-3)).min(1000.0) as f32,
                    side_left: half,
                    side_right: half,
                    turn: if p.curvature[i] >= 0.0 { 1.0 } else { -1.0 },
                    forward: local(te, tn, 0.0),
                    grade: if next != i {
                        ((p.height[next] - p.height[i]) / (p.s[next] - p.s[i])) as f32
                    } else {
                        0.0
                    },
                }
            })
            .collect();
        Self { points }
    }

    pub fn length(&self) -> f64 {
        self.points.last().map(|p| p.length as f64).unwrap_or(0.0)
    }

    /// Distance along the line of the point nearest to road distance `s`.
    pub fn along_line(&self, s: f64) -> f64 {
        self.points
            .iter()
            .min_by(|a, b| (a.road_s - s).abs().total_cmp(&(b.road_s - s).abs()))
            .map(|p| p.length as f64)
            .unwrap_or(0.0)
    }

    /// Pace hints (start, end, pace) as fractions of the line, slowing the AI from the finish to a
    /// stop before the line ends. In AC a hint scales the AI's corner speed, so only 0 stops a car on
    /// a straight: pace 0.5 from the finish, 0.2 from 150 m before the end, 0 for the last 60 m.
    pub fn runoff_hints(&self, finish_along_line: f64) -> Vec<(f64, f64, f64)> {
        let total = self.length().max(1.0);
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
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn road() -> Profile {
        let mut pts = vec![(0.0, 0.0), (400.0, 0.0)];
        for k in 1..=90 {
            let a = (k as f64).to_radians();
            pts.push((400.0 + 30.0 * a.sin(), 30.0 - 30.0 * a.cos()));
        }
        pts.push((430.0, 500.0));
        Profile::build(&pts, &vec![6.0; pts.len() - 1], |e, _| e * 0.02)
    }

    #[test]
    fn slows_for_the_bend_and_spaces_points_evenly() {
        let path = AiPath::build(&road(), 0.0);
        let min = path.points.iter().map(|p| p.speed).fold(f32::MAX, f32::min);
        assert!((min - (GRIP * G * 30.0).sqrt() as f32).abs() < 2.0, "{min}");
        assert!(path.points.iter().any(|p| p.speed > 30.0));
        let gaps: Vec<f32> = path.points.windows(2).map(|w| w[1].length - w[0].length).collect();
        assert!(gaps.iter().all(|g| (3.0..6.0).contains(g)), "{gaps:?}");
    }

    #[test]
    fn hints_end_in_a_stop() {
        let path = AiPath::build(&road(), 0.0);
        let h = path.runoff_hints(path.length() - 250.0);
        assert_eq!(h.last().unwrap().2, 0.0);
        assert!((h.last().unwrap().1 - 1.0).abs() < 1e-9);
        assert!(h.windows(2).all(|w| (w[0].1 - w[1].0).abs() < 1e-9), "{h:?}");
    }
}
