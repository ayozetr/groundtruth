//! Things a game may draw with models of its own: guardrail and wall sections, trees. Positions in
//! the neutral frame (east, north, up, with `h_ref` taken off), like the meshes.
//!
//! The meshes stay the portable answer (AC draws ours); a game with its own guardrails, walls and
//! trees can place those here instead and keep our meshes for collision only.

use crate::trees::Tree;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropKind {
    /// A section of metal guardrail, from `pos` along `heading` for `length` metres.
    Guardrail,
    /// A section of dry-stone wall, as a guardrail.
    StoneWall,
    /// Sections of fence (posts and wire, or wood) and of hedge, as a guardrail.
    WireFence,
    WoodFence,
    Hedge,
    /// A stop sign standing at `pos`, its face looking `heading`.
    Stop,
    /// A give-way sign, as a stop.
    GiveWay,
    /// Bend warnings, as a stop.
    BendLeft,
    BendRight,
    /// A tree standing at `pos`, `length` metres tall, turned `heading` about the vertical.
    Tree,
    /// A marker post at the road's edge, facing `heading`.
    MarkerPost,
    /// A convex mirror at a blind junction, facing `heading`.
    Mirror,
    /// A street lamp; `heading` is its local +x, away from the road (the arm reaches the other way).
    Lamp,
    /// A rock or a shrub, `length` metres tall, turned `heading` about the vertical.
    Rock,
    Shrub,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Prop {
    pub kind: PropKind,
    pub pos: [f32; 3],
    /// Radians anticlockwise from east, about the vertical.
    pub heading: f32,
    pub length: f32,
}

/// Sections of about `step` metres along `line` (east, north, base height, `h_ref` already off):
/// the line is cut into equal pieces no longer than `step`, one prop at the start of each.
pub fn along(line: &[(f64, f64, f64)], step: f64, kind: PropKind) -> Vec<Prop> {
    let mut out = Vec::new();
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        if len < 0.2 {
            continue;
        }
        let n = (len / step).ceil().max(1.0);
        let piece = len / n;
        let heading = (b.1 - a.1).atan2(b.0 - a.0) as f32;
        for k in 0..n as usize {
            let t = k as f64 / n;
            out.push(Prop {
                kind,
                pos: [
                    (a.0 + t * (b.0 - a.0)) as f32,
                    (a.1 + t * (b.1 - a.1)) as f32,
                    (a.2 + t * (b.2 - a.2)) as f32,
                ],
                heading,
                length: piece as f32,
            });
        }
    }
    out
}

pub fn trees(trees: &[Tree], h_ref: f64) -> Vec<Prop> {
    trees
        .iter()
        .map(|t| Prop {
            kind: PropKind::Tree,
            pos: [t.east as f32, t.north as f32, (t.ground - h_ref) as f32],
            heading: t.angle as f32,
            length: t.height as f32,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_cover_the_line_in_equal_pieces() {
        let line = [(0.0, 0.0, 1.0), (10.0, 0.0, 1.0), (10.0, 3.0, 2.0)];
        let p = along(&line, 4.0, PropKind::Guardrail);
        // 10 m in three pieces of 3.33 m, then 3 m in one.
        assert_eq!(p.len(), 4);
        assert!((p[1].pos[0] - 10.0 / 3.0).abs() < 1e-4);
        assert!((p[0].length - 10.0 / 3.0).abs() < 1e-4);
        assert!((p[3].heading - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert_eq!(p[3].pos, [10.0, 0.0, 1.0]);
    }
}
