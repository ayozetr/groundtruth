//! Sprite images drawn by our own code, shared by every exporter.

use gt_mesh::Image;

fn hash(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.0
}

/// A fence of posts and chain-link wire, 128 x 128: a post in the middle of each 2 m tile, a
/// tension wire along the top and a diamond mesh of wire (20 cm) between, the rest transparent. `v` from
/// 0.1 m below the ground (bottom) to the fence's top.
pub fn wire_fence() -> Image {
    let (w, h) = (128u32, 128u32);
    let mut img = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 + 0.5) / w as f32, 1.0 - (y as f32 + 0.5) / h as f32);
            let metal = |g: f32| {
                let g = (g * (0.9 + 0.1 * hash(x, y, 91))) as u8;
                [g, g, (g as f32 * 1.03).min(255.0) as u8, 255]
            };
            // A 20 cm diamond over the 2 m tile (u) and about 1.5 m of height (v).
            let (a, b) = (u * 10.0 + v * 7.5, u * 10.0 - v * 7.5);
            let wire = a.fract() < 0.1 || b.rem_euclid(1.0) < 0.1;
            let c = if (u - 0.5).abs() < 0.02 {
                metal(96.0)
            } else if v > 0.96 || (0.08..0.11).contains(&v) {
                metal(150.0)
            } else if wire && v > 0.08 {
                metal(170.0)
            } else {
                [0, 0, 0, 0]
            };
            img.put(x, y, c);
        }
    }
    img
}

/// A wooden fence, 128 x 64: a post in the middle of each 2 m tile and two rails across, weathered
/// brown, the rest transparent. `v` from 0.1 m below the ground to the fence's top.
pub fn wood_fence() -> Image {
    let (w, h) = (128u32, 64u32);
    let mut img = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 + 0.5) / w as f32, 1.0 - (y as f32 + 0.5) / h as f32);
            let grain = 0.8 + 0.2 * hash(x / 3, y, 93);
            let wood = |k: f32| {
                let k = k * grain;
                [(128.0 * k) as u8, (96.0 * k) as u8, (66.0 * k) as u8, 255]
            };
            let c = if (u - 0.5).abs() < 0.035 {
                wood(0.85)
            } else if (0.42..0.52).contains(&v) || (0.84..0.95).contains(&v) {
                wood(1.0)
            } else {
                [0, 0, 0, 0]
            };
            img.put(x, y, c);
        }
    }
    img
}

/// A shrub, 128 x 128: a round, ragged bush of small leaves from the ground up, transparent round
/// it. Alpha is 0 or 255 (for alpha testing).
pub fn shrub() -> Image {
    let s = 128u32;
    let mut img = Image::new(s, s);
    for y in 0..s {
        for x in 0..s {
            let (u, v) = ((x as f32 + 0.5) / s as f32 - 0.5, (y as f32 + 0.5) / s as f32);
            // A rounded clump sitting on the ground (`v` 1 at the foot), its edge ragged by leaf
            // clumps.
            let ragged = 1.0 + 0.12 * (hash(x / 6, y / 6, 95) - 0.5);
            let inside = v < 0.99 && (u / 0.46).powi(2) + ((v - 0.58) / 0.42).powi(2) < ragged;
            let leaf = hash(x / 2, y / 2, 97);
            let c = if inside && leaf > 0.12 {
                let light = 0.65 + 0.35 * (1.0 - v) + 0.2 * leaf;
                [(58.0 * light) as u8, (88.0 * light) as u8, (40.0 * light) as u8, 255]
            } else {
                [0, 0, 0, 0]
            };
            img.put(x, y, c);
        }
    }
    img
}

/// A guardrail, 128 x 64: a galvanised W-beam along the top and a post in the middle of each tile,
/// the rest transparent (alpha 0) for alpha testing. `u` runs along the rail, a tile every 2 m;
/// `v` from 0.15 m below the road (bottom) to 0.85 m above it (top).
pub fn guardrail() -> Image {
    let (w, h) = (128u32, 64u32);
    let mut img = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 + 0.5) / w as f32, 1.0 - (y as f32 + 0.5) / h as f32);
            let grain = 0.92 + 0.08 * hash(x, y, 81);
            let grey = |c: f32, k: f32| {
                let g = (c * k * grain).clamp(0.0, 255.0) as u8;
                [g, g, (g as f32 * 1.02).min(255.0) as u8, 255]
            };
            // The beam, 0.55 to 0.85 m up: two ridges and a groove, lit from above.
            let c = if v > 0.7 {
                let ridge = ((v - 0.7) / 0.3 * std::f32::consts::TAU).cos();
                grey(184.0, 0.82 + 0.16 * ridge)
            } else if (u - 0.5).abs() < 0.04 && v > 0.08 {
                grey(124.0, 0.9)
            } else {
                [0, 0, 0, 0]
            };
            img.put(x, y, c);
        }
    }
    img
}

/// A pine seen from the side, 256 x 512, transparent around it: a short trunk under a tall, ragged
/// crown, lit from the upper left. Alpha is 0 or 255 (for alpha testing).
pub fn pine() -> Image {
    let (w, h) = (256u32, 512u32);
    let mut img = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 + 0.5) / w as f32 - 0.5, (y as f32 + 0.5) / h as f32);
            // The crown from v = 0.02 (top) to 0.85, widest near the bottom; tiers of branches make
            // the edge ragged.
            // The crown's lower edge is ragged: lowest branches hang to different depths.
            let bottom = 0.76 + 0.1 * hash(x / 10, 0, 5);
            let crown = if (0.02..bottom).contains(&v) {
                let t = (v - 0.02) / 0.83;
                let tier = 0.75 + 0.25 * ((t * 9.0).fract());
                let edge = 0.46 * t.powf(0.8) * tier * (0.9 + 0.2 * hash(y / 6, x / 6, 3));
                u.abs() < edge
            } else {
                false
            };
            let trunk = v >= 0.7 && u.abs() < 0.035;
            let c = if crown {
                let n = hash(x / 3, y / 3, 7);
                let light = 0.75 + 0.35 * (0.5 - u) - 0.25 * (n > 0.8) as u8 as f32 + 0.15 * (1.0 - v);
                let base = [48.0, 74.0, 40.0];
                let k = light * (0.85 + 0.3 * n);
                [(base[0] * k) as u8, (base[1] * k) as u8, (base[2] * k) as u8, 255]
            } else if trunk {
                let k = 0.8 + 0.3 * hash(x, y / 4, 11);
                [(92.0 * k) as u8, (66.0 * k) as u8, (44.0 * k) as u8, 255]
            } else {
                // Transparent texels carry the crown's colour, so filtering at the edge doesn't halo.
                [44, 66, 36, 0]
            };
            img.put(x, y, c);
        }
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rail_shows_its_beam_and_posts_and_nothing_else() {
        let img = guardrail();
        let alpha = |x: u32, y: u32| img.rgba[((y * img.width + x) * 4 + 3) as usize];
        assert_eq!(alpha(10, 5), 255, "beam near the top");
        assert_eq!(alpha(64, 40), 255, "post in the middle");
        assert_eq!(alpha(10, 40), 0, "see-through between posts");
        assert!(img.rgba.chunks(4).all(|p| p[3] == 0 || p[3] == 255));
    }

    #[test]
    fn pine_has_a_crown_a_trunk_and_clear_corners() {
        let p = pine();
        assert_eq!((p.width, p.height), (256, 512));
        assert_eq!(p.get(128, 300)[3], 255, "crown");
        // The lower edge isn't one straight row (columns clear of the trunk).
        let lowest: Vec<u32> = (40..216)
            .step_by(8)
            .filter(|x| !(110..146).contains(x))
            .filter_map(|x| (0..512).rev().find(|&y| p.get(x, y)[3] == 255))
            .collect();
        assert!(lowest.len() > 10, "{lowest:?}");
        assert!(
            lowest.iter().max().unwrap() - lowest.iter().min().unwrap() > 10,
            "{lowest:?}"
        );
        assert_eq!(p.get(128, 500)[3], 255, "trunk");
        assert_eq!(p.get(2, 2)[3], 0, "corner");
        assert_eq!(p.get(10, 505)[3], 0, "beside the trunk");
        assert!(p.rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 0 || px[3] == 255));
    }
}
