//! A light model of a built track for a quick look in the app: the ground binned into cells and
//! coloured from its aerial photo, the road, side roads, footways, bridges, buildings and walls as
//! built (not the verges: the photo under them reads better), and each tree as a pair of crossed triangles. Colours carry a fixed sun's shading, so a
//! viewer needs no lighting of its own; each triangle has a layer, so a viewer that sorts by depth
//! (no depth buffer) can keep the road over the ground it lies on.

use crate::image::Image;
use crate::mesh::{Kind, Mesh};
use crate::surface::Surface;
use std::collections::HashMap;

/// The ground is binned into squares of this side.
pub const CELL_M: f32 = 12.0;
/// Drawn over the ground: the road and what lies on it.
pub const LAYER_ROAD: u8 = 1;
/// Standing up from it: buildings, walls, bridges, trees.
pub const LAYER_OBJECT: u8 = 2;
const MAGIC: &[u8; 6] = b"GTPV1\0";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Preview {
    /// East, north, up, as the meshes.
    pub positions: Vec<[f32; 3]>,
    /// sRGB, shaded.
    pub colours: Vec<[u8; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// One per triangle: 0 the ground, `LAYER_ROAD`, `LAYER_OBJECT`.
    pub layers: Vec<u8>,
}

/// Light from the south-east, high up.
fn shade(c: [f32; 3], n: [f32; 3]) -> [u8; 3] {
    let l = [0.45f32, -0.35, 0.82];
    let len = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
    let d = (n[0] * l[0] + n[1] * l[1] + n[2] * l[2]) / len;
    let k = 0.55 + 0.45 * d.max(0.0);
    c.map(|v| (v * k).clamp(0.0, 255.0) as u8)
}

fn colour(m: &Mesh) -> Option<[f32; 3]> {
    Some(match m.kind {
        Kind::Road | Kind::SideRoad => match m.surface {
            Surface::Asphalt => [78.0, 78.0, 82.0],
            Surface::Gravel => [150.0, 136.0, 112.0],
            Surface::Dirt => [125.0, 100.0, 70.0],
        },
        Kind::Building => [[226.0, 220.0, 206.0], [222.0, 204.0, 168.0], [204.0, 166.0, 112.0]][m.style as usize % 3],
        Kind::Roof => [150.0, 90.0, 70.0],
        Kind::Structure => [170.0, 168.0, 160.0],
        Kind::Prop => match m.style {
            0 => [235.0, 235.0, 230.0],
            1 => [128.0, 122.0, 114.0],
            _ => [70.0, 96.0, 48.0],
        },
        Kind::Barrier => match m.style {
            0 => [200.0, 204.0, 206.0],
            2 => [158.0, 162.0, 162.0],
            3 => [128.0, 96.0, 66.0],
            4 => [62.0, 98.0, 44.0],
            _ => [130.0, 122.0, 110.0],
        },
        // The verges: the photo under them reads better than a green band at any distance.
        Kind::Verge | Kind::Terrain | Kind::Wall | Kind::Tree | Kind::Sign | Kind::Marking => return None,
    })
}

impl Preview {
    /// From a track's meshes and images, and its trees (east, north, foot, height).
    pub fn build(meshes: &[Mesh], images: &[Image], trees: &[[f32; 4]]) -> Self {
        let mut out = Self::default();
        out.ground(meshes, images);
        for m in meshes {
            let Some(c) = colour(m) else { continue };
            let layer = match m.kind {
                Kind::Road | Kind::SideRoad => LAYER_ROAD,
                _ => LAYER_OBJECT,
            };
            let base = out.positions.len() as u32;
            for (p, n) in m.positions.iter().zip(&m.normals) {
                out.positions.push(*p);
                out.colours.push(shade(c, *n));
            }
            for t in &m.triangles {
                out.triangles.push(t.map(|i| i + base));
                out.layers.push(layer);
            }
        }
        for t in trees {
            let (r, h) = (t[3] * 0.22, t[3]);
            for (dx, dy) in [(r, 0.0), (0.0, r)] {
                let base = out.positions.len() as u32;
                out.positions.push([t[0] - dx, t[1] - dy, t[2] + h * 0.25]);
                out.positions.push([t[0] + dx, t[1] + dy, t[2] + h * 0.25]);
                out.positions.push([t[0], t[1], t[2] + h]);
                for k in 0..3 {
                    out.colours.push(if k == 2 { [52, 84, 40] } else { [34, 58, 28] });
                }
                out.triangles.push([base, base + 1, base + 2]);
                out.layers.push(LAYER_OBJECT);
            }
        }
        out
    }

    /// The near ground (not the far, coarse one), binned: each cell's mean height and colour (the
    /// photo's under it, else a plain one), joined into quads where all four corners are there.
    fn ground(&mut self, meshes: &[Mesh], images: &[Image]) {
        let mut cells: HashMap<(i32, i32), ([f64; 4], u32)> = HashMap::new();
        for m in meshes.iter().filter(|m| m.kind == Kind::Terrain && m.style != 2) {
            for (p, uv) in m.positions.iter().zip(&m.uvs) {
                let c = match m.image.and_then(|i| images.get(i)) {
                    Some(img) => {
                        let x = (uv[0].clamp(0.0, 1.0) * (img.width - 1) as f32) as u32;
                        let y = (uv[1].clamp(0.0, 1.0) * (img.height - 1) as f32) as u32;
                        let px = img.get(x, y);
                        [px[0] as f64, px[1] as f64, px[2] as f64]
                    }
                    None => m.tint.map_or([110.0, 118.0, 80.0], |t| t.map(f64::from)),
                };
                let k = ((p[0] / CELL_M).round() as i32, (p[1] / CELL_M).round() as i32);
                let e = cells.entry(k).or_insert(([0.0; 4], 0));
                e.0[0] += p[2] as f64;
                for a in 0..3 {
                    e.0[a + 1] += c[a];
                }
                e.1 += 1;
            }
        }
        let height = |k: (i32, i32)| cells.get(&k).map(|(s, n)| (s[0] / *n as f64) as f32);
        let mut index: HashMap<(i32, i32), u32> = HashMap::new();
        let mut keys: Vec<_> = cells.keys().copied().collect();
        keys.sort();
        for k in keys {
            let (s, n) = cells[&k];
            let z = (s[0] / n as f64) as f32;
            // The slope from the neighbours, for the shading.
            let dz = |a: (i32, i32), b: (i32, i32)| match (height(a), height(b)) {
                (Some(x), Some(y)) => (x - y) / (2.0 * CELL_M),
                _ => 0.0,
            };
            let gx = dz((k.0 + 1, k.1), (k.0 - 1, k.1));
            let gy = dz((k.0, k.1 + 1), (k.0, k.1 - 1));
            let l = (gx * gx + gy * gy + 1.0).sqrt();
            let c = [1, 2, 3].map(|a| (s[a] / n as f64) as f32);
            index.insert(k, self.positions.len() as u32);
            self.positions.push([k.0 as f32 * CELL_M, k.1 as f32 * CELL_M, z]);
            self.colours.push(shade(c, [-gx / l, -gy / l, 1.0 / l]));
        }
        let mut quads: Vec<_> = index.keys().copied().collect();
        quads.sort();
        for (x, y) in quads {
            let corner = |dx, dy| index.get(&(x + dx, y + dy)).copied();
            if let (Some(a), Some(b), Some(c), Some(d)) = (corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)) {
                // Counter-clockwise from above.
                self.triangles.push([a, b, c]);
                self.triangles.push([a, c, d]);
                self.layers.extend([0, 0]);
            }
        }
    }

    /// The middle of what's drawn and its largest half-extent across, for framing it.
    pub fn bounds(&self) -> ([f32; 3], f32) {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in &self.positions {
            for a in 0..3 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
        if self.positions.is_empty() {
            return ([0.0; 3], 1.0);
        }
        let mid = [0, 1, 2].map(|a| (lo[a] + hi[a]) / 2.0);
        (mid, ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 2.0).max(1.0))
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(16 + self.positions.len() * 15 + self.triangles.len() * 13);
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&(self.positions.len() as u32).to_le_bytes());
        b.extend_from_slice(&(self.triangles.len() as u32).to_le_bytes());
        for p in &self.positions {
            for v in p {
                b.extend_from_slice(&v.to_le_bytes());
            }
        }
        for c in &self.colours {
            b.extend_from_slice(c);
        }
        for t in &self.triangles {
            for v in t {
                b.extend_from_slice(&v.to_le_bytes());
            }
        }
        b.extend_from_slice(&self.layers);
        b
    }

    /// `None` when `b` isn't a whole preview, or one that points outside itself.
    pub fn decode(b: &[u8]) -> Option<Self> {
        let rest = b.strip_prefix(MAGIC)?;
        let u32_at =
            |s: &[u8], i: usize| -> Option<u32> { Some(u32::from_le_bytes(s.get(i..i + 4)?.try_into().ok()?)) };
        let (nv, nt) = (u32_at(rest, 0)? as usize, u32_at(rest, 4)? as usize);
        let body = &rest[8..];
        let need = nv.checked_mul(15)?.checked_add(nt.checked_mul(13)?)?;
        if body.len() != need {
            return None;
        }
        let f = |i: usize| f32::from_le_bytes(body[i..i + 4].try_into().expect("4 bytes"));
        let positions = (0..nv).map(|k| [f(k * 12), f(k * 12 + 4), f(k * 12 + 8)]).collect();
        let cols = &body[nv * 12..nv * 15];
        let colours = cols.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        let tris = &body[nv * 15..nv * 15 + nt * 12];
        let triangles: Vec<[u32; 3]> = tris
            .chunks_exact(12)
            .map(|t| [0, 4, 8].map(|o| u32::from_le_bytes(t[o..o + 4].try_into().expect("4 bytes"))))
            .collect();
        if triangles.iter().flatten().any(|&i| i as usize >= nv) {
            return None;
        }
        Some(Self {
            positions,
            colours,
            triangles,
            layers: body[nv * 15 + nt * 12..].to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ground_is_binned_and_coloured_from_its_photo_and_survives_a_round_trip() {
        // A 100 m square of ground on a 4 m grid, its photo plain red, and a road strip on it.
        let mut t = Mesh::new("terrain_000", Kind::Terrain);
        for y in 0..=25 {
            for x in 0..=25 {
                t.push_vertex(
                    [x as f32 * 4.0, y as f32 * 4.0, 10.0],
                    [x as f32 / 25.0, y as f32 / 25.0],
                );
            }
        }
        for y in 0..25u32 {
            for x in 0..25u32 {
                let a = y * 26 + x;
                t.push_quad(a, a + 1, a + 27, a + 26);
            }
        }
        t.compute_normals();
        t.image = Some(0);
        let mut img = Image::new(8, 8);
        for y in 0..8 {
            for x in 0..8 {
                img.put(x, y, [200, 0, 0, 255]);
            }
        }
        let mut road = Mesh::new("road_000", Kind::Road);
        let r = [
            [0.0, 48.0, 10.3],
            [100.0, 48.0, 10.3],
            [100.0, 52.0, 10.3],
            [0.0, 52.0, 10.3],
        ]
        .map(|p| road.push_vertex(p, [0.0; 2]));
        road.push_quad(r[0], r[1], r[2], r[3]);
        road.compute_normals();
        let p = Preview::build(&[t, road], &[img], &[[50.0, 20.0, 10.0, 12.0]]);
        let ground = p.layers.iter().filter(|&&l| l == 0).count();
        // 100 m in 12 m cells: about 9 by 9 cells, 8 by 8 quads.
        assert!((100..=200).contains(&ground), "{ground}");
        assert_eq!(p.layers.iter().filter(|&&l| l == LAYER_ROAD).count(), 2);
        assert_eq!(
            p.layers.iter().filter(|&&l| l == LAYER_OBJECT).count(),
            2,
            "a tree's two triangles"
        );
        // Flat ground under a high sun: red, a little shaded.
        assert!(p.colours[0][0] > 150 && p.colours[0][1] == 0);
        assert_eq!(p.triangles.len(), p.layers.len());
        let (mid, half) = p.bounds();
        assert!((mid[0] - 50.0).abs() < 7.0 && half > 45.0);
        let back = Preview::decode(&p.encode()).expect("decodes");
        assert_eq!(back, p);
        assert!(Preview::decode(&p.encode()[..40]).is_none());
        assert!(Preview::decode(b"nonsense").is_none());
    }
}
