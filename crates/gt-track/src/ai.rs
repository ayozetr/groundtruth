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

/// Speeds along a line: the grip limit for each point's curvature, then forward (acceleration)
/// and backward (braking) passes over the gaps `ds`, both allowing for the grade.
pub fn speeds(curvature: &[f64], grade: &[f64], ds: &[f64]) -> Vec<f64> {
    let n = curvature.len();
    let mut v: Vec<f64> = curvature
        .iter()
        .map(|c| (GRIP * G / c.abs().max(1e-6)).sqrt().min(TOP_SPEED))
        .collect();
    for i in 1..n {
        let a = (ACCEL - G * grade[i - 1]).max(0.5);
        v[i] = v[i].min((v[i - 1].powi(2) + 2.0 * a * ds[i - 1]).sqrt());
    }
    for i in (0..n.saturating_sub(1)).rev() {
        let b = (BRAKE + G * grade[i]).max(2.0);
        v[i] = v[i].min((v[i + 1].powi(2) + 2.0 * b * ds[i]).sqrt());
    }
    v
}

/// The line keeps this much road between itself and each edge: about half a car and some room.
pub const EDGE_MARGIN_M: f64 = 1.0;

/// Lateral offsets (positive left) of a racing line through points `c` with left normals `l` and
/// bounds `b` (the most the line may move either way): it minimises the sum of the squared second
/// differences of the line (its curvature), point by point (each moves to the best place given its
/// neighbours, `(-P[k-2] + 4 P[k-1] + 4 P[k+1] - P[k+2]) / 6`, held within its bounds), first over
/// wide spacings to shape long bends quickly, then down to single steps. Its ends stay central.
pub fn racing_offsets(c: &[(f64, f64)], l: &[(f64, f64)], b: &[f64]) -> Vec<f64> {
    let n = c.len();
    let mut o = vec![0.0; n];
    for (w, rounds) in [(32, 200), (16, 200), (8, 200), (4, 200), (2, 300), (1, 400)] {
        if n <= 4 * w {
            continue;
        }
        for _ in 0..rounds {
            for k in 2 * w..n - 2 * w {
                let at = |j: usize| (c[j].0 + l[j].0 * o[j], c[j].1 + l[j].1 * o[j]);
                let (p2, p1, q1, q2) = (at(k - 2 * w), at(k - w), at(k + w), at(k + 2 * w));
                let best = (
                    (-p2.0 + 4.0 * p1.0 + 4.0 * q1.0 - q2.0) / 6.0,
                    (-p2.1 + 4.0 * p1.1 + 4.0 * q1.1 - q2.1) / 6.0,
                );
                let t = (best.0 - c[k].0) * l[k].0 + (best.1 - c[k].1) * l[k].1;
                o[k] = t.clamp(-b[k], b[k]);
            }
        }
    }
    o
}

/// Signed curvature (positive turning left) at each point of a polyline, from the circle through it
/// and the points `span` before and after (ends copy their neighbour).
fn polyline_curvature(pts: &[(f64, f64)], span: usize) -> Vec<f64> {
    let n = pts.len();
    let mut k = vec![0.0; n];
    for i in span..n.saturating_sub(span) {
        let (a, b, c) = (pts[i - span], pts[i], pts[i + span]);
        let cross = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        let d = |p: (f64, f64), q: (f64, f64)| (p.0 - q.0).hypot(p.1 - q.1);
        let denom = d(a, b) * d(b, c) * d(a, c);
        k[i] = if denom > 1e-9 { 2.0 * cross / denom } else { 0.0 };
    }
    for i in 0..span.min(n) {
        k[i] = k[span.min(n - 1)];
        k[n - 1 - i] = k[n.saturating_sub(span + 1)];
    }
    k
}

impl AiPath {
    /// The racing line (`racing_offsets`), from `START_INSET_M` to `END_INSET_M` before the end,
    /// a point every `POINT_SPACING_M` of road.
    pub fn build(p: &Profile, h_ref: f64) -> Self {
        Self::build_with(p, h_ref, true)
    }

    /// `racing` false keeps the line on the centreline.
    pub fn build_with(p: &Profile, h_ref: f64, racing: bool) -> Self {
        let (start, end) = (START_INSET_M, p.length() - END_INSET_M);
        let count = ((end - start) / POINT_SPACING_M).floor() as usize + 1;
        let step = (end - start) / (count - 1).max(1) as f64;
        let dist: Vec<f64> = (0..count).map(|k| start + k as f64 * step).collect();
        let idx: Vec<usize> = dist.iter().map(|&d| p.index_at(d)).collect();
        let centre: Vec<(f64, f64)> = dist.iter().map(|&d| (p.at(&p.east, d), p.at(&p.north, d))).collect();
        let normal: Vec<(f64, f64)> = idx.iter().map(|&i| p.left(i)).collect();
        let half: Vec<f64> = dist.iter().map(|&d| p.at(&p.width, d) / 2.0).collect();
        let offset = if racing {
            let bound: Vec<f64> = half.iter().map(|h| (h - EDGE_MARGIN_M).max(0.0)).collect();
            racing_offsets(&centre, &normal, &bound)
        } else {
            vec![0.0; count]
        };
        let plan: Vec<(f64, f64)> = (0..count)
            .map(|k| {
                (
                    centre[k].0 + normal[k].0 * offset[k],
                    centre[k].1 + normal[k].1 * offset[k],
                )
            })
            .collect();
        // Height of the road surface under each point: the crown falls towards the edges.
        let height: Vec<f64> = (0..count)
            .map(|k| {
                let i = idx[k];
                let crown = p.crown_height(i) * (1.0 - (offset[k].abs() / half[k].max(1e-6)).min(1.0));
                p.at(&p.height, dist[k]) + crown
            })
            .collect();
        let pos: Vec<[f32; 3]> = (0..count)
            .map(|k| local(plan[k].0, plan[k].1, height[k] + HEIGHT_ABOVE_ROAD - h_ref))
            .collect();
        let mut length = vec![0.0f32; count];
        for k in 1..count {
            let d: f32 = (0..3).map(|j| (pos[k][j] - pos[k - 1][j]).powi(2)).sum::<f32>().sqrt();
            length[k] = length[k - 1] + d;
        }
        // Curvature over +-2 points (10 m), smoothing the 5 m steps.
        let curvature = polyline_curvature(&plan, 2);
        let ds: Vec<f64> = (1..count)
            .map(|k| (plan[k].0 - plan[k - 1].0).hypot(plan[k].1 - plan[k - 1].1))
            .collect();
        let grade: Vec<f64> = (0..count)
            .map(|k| {
                if k + 1 < count {
                    (height[k + 1] - height[k]) / ds[k].max(1e-6)
                } else {
                    0.0
                }
            })
            .collect();
        let v = speeds(&curvature, &grade, &ds);
        let points = (0..count)
            .map(|k| {
                let accelerating = k + 1 < count && v[k + 1] > v[k] + 0.05;
                let braking = k + 1 < count && v[k + 1] < v[k] - 0.05;
                let (a, b) = (plan[k.saturating_sub(1)], plan[(k + 1).min(count - 1)]);
                let l = (b.0 - a.0).hypot(b.1 - a.1).max(1e-6);
                AiPoint {
                    pos: pos[k],
                    length: length[k],
                    road_s: dist[k],
                    speed: v[k] as f32,
                    gas: if braking {
                        0.0
                    } else if accelerating || v[k] >= TOP_SPEED - 0.1 {
                        1.0
                    } else {
                        0.5
                    },
                    brake: if braking { 1.0 } else { 0.0 },
                    radius: (1.0 / curvature[k].abs().max(1e-3)).min(1000.0) as f32,
                    side_left: (half[k] - offset[k]) as f32,
                    side_right: (half[k] + offset[k]) as f32,
                    turn: if curvature[k] >= 0.0 { 1.0 } else { -1.0 },
                    forward: local((b.0 - a.0) / l, (b.1 - a.1) / l, 0.0),
                    grade: grade[k] as f32,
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
        let path = AiPath::build_with(&road(), 0.0, false);
        let min = path.points.iter().map(|p| p.speed).fold(f32::MAX, f32::min);
        assert!((min - (GRIP * G * 30.0).sqrt() as f32).abs() < 2.0, "{min}");
        assert!(path.points.iter().any(|p| p.speed > 30.0));
        let gaps: Vec<f32> = path.points.windows(2).map(|w| w[1].length - w[0].length).collect();
        assert!(gaps.iter().all(|g| (3.0..6.0).contains(g)), "{gaps:?}");
    }

    #[test]
    fn the_racing_line_cuts_the_bend_and_stays_on_the_road() {
        let mut pts = vec![(0.0, 0.0), (400.0, 0.0)];
        for k in 1..=90 {
            let a = (k as f64).to_radians();
            pts.push((400.0 + 30.0 * a.sin(), 30.0 - 30.0 * a.cos()));
        }
        pts.push((430.0, 500.0));
        let p = Profile::build(&pts, &vec![8.0; pts.len() - 1], |_, _| 0.0);
        let centre = AiPath::build_with(&p, 0.0, false);
        let racing = AiPath::build(&p, 0.0);
        let min_r = |a: &AiPath| a.points.iter().map(|q| q.radius).fold(f32::MAX, f32::min);
        // Minimum squared curvature touches the inside at one point, so its tightest radius is only
        // a little wider than the centreline's (33 m against 30 m here; a hand-drawn arc would make
        // 47 m), but the turn is spread out and the slowest speed rises.
        assert!(
            min_r(&racing) > 1.1 * min_r(&centre),
            "{} vs {}",
            min_r(&racing),
            min_r(&centre)
        );
        let slowest = |a: &AiPath| a.points.iter().map(|q| q.speed).fold(f32::MAX, f32::min);
        assert!(
            slowest(&racing) > 1.04 * slowest(&centre),
            "{} vs {}",
            slowest(&racing),
            slowest(&centre)
        );
        // Outside, inside, outside: wide before the bend (right of a left-hander), tight at its apex.
        let off = |s: f64| {
            racing
                .points
                .iter()
                .min_by(|a, b| (a.road_s - s).abs().total_cmp(&(b.road_s - s).abs()))
                .map(|q| (q.side_right - q.side_left) / 2.0)
                .unwrap()
        };
        assert!(
            off(350.0) < -2.5 && off(425.0) > 2.5 && off(500.0) < -2.5,
            "{} {} {}",
            off(350.0),
            off(425.0),
            off(500.0)
        );
        // Within the road less the margin, both sides.
        for q in &racing.points {
            assert!(
                q.side_left >= (EDGE_MARGIN_M - 1e-6) as f32 && q.side_right >= (EDGE_MARGIN_M - 1e-6) as f32,
                "{q:?}"
            );
        }
        // It uses the road: somewhere it's well off the centre.
        assert!(racing.points.iter().any(|q| (q.side_left - q.side_right).abs() > 4.0));
        assert!(
            racing
                .points
                .first()
                .map(|q| (q.side_left - q.side_right).abs() < 1e-3)
                .unwrap()
        );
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
