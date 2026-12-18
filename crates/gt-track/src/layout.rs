//! Where things stand on a point-to-point road: the grid, the hot-lap start and the timing gates.
//!
//! The placement rules (gate 50 m in, grid spots 8 m apart behind it, run-off of 15% between 50 and
//! 250 m) follow what mapcreator found to work in AC; they suit any game with standing starts.

use gt_mesh::Profile;
use gt_mesh::local;
use gt_mesh::road::crown_height;

/// The start gate stands this far into the road; the grid fills the road behind it.
pub const START_GATE_M: f64 = 50.0;
const GRID_SPACING_M: f64 = 8.0;
const GRID_MIN_FROM_START_M: f64 = 8.0;
const MAX_GRID: usize = 8;
const HOTLAP_BEFORE_GATE_M: f64 = 30.0;
/// Spawns stand this far above the road and drop onto it.
pub const SPAWN_HEIGHT: f64 = 0.3;
/// Gate posts stand this far outside each edge.
pub const GATE_OUTSIDE_M: f64 = 0.5;
/// The shortest road that leaves room for the grid, the gates and a run-off.
pub const MIN_LENGTH_M: f64 = 400.0;

/// Run-off after the finish gate: 15% of the road, between 50 and 250 m.
pub fn runoff(length: f64) -> f64 {
    (0.15 * length).clamp(50.0, 250.0)
}

/// A position and a heading, in the neutral frame (east, north, up).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Pose {
    pub pos: [f32; 3],
    /// Unit vector along the road, horizontal.
    pub forward: [f32; 3],
    /// Distance along the road.
    pub s: f64,
}

/// The pose at distance `d` along the road, `offset_left` metres left of the centreline (negative is
/// right), `lift` metres above the road surface there (crown included).
pub fn pose(p: &Profile, h_ref: f64, d: f64, offset_left: f64, lift: f64) -> Pose {
    let i = p.index_at(d);
    let (le, ln) = p.left(i);
    let (te, tn) = p.tangent[i];
    let half = p.width[i] / 2.0;
    let crown = crown_height(p, i) * (1.0 - (offset_left.abs() / half).min(1.0));
    Pose {
        pos: local(
            p.east[i] + le * offset_left,
            p.north[i] + ln * offset_left,
            p.height[i] + crown + lift - h_ref,
        ),
        forward: local(te, tn, 0.0),
        s: p.s[i],
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Layout {
    /// Standing-start spots, nearest the gate first.
    pub grid: Vec<Pose>,
    pub hotlap_start: Pose,
    /// Left and right posts of the start gate, then of the finish gate.
    pub start_gate: [Pose; 2],
    pub finish_gate: [Pose; 2],
}

impl Layout {
    pub fn plan(p: &Profile, h_ref: f64) -> Self {
        let mut grid = Vec::new();
        let mut d = START_GATE_M - GRID_SPACING_M;
        while d >= GRID_MIN_FROM_START_M && grid.len() < MAX_GRID {
            grid.push(pose(p, h_ref, d, 0.0, SPAWN_HEIGHT));
            d -= GRID_SPACING_M;
        }
        let gate = |d: f64| {
            let half = p.width[p.index_at(d)] / 2.0 + GATE_OUTSIDE_M;
            [pose(p, h_ref, d, half, 0.0), pose(p, h_ref, d, -half, 0.0)]
        };
        Self {
            grid,
            hotlap_start: pose(p, h_ref, START_GATE_M - HOTLAP_BEFORE_GATE_M, 0.0, SPAWN_HEIGHT),
            start_gate: gate(START_GATE_M),
            finish_gate: gate(p.length() - runoff(p.length())),
        }
    }

    pub fn finish_s(&self) -> f64 {
        self.finish_gate[0].s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_gates_and_runoff_on_a_straight() {
        let p = Profile::build(&[(0.0, 0.0), (1000.0, 0.0)], &[6.0], |_, _| 10.0);
        let l = Layout::plan(&p, 10.0);
        assert_eq!(l.grid.len(), 5);
        let ss: Vec<f64> = l.grid.iter().map(|g| g.s.round()).collect();
        assert_eq!(ss, vec![42.0, 34.0, 26.0, 18.0, 10.0]);
        // Heading east; left is north.
        assert_eq!(l.grid[0].forward, [1.0, 0.0, 0.0]);
        assert!((l.start_gate[0].pos[1] - 3.5).abs() < 1e-4 && (l.start_gate[1].pos[1] + 3.5).abs() < 1e-4);
        assert!((l.finish_s() - 850.0).abs() < 1.0);
        // Spawns on the crown, 0.3 m up.
        assert!((l.grid[0].pos[2] - (0.06 + 0.3) as f32).abs() < 1e-4);
    }
}
