//! Trackside TV cameras for replays.
//!
//! The road is cut into spans; each span has a camera standing beside the road a little past its
//! middle, a few metres up, aimed back down the road at the cars coming towards it. Cameras stand
//! on the outside of the bend when there is one, on alternating sides on straights, and move along
//! the span when their first spot is blocked (a building, a tree).

use crate::ai::AiPath;
use gt_mesh::Profile;
use gt_mesh::local;

/// Span of road each camera covers.
pub const SPAN_M: f64 = 220.0;
/// Camera spot, distance into its span.
const SPOT_IN_SPAN: f64 = 0.65;
/// Distance from the road's edge, and height above the ground.
const SIDE_M: f64 = 9.0;
const HEIGHT_M: f64 = 3.5;
/// The camera aims at the road this far before its spot.
const AIM_BACK_M: f64 = 60.0;

#[derive(Debug, Clone, serde::Serialize)]
pub struct TvCamera {
    /// Neutral frame (east, north, up).
    pub pos: [f32; 3],
    /// Unit vector the camera looks along.
    pub forward: [f32; 3],
    /// The road span it covers, as distances along the road.
    pub from_s: f64,
    pub to_s: f64,
    /// Field of view, degrees: zoomed in (car far) and out (car close).
    pub min_fov: f32,
    pub max_fov: f32,
}

/// One camera per `SPAN_M` of road. `ground(e, n)` is the absolute ground height; `blocked(e, n)`
/// says whether a spot is taken (inside a building, say).
pub fn plan(
    p: &Profile,
    h_ref: f64,
    ground: impl Fn(f64, f64) -> f64,
    blocked: impl Fn(f64, f64) -> bool,
) -> Vec<TvCamera> {
    let len = p.length();
    let spans = (len / SPAN_M).round().max(1.0) as usize;
    let step = len / spans as f64;
    let mut out = Vec::new();
    for k in 0..spans {
        let (from_s, to_s) = (k as f64 * step, ((k + 1) as f64 * step).min(len));
        // Outside of the span's main bend: the side opposite the turn.
        let (i0, i1) = (p.index_at(from_s), p.index_at(to_s));
        let turn: f64 = p.curvature[i0..=i1].iter().sum();
        let left = if turn.abs() > 0.3 { turn < 0.0 } else { k % 2 == 0 };
        let sign = if left { 1.0 } else { -1.0 };
        let spot = [SPOT_IN_SPAN, 0.8, 0.5, 0.9, 0.35]
            .iter()
            .flat_map(|f| [(f, sign), (f, -sign)])
            .map(|(f, side)| {
                let s = from_s + f * (to_s - from_s);
                let i = p.index_at(s);
                let (le, ln) = p.left(i);
                let off = side * (p.width[i] / 2.0 + SIDE_M);
                (s, p.east[i] + le * off, p.north[i] + ln * off)
            })
            .find(|&(_, e, n)| !blocked(e, n));
        let Some((s, e, n)) = spot else { continue };
        let z = ground(e, n) + HEIGHT_M;
        let a = p.index_at((s - AIM_BACK_M).max(0.0));
        let target = (p.east[a], p.north[a], p.height[a] + 1.0);
        let d = (target.0 - e, target.1 - n, target.2 - z);
        let l = (d.0 * d.0 + d.1 * d.1 + d.2 * d.2).sqrt().max(1e-6);
        out.push(TvCamera {
            pos: local(e, n, z - h_ref),
            forward: [(d.0 / l) as f32, (d.1 / l) as f32, (d.2 / l) as f32],
            from_s,
            to_s,
            min_fov: 10.0,
            max_fov: 45.0,
        });
    }
    // Skipped spans are covered by stretching their neighbours, so replays always have a camera.
    for k in 0..out.len() {
        out[k].from_s = if k == 0 { 0.0 } else { out[k - 1].to_s };
    }
    if let Some(last) = out.last_mut() {
        last.to_s = len;
    }
    out
}

/// A camera's span as fractions of the AI line, the way games key replay cameras.
pub fn span_on_line(c: &TvCamera, ai: &AiPath, first: bool, last: bool) -> (f64, f64) {
    let total = ai.length().max(1.0);
    let a = if first {
        0.0
    } else {
        (ai.along_line(c.from_s) / total).clamp(0.0, 1.0)
    };
    let b = if last {
        1.0
    } else {
        (ai.along_line(c.to_s) / total).clamp(0.0, 1.0)
    };
    (a, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cameras_cover_the_road_and_look_back_down_it() {
        let p = Profile::build(&[(0.0, 0.0), (1000.0, 0.0)], &[6.0], |_, _| 50.0);
        let cams = plan(&p, 50.0, |_, _| 50.0, |_, _| false);
        assert_eq!(cams.len(), 5);
        assert_eq!(cams[0].from_s, 0.0);
        assert!((cams[4].to_s - p.length()).abs() < 1e-9);
        assert!(cams.windows(2).all(|w| w[0].to_s == w[1].from_s));
        for c in &cams {
            assert!(c.forward[0] < -0.8, "should look back west: {:?}", c.forward);
            assert!((c.pos[1].abs() - 12.0).abs() < 0.1 && (c.pos[2] - 3.5).abs() < 1e-4);
        }
    }

    #[test]
    fn blocked_spots_move_and_gaps_are_bridged() {
        let p = Profile::build(&[(0.0, 0.0), (1000.0, 0.0)], &[6.0], |_, _| 0.0);
        // Everything north of the road blocked, and the whole second span on both sides.
        let cams = plan(&p, 0.0, |_, _| 0.0, |e, n| n > 0.0 || (200.0..440.0).contains(&e));
        assert!(cams.iter().all(|c| c.pos[1] < 0.0));
        assert_eq!(cams.len(), 4);
        assert!(cams.windows(2).all(|w| w[0].to_s == w[1].from_s));
    }
}
