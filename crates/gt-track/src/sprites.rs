//! Sprite images drawn by our own code, shared by every exporter.

use gt_mesh::Image;

fn hash(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.0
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
