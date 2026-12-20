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
        out.objects(meshes, trees);
        out
    }

    /// As `build`, with the far ground too (coarse, out to kilometres), in the near ground's mean
    /// colour, and sea blue where it lies at `sea` (the sea's height in the meshes' frame) or
    /// below: for a picture, where the near ground would otherwise float in the sky.
    pub fn build_with_far(meshes: &[Mesh], images: &[Image], trees: &[[f32; 4]], sea: f32) -> Self {
        let mut out = Self::default();
        out.ground(meshes, images);
        let n = out.colours.len().max(1) as f32;
        let mean = [0, 1, 2].map(|k| out.colours.iter().map(|c| c[k] as f32).sum::<f32>() / n);
        let c = if out.colours.is_empty() {
            [104.0, 108.0, 78.0]
        } else {
            mean.map(|v| v * 1.1)
        };
        out.objects(meshes, trees);
        for m in meshes.iter().filter(|m| m.kind == Kind::Terrain && m.style == 2) {
            let base = out.positions.len() as u32;
            for (p, n) in m.positions.iter().zip(&m.normals) {
                out.positions.push(*p);
                // The far ground lies a metre under the DEM.
                out.colours.push(if p[2] <= sea { [46, 92, 128] } else { shade(c, *n) });
            }
            for t in &m.triangles {
                out.triangles.push(t.map(|i| i + base));
                out.layers.push(0);
            }
        }
        out
    }

    fn objects(&mut self, meshes: &[Mesh], trees: &[[f32; 4]]) {
        let out = self;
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

    /// A picture of the model, `w` by `h`, seen from `eye` looking at `target` (east, north, up),
    /// `fov_deg` from top to bottom: a z-buffer rasteriser, colours blended across each triangle,
    /// a sky behind. For a card or a thumbnail; nothing nearer than a metre is drawn.
    pub fn render(&self, w: u32, h: u32, eye: [f32; 3], target: [f32; 3], fov_deg: f32) -> Image {
        let norm = |v: [f32; 3]| {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
            v.map(|x| x / l)
        };
        let f = norm([target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]]);
        let r = norm([f[1], -f[0], 0.0]);
        let u = [
            r[1] * f[2] - r[2] * f[1],
            r[2] * f[0] - r[0] * f[2],
            r[0] * f[1] - r[1] * f[0],
        ];
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let focal = h as f32 / 2.0 / (fov_deg.to_radians() / 2.0).tan();
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        // Each vertex on the picture, with its depth.
        let px: Vec<[f32; 3]> = self
            .positions
            .iter()
            .map(|p| {
                let d = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
                let (x, y, z) = (dot(d, r), dot(d, u), dot(d, f));
                [cx + x / z.max(1e-3) * focal, cy - y / z.max(1e-3) * focal, z]
            })
            .collect();
        let mut img = Image::new(w, h);
        // A sky: pale at the horizon, deeper blue up high.
        for y in 0..h {
            let t = y as f32 / h as f32;
            let c = [
                (118.0 + 84.0 * t) as u8,
                (158.0 + 62.0 * t) as u8,
                (206.0 + 30.0 * t) as u8,
                255,
            ];
            for x in 0..w {
                img.put(x, y, c);
            }
        }
        let mut depth = vec![f32::MAX; (w * h) as usize];
        for t in &self.triangles {
            let [a, b, c] = t.map(|i| px[i as usize]);
            if a[2] < 1.0 || b[2] < 1.0 || c[2] < 1.0 {
                continue;
            }
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if area.abs() < 1e-6 {
                continue;
            }
            let x0 = a[0].min(b[0]).min(c[0]).floor().max(0.0) as i64;
            let x1 = a[0].max(b[0]).max(c[0]).ceil().min(w as f32 - 1.0) as i64;
            let y0 = a[1].min(b[1]).min(c[1]).floor().max(0.0) as i64;
            let y1 = a[1].max(b[1]).max(c[1]).ceil().min(h as f32 - 1.0) as i64;
            if x0 > x1 || y0 > y1 {
                continue;
            }
            let cols = t.map(|i| self.colours[i as usize].map(f32::from));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let (sx, sy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = ((b[0] - sx) * (c[1] - sy) - (b[1] - sy) * (c[0] - sx)) / area;
                    let w1 = ((c[0] - sx) * (a[1] - sy) - (c[1] - sy) * (a[0] - sx)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let z = w0 * a[2] + w1 * b[2] + w2 * c[2];
                    let k = (y as u32 * w + x as u32) as usize;
                    if z >= depth[k] {
                        continue;
                    }
                    depth[k] = z;
                    let col = [0, 1, 2].map(|i| (w0 * cols[0][i] + w1 * cols[1][i] + w2 * cols[2][i]) as u8);
                    img.put(x as u32, y as u32, [col[0], col[1], col[2], 255]);
                }
            }
        }
        img
    }

    /// Where to stand for a picture of the whole model: from the south-west, high, framing it.
    pub fn overview(&self) -> ([f32; 3], [f32; 3]) {
        let (mid, half) = self.bounds();
        let (yaw, pitch, dist) = (-2.3f32, 0.55f32, half * 1.35);
        let eye = [
            mid[0] + dist * pitch.cos() * yaw.cos(),
            mid[1] + dist * pitch.cos() * yaw.sin(),
            mid[2] + dist * pitch.sin(),
        ];
        (eye, mid)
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

    #[test]
    fn a_render_shows_the_ground_under_the_sky_and_hides_what_is_behind() {
        // A green ground square, and a red one 10 m under it (hidden), seen from above at a slant.
        let mut p = Preview::default();
        for (z, c) in [(0.0f32, [0u8, 200, 0]), (-10.0, [200, 0, 0])] {
            let base = p.positions.len() as u32;
            for q in [[-50.0, -50.0], [50.0, -50.0], [50.0, 50.0], [-50.0, 50.0]] {
                p.positions.push([q[0], q[1], z]);
                p.colours.push(c);
            }
            p.triangles
                .extend([[base, base + 1, base + 2], [base, base + 2, base + 3]]);
            p.layers.extend([0, 0]);
        }
        let img = p.render(160, 90, [0.0, -120.0, 60.0], [0.0, 0.0, 0.0], 50.0);
        let mid = img.get(80, 60);
        assert_eq!((mid[0], mid[1]), (0, 200), "the ground, not what is under it");
        let sky = img.get(80, 1);
        assert!(sky[2] > 200 && sky[1] < sky[2], "{sky:?}");
        let (eye, target) = p.overview();
        assert!(eye[2] > target[2]);
        // The far ground at sea level is the sea's blue.
        let mut far = Mesh::new("far_000", Kind::Terrain);
        far.style = 2;
        let v = [[0.0, 0.0, -101.0], [32.0, 0.0, -101.0], [0.0, 32.0, -50.0]].map(|q| far.push_vertex(q, [0.0; 2]));
        far.triangles.push(v);
        far.compute_normals();
        let w = Preview::build_with_far(&[far], &[], &[], -100.0);
        assert_eq!(w.colours[0], [46, 92, 128]);
        assert_ne!(w.colours[2], [46, 92, 128]);
    }
}
