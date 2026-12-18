//! AC's AI line file, `ai/fast_lane.ai` (version 7), written from the neutral [`AiPath`].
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

use crate::kn5::ac_axes;
use anyhow::{Result, ensure};
use gt_track::AiPath;

pub const EXTRA_FIELDS: usize = 18;

#[derive(Debug, Clone)]
pub struct AiLine {
    pub pos: Vec<[f32; 3]>,
    pub length: Vec<f32>,
    pub extra: Vec<[f32; EXTRA_FIELDS]>,
}

impl AiLine {
    pub fn from_path(path: &AiPath) -> Self {
        let pts = &path.points;
        let extra = pts
            .iter()
            .enumerate()
            .map(|(k, p)| {
                let mut e = [0.0f32; EXTRA_FIELDS];
                e[0] = p.speed;
                e[1] = p.gas;
                e[2] = p.brake;
                e[4] = p.radius;
                e[5] = p.side_left;
                e[6] = p.side_right;
                // Which sign AC means by left is unconfirmed; positive here is a left-hand bend.
                e[8] = p.turn;
                e[10] = 1.0; // normal: up
                e[12] = pts.get(k + 1).map(|n| n.length - p.length).unwrap_or(0.0);
                e[13..16].copy_from_slice(&ac_axes(p.forward));
                e[17] = p.grade;
                e
            })
            .collect();
        Self {
            pos: pts.iter().map(|p| ac_axes(p.pos)).collect(),
            length: pts.iter().map(|p| p.length).collect(),
            extra,
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use gt_mesh::Profile;

    #[test]
    fn converts_axes_and_round_trips() {
        let p = Profile::build(&[(0.0, 0.0), (0.0, 600.0)], &[6.0], |_, n| n * 0.05);
        let path = AiPath::build(&p, 0.0);
        let line = AiLine::from_path(&path);
        // Heading north: AC forward is -z; climbing: AC y grows along the line.
        assert_eq!(&line.extra[3][13..16], &[0.0, 0.0, -1.0]);
        assert!(line.pos[10][1] > line.pos[0][1]);
        assert!(line.pos[10][2] < line.pos[0][2]);
        let back = read(&write(&line)).unwrap();
        assert_eq!(back.pos, line.pos);
        assert_eq!(back.extra, line.extra);
        assert_eq!(back.length, line.length);
    }
}
