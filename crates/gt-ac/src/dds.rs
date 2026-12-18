//! DDS textures for the KN5: uncompressed 32-bit BGRA with a full mip chain.
//!
//! Uncompressed is four to eight times bigger than DXT, but it's a plain DirectX format every loader
//! takes, and needs no block encoder. Switching to DXT1 is a size optimisation for later.

/// An RGBA8 image, rows top to bottom.
#[derive(Debug, Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            rgba: vec![0; (width * height * 4) as usize],
        }
    }

    pub fn put(&mut self, x: u32, y: u32, c: [u8; 4]) {
        let i = ((y * self.width + x) * 4) as usize;
        self.rgba[i..i + 4].copy_from_slice(&c);
    }

    /// Half size, each pixel the mean of a 2x2 block (a single row or column halves in one direction).
    fn half(&self) -> Self {
        let (w, h) = ((self.width / 2).max(1), (self.height / 2).max(1));
        let mut out = Image::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let mut acc = [0u32; 4];
                let mut n = 0;
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (sx, sy) = ((2 * x + dx).min(self.width - 1), (2 * y + dy).min(self.height - 1));
                    let i = ((sy * self.width + sx) * 4) as usize;
                    for k in 0..4 {
                        acc[k] += self.rgba[i + k] as u32;
                    }
                    n += 1;
                }
                out.put(x, y, acc.map(|v| ((v + n / 2) / n) as u8));
            }
        }
        out
    }
}

const DDSD_CAPS: u32 = 0x1;
const DDSD_HEIGHT: u32 = 0x2;
const DDSD_WIDTH: u32 = 0x4;
const DDSD_PITCH: u32 = 0x8;
const DDSD_PIXELFORMAT: u32 = 0x1000;
const DDSD_MIPMAPCOUNT: u32 = 0x20000;
const DDPF_ALPHAPIXELS: u32 = 0x1;
const DDPF_RGB: u32 = 0x40;
const DDSCAPS_COMPLEX: u32 = 0x8;
const DDSCAPS_TEXTURE: u32 = 0x1000;
const DDSCAPS_MIPMAP: u32 = 0x400000;

pub fn encode(img: &Image) -> Vec<u8> {
    let mut levels = vec![img.clone()];
    while levels.last().map(|l| l.width > 1 || l.height > 1).unwrap_or(false) {
        let next = levels.last().unwrap().half();
        levels.push(next);
    }
    let mut out = Vec::with_capacity(128 + img.rgba.len() * 4 / 3 + 64);
    let mut u = |v: u32| out.extend_from_slice(&v.to_le_bytes());
    u(u32::from_le_bytes(*b"DDS "));
    u(124);
    u(DDSD_CAPS | DDSD_HEIGHT | DDSD_WIDTH | DDSD_PITCH | DDSD_PIXELFORMAT | DDSD_MIPMAPCOUNT);
    u(img.height);
    u(img.width);
    u(img.width * 4);
    u(0);
    u(levels.len() as u32);
    for _ in 0..11 {
        u(0);
    }
    // Pixel format: 32-bit, R in bits 16-23, G 8-15, B 0-7, A 24-31 (bytes B, G, R, A).
    u(32);
    u(DDPF_RGB | DDPF_ALPHAPIXELS);
    u(0);
    u(32);
    u(0x00ff_0000);
    u(0x0000_ff00);
    u(0x0000_00ff);
    u(0xff00_0000);
    u(DDSCAPS_TEXTURE | DDSCAPS_MIPMAP | DDSCAPS_COMPLEX);
    for _ in 0..4 {
        u(0);
    }
    for l in &levels {
        for px in l.rgba.chunks_exact(4) {
            out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_and_mip_chain_sizes() {
        let mut img = Image::new(8, 4);
        img.put(0, 0, [255, 0, 0, 255]);
        let dds = encode(&img);
        assert_eq!(&dds[0..4], b"DDS ");
        let word = |i: usize| u32::from_le_bytes(dds[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!((word(1), word(3), word(4), word(7)), (124, 4, 8, 4)); // size, height, width, mips
        // Levels 8x4, 4x2, 2x1, 1x1.
        assert_eq!(dds.len(), 128 + 4 * (32 + 8 + 2 + 1));
        // First pixel stored as B, G, R, A.
        assert_eq!(&dds[128..132], &[0, 0, 255, 255]);
    }
}
