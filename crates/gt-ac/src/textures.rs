//! Procedural, tileable textures: our own, so a track carries no third-party image.

use crate::dds::Image;

fn hash(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.0
}

/// Value noise that wraps every `period` lattice cells, so the texture tiles without a seam.
fn noise(u: f32, v: f32, period: u32, seed: u32) -> f32 {
    let (x, y) = (u * period as f32, v * period as f32);
    let (x0, y0) = (x.floor(), y.floor());
    let (tx, ty) = (x - x0, y - y0);
    let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
    let w = |a: f32| (a as i64).rem_euclid(period as i64) as u32;
    let (xa, xb, ya, yb) = (w(x0), w(x0 + 1.0), w(y0), w(y0 + 1.0));
    let top = hash(xa, ya, seed) * (1.0 - sx) + hash(xb, ya, seed) * sx;
    let bottom = hash(xa, yb, seed) * (1.0 - sx) + hash(xb, yb, seed) * sx;
    top * (1.0 - sy) + bottom * sy
}

/// Several octaves, 0..1.
fn fbm(u: f32, v: f32, period: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut total) = (0.0, 1.0, 0.0);
    for o in 0..5 {
        sum += noise(u, v, period << o, seed + o) * amp;
        total += amp;
        amp *= 0.5;
    }
    sum / total
}

fn shade(base: [f32; 3], k: f32) -> [u8; 4] {
    let c = base.map(|c| (c * k).clamp(0.0, 255.0) as u8);
    [c[0], c[1], c[2], 255]
}

/// Asphalt, unpainted: the lines are meshes of their own (`Kind::Marking`), where the road has
/// them. `u` runs across the carriageway, `v` along it; the image covers `ROAD_REPEAT_M` metres.
pub fn road() -> Image {
    let (w, h) = (256u32, 1024u32);
    let mut img = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let grain = fbm(u, v * 4.0, 16, 7);
            let fine = hash(x, y, 11);
            let k = 0.85 + 0.25 * grain + 0.10 * (fine - 0.5);
            img.put(x, y, shade([72.0, 72.0, 74.0], k));
        }
    }
    img
}

/// Road paint: off-white, a little worn.
pub fn paint() -> Image {
    textured(64, [226.0, 226.0, 219.0], 13, 0.08)
}

/// An unsealed road, `u` across and `v` along as the asphalt: two darker, compacted wheel paths per
/// lane, loose stones between and beside them. `loose` darkens it towards forest soil and roughens it.
fn unsealed(base: [f32; 3], seed: u32, loose: bool) -> Image {
    let (w, h) = (256u32, 1024u32);
    let mut img = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let grain = fbm(u, v * 4.0, 16, seed);
            let blotch = fbm(u * 0.5, v, 4, seed + 7);
            // Wheel paths at a quarter and three quarters across, about 0.4 of a lane wide.
            let path = [0.17f32, 0.37, 0.63, 0.83]
                .iter()
                .map(|c| (1.0 - ((u - c).abs() / 0.07)).max(0.0))
                .fold(0.0f32, f32::max);
            let stone = hash(x, y, seed + 3) > if loose { 0.985 } else { 0.97 };
            let mut k = 0.82 + 0.3 * grain + (if loose { 0.25 } else { 0.12 }) * (blotch - 0.5);
            k -= path * if loose { 0.2 } else { 0.12 };
            let mut c = shade(base, k);
            if stone && path < 0.5 {
                c = shade([200.0, 195.0, 185.0], 0.8 + 0.3 * grain);
            }
            img.put(x, y, c);
        }
    }
    img
}

/// Compacted gravel: grey-brown.
pub fn gravel_road() -> Image {
    unsealed([128.0, 118.0, 102.0], 41, false)
}

/// Dirt: browner and darker, with deeper ruts.
pub fn dirt_road() -> Image {
    unsealed([108.0, 86.0, 62.0], 51, true)
}

/// Facade plaster colours: whitewash, cream, ochre.
pub const FACADE_COLOURS: [[f32; 3]; 3] = [[226.0, 220.0, 206.0], [222.0, 204.0, 168.0], [204.0, 166.0, 112.0]];

/// One bay of a rendered facade, 3 m across and one 3 m floor up: plaster of the given colour with
/// a window (dark glass in a frame, a sill below) in the upper part.
pub fn facade(plaster: [f32; 3]) -> Image {
    let s = 256u32;
    let mut img = Image::new(s, s);
    for y in 0..s {
        for x in 0..s {
            let (u, v) = ((x as f32 + 0.5) / s as f32, (y as f32 + 0.5) / s as f32);
            let grain = fbm(u, v, 8, 61);
            let mut c = shade(plaster, 0.9 + 0.12 * grain);
            // Window: 1.2 m wide, 1.3 m tall, its top 0.5 m below the floor above.
            let (wx, wy0, wy1) = ((u - 0.5).abs(), 0.17, 0.6);
            if wx < 0.2 + 0.02 && v > wy0 - 0.02 && v < wy1 + 0.02 {
                c = shade([200.0, 196.0, 186.0], 0.85 + 0.1 * grain); // frame
            }
            if wx < 0.2 && v > wy0 && v < wy1 {
                let reflect = 0.35 + 0.25 * (1.0 - (v - wy0) / (wy1 - wy0)) + 0.1 * grain;
                c = shade([70.0, 84.0, 96.0], reflect * 1.6);
            }
            if wx < 0.24 && (wy1 + 0.02..wy1 + 0.05).contains(&v) {
                c = shade([180.0, 176.0, 168.0], 0.9); // sill
            }
            img.put(x, y, c);
        }
    }
    img
}

/// A marker post round its four sides (`v` 0 at the top, 1.2 m down to 0.2 m under the ground):
/// white, with a black band near the top and a reflector in it.
pub fn marker_post() -> Image {
    let (w, h) = (64u32, 128u32);
    let mut img = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let grain = 0.94 + 0.06 * fbm(u, v, 8, 87);
            // Each side is a quarter of `u`; the band from 0.12 to 0.3 of the height.
            let side = (u * 4.0).fract();
            let c = if (0.12..0.3).contains(&v) {
                if (0.3..0.7).contains(&side) && (0.17..0.25).contains(&v) {
                    shade([235.0, 225.0, 205.0], 1.0)
                } else {
                    shade([28.0, 28.0, 30.0], grain)
                }
            } else {
                shade([238.0, 238.0, 232.0], grain)
            };
            img.put(x, y, c);
        }
    }
    img
}

/// Bare rock, 2 m square: grey with lichen-brown patches and dark cracks.
pub fn rock() -> Image {
    let s = 128u32;
    let mut img = Image::new(s, s);
    for y in 0..s {
        for x in 0..s {
            let (u, v) = ((x as f32 + 0.5) / s as f32, (y as f32 + 0.5) / s as f32);
            let grain = fbm(u, v, 16, 89);
            let patch = fbm(u, v, 4, 91);
            let crack = if (fbm(u, v, 8, 93) - 0.5).abs() < 0.015 {
                0.6
            } else {
                1.0
            };
            let base = if patch > 0.62 {
                [124.0, 112.0, 92.0]
            } else {
                [128.0, 124.0, 118.0]
            };
            img.put(x, y, shade(base, (0.75 + 0.4 * grain) * crack));
        }
    }
    img
}

/// A clipped hedge, 2 m square: dense leaves in several greens, darker in the gaps.
pub fn hedge() -> Image {
    let s = 256u32;
    let mut img = Image::new(s, s);
    for y in 0..s {
        for x in 0..s {
            let (u, v) = ((x as f32 + 0.5) / s as f32, (y as f32 + 0.5) / s as f32);
            let leaves = fbm(u, v, 32, 81);
            let gaps = fbm(u, v, 8, 83);
            let k = 0.55 + 0.6 * leaves - 0.25 * (gaps - 0.5).max(0.0);
            img.put(x, y, shade([62.0, 98.0, 44.0], k));
        }
    }
    img
}

/// Cast concrete, 4 m square: grey with a fine grain, the faint lines of its formwork boards every
/// 0.5 m, and darker streaks run down from them.
pub fn concrete() -> Image {
    let s = 256u32;
    let mut img = Image::new(s, s);
    for y in 0..s {
        for x in 0..s {
            let (u, v) = ((x as f32 + 0.5) / s as f32, (y as f32 + 0.5) / s as f32);
            let grain = fbm(u, v, 16, 71);
            let streak = fbm(u, 0.5, 32, 73);
            let board = if (v * 8.0).fract() < 0.03 { 0.9 } else { 1.0 };
            img.put(
                x,
                y,
                shade([158.0, 156.0, 148.0], (0.86 + 0.14 * grain - 0.08 * streak) * board),
            );
        }
    }
    img
}

/// A dry-stone wall: rows of irregular stones in dark joints. A tile is 2 m by 2 m.
pub fn stone_wall() -> Image {
    let s = 256u32;
    let mut img = Image::new(s, s);
    let rows = 7u32;
    for y in 0..s {
        let row = y * rows / s;
        let in_row = (y * rows % s) as f32 / s as f32;
        for x in 0..s {
            // Each row splits into stones of uneven width, offset from the row below.
            let u = (x as f32 / s as f32 + hash(row, 0, 5) * 0.5) % 1.0;
            let cells = 6u32;
            let mut edge = 0.0f32;
            let mut stone = 0u32;
            for c in 0..cells {
                edge += (0.6 + 0.8 * hash(row, c, 9)) / cells as f32 * (cells as f32 / 6.0);
                if u < edge.min(1.0) || c == cells - 1 {
                    stone = c;
                    break;
                }
            }
            let start = (0..stone)
                .map(|c| (0.6 + 0.8 * hash(row, c, 9)) / cells as f32)
                .sum::<f32>();
            let joint_u = (u - start).abs() < 0.012;
            let joint_v = !(0.06..0.94).contains(&in_row);
            let grain = fbm(x as f32 / s as f32, y as f32 / s as f32, 16, 91);
            let tone = 0.75 + 0.35 * hash(row, stone, 17);
            let c = if joint_u || joint_v {
                shade([52.0, 48.0, 44.0], 0.9 + 0.2 * grain)
            } else {
                shade([128.0, 120.0, 108.0], tone * (0.85 + 0.3 * grain))
            };
            img.put(x, y, c);
        }
    }
    img
}

/// A flat roof: grey concrete with darker patches.
pub fn roof() -> Image {
    textured(256, [128.0, 124.0, 118.0], 71, 0.35)
}

/// Short grass for the verges.
pub fn grass() -> Image {
    textured(512, [74.0, 104.0, 46.0], 21, 0.35)
}

/// The wider ground: drier grass and earth.
pub fn ground() -> Image {
    textured(512, [98.0, 102.0, 62.0], 31, 0.45)
}

fn textured(size: u32, base: [f32; 3], seed: u32, contrast: f32) -> Image {
    let mut img = Image::new(size, size);
    for y in 0..size {
        for x in 0..size {
            let (u, v) = ((x as f32 + 0.5) / size as f32, (y as f32 + 0.5) / size as f32);
            let n = fbm(u, v, 8, seed);
            let k = 1.0 + contrast * (n - 0.5) + 0.12 * (hash(x, y, seed + 99) - 0.5);
            img.put(x, y, shade(base, k));
        }
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_tiles_seamlessly() {
        for i in 0..20 {
            let v = i as f32 / 20.0;
            assert!((noise(0.0, v, 8, 3) - noise(1.0, v, 8, 3)).abs() < 1e-5);
            assert!((noise(v, 0.0, 8, 3) - noise(v, 1.0, 8, 3)).abs() < 1e-5);
        }
    }

    #[test]
    fn the_road_is_bare_asphalt_and_the_paint_is_white() {
        let img = road();
        assert!(img.rgba.chunks(4).all(|p| p[0] < 140), "a line left in the asphalt");
        assert!(paint().rgba.chunks(4).all(|p| p[0] > 180));
    }
}
