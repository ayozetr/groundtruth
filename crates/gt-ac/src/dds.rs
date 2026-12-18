//! DDS textures for the KN5, with full mip chains: DXT1 (BC1, opaque, 8 bytes per 4x4 block) for
//! everything Groundtruth draws, and uncompressed BGRA as a fallback.
//!
//! DXT1 is eight times smaller than BGRA, which matters once every terrain tile carries its own
//! orthophoto. The encoder is a simple one: each block's endpoints are the corners of its colour
//! bounding box along the block's main diagonal (picked from the channels' covariance signs), inset
//! a little, and each pixel takes the nearest of the four palette colours. A block with any
//! transparent pixel (alpha under 128) uses DXT1's three-colour mode, whose fourth index is
//! transparent: 1-bit alpha, enough for alpha-tested sprites.

pub use gt_mesh::Image;

const DDSD_CAPS: u32 = 0x1;
const DDSD_HEIGHT: u32 = 0x2;
const DDSD_WIDTH: u32 = 0x4;
const DDSD_PITCH: u32 = 0x8;
const DDSD_PIXELFORMAT: u32 = 0x1000;
const DDSD_MIPMAPCOUNT: u32 = 0x20000;
const DDSD_LINEARSIZE: u32 = 0x80000;
const DDPF_ALPHAPIXELS: u32 = 0x1;
const DDPF_FOURCC: u32 = 0x4;
const DDPF_RGB: u32 = 0x40;
const DDSCAPS_COMPLEX: u32 = 0x8;
const DDSCAPS_TEXTURE: u32 = 0x1000;
const DDSCAPS_MIPMAP: u32 = 0x400000;

struct Header {
    flags: u32,
    pitch_or_size: u32,
    pf_flags: u32,
    fourcc: [u8; 4],
    bits: u32,
    masks: [u32; 4],
}

fn header(img: &Image, mips: usize, h: Header) -> Vec<u8> {
    let mut out = Vec::with_capacity(128);
    let mut u = |v: u32| out.extend_from_slice(&v.to_le_bytes());
    u(u32::from_le_bytes(*b"DDS "));
    u(124);
    u(DDSD_CAPS | DDSD_HEIGHT | DDSD_WIDTH | DDSD_PIXELFORMAT | DDSD_MIPMAPCOUNT | h.flags);
    u(img.height);
    u(img.width);
    u(h.pitch_or_size);
    u(0);
    u(mips as u32);
    for _ in 0..11 {
        u(0);
    }
    u(32);
    u(h.pf_flags);
    u(u32::from_le_bytes(h.fourcc));
    u(h.bits);
    for m in h.masks {
        u(m);
    }
    u(DDSCAPS_TEXTURE | DDSCAPS_MIPMAP | DDSCAPS_COMPLEX);
    for _ in 0..4 {
        u(0);
    }
    out
}

/// Uncompressed 32-bit BGRA.
pub fn encode_bgra(img: &Image) -> Vec<u8> {
    let levels = img.mips();
    let mut out = header(
        img,
        levels.len(),
        Header {
            flags: DDSD_PITCH,
            pitch_or_size: img.width * 4,
            pf_flags: DDPF_RGB | DDPF_ALPHAPIXELS,
            fourcc: [0; 4],
            bits: 32,
            // R in bits 16-23, G 8-15, B 0-7, A 24-31: bytes B, G, R, A.
            masks: [0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0xff00_0000],
        },
    );
    for l in &levels {
        for px in l.rgba.as_chunks::<4>().0.iter() {
            out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    out
}

/// DXT1 (BC1), with 1-bit alpha where the image has transparent pixels.
pub fn encode_dxt1(img: &Image) -> Vec<u8> {
    let levels = img.mips();
    let blocks = |w: u32, h: u32| w.div_ceil(4).max(1) * h.div_ceil(4).max(1);
    let mut out = header(
        img,
        levels.len(),
        Header {
            flags: DDSD_LINEARSIZE,
            pitch_or_size: blocks(img.width, img.height) * 8,
            pf_flags: DDPF_FOURCC,
            fourcc: *b"DXT1",
            bits: 0,
            masks: [0; 4],
        },
    );
    for l in &levels {
        for by in (0..l.height).step_by(4) {
            for bx in (0..l.width).step_by(4) {
                let mut block = [[0u8; 4]; 16];
                for (k, px) in block.iter_mut().enumerate() {
                    // Blocks past the edge of a small mip repeat its last row and column.
                    let x = (bx + (k as u32 % 4)).min(l.width - 1);
                    let y = (by + (k as u32 / 4)).min(l.height - 1);
                    *px = l.get(x, y);
                }
                out.extend_from_slice(&bc1_block(&block));
            }
        }
    }
    out
}

fn to565(c: [f32; 3]) -> u16 {
    let r = (c[0].clamp(0.0, 255.0) * 31.0 / 255.0).round() as u16;
    let g = (c[1].clamp(0.0, 255.0) * 63.0 / 255.0).round() as u16;
    let b = (c[2].clamp(0.0, 255.0) * 31.0 / 255.0).round() as u16;
    (r << 11) | (g << 5) | b
}

fn from565(v: u16) -> [f32; 3] {
    let (r, g, b) = ((v >> 11) & 31, (v >> 5) & 63, v & 31);
    [
        (r as f32) * 255.0 / 31.0,
        (g as f32) * 255.0 / 63.0,
        (b as f32) * 255.0 / 31.0,
    ]
}

fn bc1_block(px: &[[u8; 4]; 16]) -> [u8; 8] {
    let transparent: Vec<bool> = px.iter().map(|p| p[3] < 128).collect();
    if transparent.iter().any(|&t| t) {
        return bc1_block_alpha(px, &transparent);
    }
    let f: Vec<[f32; 3]> = px.iter().map(|p| [p[0], p[1], p[2]].map(f32::from)).collect();
    let mean = (0..3)
        .map(|c| f.iter().map(|p| p[c]).sum::<f32>() / 16.0)
        .collect::<Vec<_>>();
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &f {
        for c in 0..3 {
            lo[c] = lo[c].min(p[c]);
            hi[c] = hi[c].max(p[c]);
        }
    }
    // Pick the bounding box's diagonal the colours lie along: flip G and B against R when they vary
    // the opposite way.
    for c in 1..3 {
        let cov: f32 = f.iter().map(|p| (p[0] - mean[0]) * (p[c] - mean[c])).sum();
        if cov < 0.0 {
            std::mem::swap(&mut lo[c], &mut hi[c]);
        }
    }
    let inset = |a: f32, b: f32| (a + (b - a) / 16.0, b - (b - a) / 16.0);
    for c in 0..3 {
        (lo[c], hi[c]) = inset(lo[c], hi[c]);
    }
    let (mut c0, mut c1) = (to565(hi), to565(lo));
    if c0 < c1 {
        std::mem::swap(&mut c0, &mut c1);
    }
    let mut indices = 0u32;
    if c0 != c1 {
        // Four-colour mode needs c0 > c1.
        let (e0, e1) = (from565(c0), from565(c1));
        let palette = [
            e0,
            e1,
            [0, 1, 2].map(|k| (2.0 * e0[k] + e1[k]) / 3.0),
            [0, 1, 2].map(|k| (e0[k] + 2.0 * e1[k]) / 3.0),
        ];
        for (k, p) in f.iter().enumerate() {
            let best = (0..4)
                .min_by(|&a, &b| {
                    let d = |q: &[f32; 3]| (0..3).map(|c| (q[c] - p[c]).powi(2)).sum::<f32>();
                    d(&palette[a]).total_cmp(&d(&palette[b]))
                })
                .expect("four entries");
            indices |= (best as u32) << (2 * k);
        }
    }
    let mut out = [0u8; 8];
    out[0..2].copy_from_slice(&c0.to_le_bytes());
    out[2..4].copy_from_slice(&c1.to_le_bytes());
    out[4..8].copy_from_slice(&indices.to_le_bytes());
    out
}

/// Three-colour mode (c0 <= c1): c0, c1, their mean, and index 3 transparent.
fn bc1_block_alpha(px: &[[u8; 4]; 16], transparent: &[bool]) -> [u8; 8] {
    let opaque: Vec<[f32; 3]> = px
        .iter()
        .zip(transparent)
        .filter(|(_, t)| !**t)
        .map(|(p, _)| [p[0], p[1], p[2]].map(f32::from))
        .collect();
    let mut out = [0u8; 8];
    if opaque.is_empty() {
        out[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        return out;
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &opaque {
        for c in 0..3 {
            lo[c] = lo[c].min(p[c]);
            hi[c] = hi[c].max(p[c]);
        }
    }
    let (mut c0, mut c1) = (to565(lo), to565(hi));
    if c0 > c1 {
        std::mem::swap(&mut c0, &mut c1);
    }
    let (e0, e1) = (from565(c0), from565(c1));
    let palette = [e0, e1, [0, 1, 2].map(|k| (e0[k] + e1[k]) / 2.0)];
    let mut indices = 0u32;
    for (k, p) in px.iter().enumerate() {
        let index = if transparent[k] {
            3
        } else {
            let p = [p[0], p[1], p[2]].map(f32::from);
            let d = |q: &[f32; 3]| (0..3).map(|c| (q[c] - p[c]).powi(2)).sum::<f32>();
            (0..3)
                .min_by(|&a, &b| d(&palette[a]).total_cmp(&d(&palette[b])))
                .expect("three entries") as u32
        };
        indices |= index << (2 * k);
    }
    out[0..2].copy_from_slice(&c0.to_le_bytes());
    out[2..4].copy_from_slice(&c1.to_le_bytes());
    out[4..8].copy_from_slice(&indices.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decodes the top level of a DXT1 file, for checking the encoder.
    fn decode_dxt1(dds: &[u8], w: u32, h: u32) -> Image {
        let mut img = Image::new(w, h);
        let mut o = 128;
        for by in (0..h).step_by(4) {
            for bx in (0..w).step_by(4) {
                let c0 = u16::from_le_bytes([dds[o], dds[o + 1]]);
                let c1 = u16::from_le_bytes([dds[o + 2], dds[o + 3]]);
                let idx = u32::from_le_bytes(dds[o + 4..o + 8].try_into().unwrap());
                let (e0, e1) = (from565(c0), from565(c1));
                let pal = if c0 > c1 {
                    [
                        e0,
                        e1,
                        [0, 1, 2].map(|k| (2.0 * e0[k] + e1[k]) / 3.0),
                        [0, 1, 2].map(|k| (e0[k] + 2.0 * e1[k]) / 3.0),
                    ]
                } else {
                    [e0, e1, [0, 1, 2].map(|k| (e0[k] + e1[k]) / 2.0), [0.0; 3]]
                };
                for k in 0..16u32 {
                    let (x, y) = (bx + k % 4, by + k / 4);
                    if x < w && y < h {
                        let c = pal[((idx >> (2 * k)) & 3) as usize];
                        img.put(x, y, [c[0] as u8, c[1] as u8, c[2] as u8, 255]);
                    }
                }
                o += 8;
            }
        }
        img
    }

    fn gradient() -> Image {
        let mut img = Image::new(64, 32);
        for y in 0..32 {
            for x in 0..64 {
                img.put(x, y, [(x * 4) as u8, (y * 8) as u8, (255 - x * 2) as u8, 255]);
            }
        }
        img
    }

    #[test]
    fn dxt1_header_sizes_and_quality() {
        let img = gradient();
        let dds = encode_dxt1(&img);
        assert_eq!(&dds[0..4], b"DDS ");
        assert_eq!(&dds[84..88], b"DXT1");
        let word = |i: usize| u32::from_le_bytes(dds[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!((word(3), word(4), word(5), word(7)), (32, 64, 16 * 8 * 8, 7));
        // Levels 64x32, 32x16, 16x8, 8x4, 4x2, 2x1, 1x1: 128 + 32 + 8 + 2 + 1 + 1 + 1 blocks.
        assert_eq!(dds.len(), 128 + 8 * (128 + 32 + 8 + 2 + 1 + 1 + 1));
        let back = decode_dxt1(&dds, 64, 32);
        let err: f64 = img
            .rgba
            .iter()
            .zip(&back.rgba)
            .map(|(a, b)| (*a as f64 - *b as f64).abs())
            .sum::<f64>()
            / img.rgba.len() as f64;
        assert!(err < 4.0, "mean error {err}");
    }

    #[test]
    fn transparent_pixels_survive() {
        let mut img = Image::new(8, 8);
        for y in 0..8 {
            for x in 0..8 {
                let a = if x < 4 { 0 } else { 255 };
                img.put(x, y, [40, 120, 30, a]);
            }
        }
        let dds = encode_dxt1(&img);
        // First block (x 0-3) all transparent: c0 <= c1 and every index 3.
        let c0 = u16::from_le_bytes([dds[128], dds[129]]);
        let c1 = u16::from_le_bytes([dds[130], dds[131]]);
        assert!(c0 <= c1);
        assert_eq!(u32::from_le_bytes(dds[132..136].try_into().unwrap()), u32::MAX);
        // Second block opaque, close to the colour.
        let back = decode_dxt1(&dds, 8, 8);
        let p = back.get(6, 3);
        assert!((p[1] as i32 - 120).abs() <= 4, "{p:?}");
    }

    #[test]
    fn flat_block_uses_one_colour() {
        let mut img = Image::new(4, 4);
        for y in 0..4 {
            for x in 0..4 {
                img.put(x, y, [100, 150, 200, 255]);
            }
        }
        let back = decode_dxt1(&encode_dxt1(&img), 4, 4);
        let p = back.get(2, 2);
        assert!((p[0] as i32 - 100).abs() <= 4 && (p[1] as i32 - 150).abs() <= 2 && (p[2] as i32 - 200).abs() <= 4);
    }

    #[test]
    fn bgra_header_and_mip_chain_sizes() {
        let mut img = Image::new(8, 4);
        img.put(0, 0, [255, 0, 0, 255]);
        let dds = encode_bgra(&img);
        let word = |i: usize| u32::from_le_bytes(dds[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!((word(1), word(3), word(4), word(7)), (124, 4, 8, 4));
        assert_eq!(dds.len(), 128 + 4 * (32 + 8 + 2 + 1));
        assert_eq!(&dds[128..132], &[0, 0, 255, 255]);
    }
}
