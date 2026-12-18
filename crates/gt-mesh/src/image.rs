//! A plain RGBA image, for textures (procedural ones and orthophotos).

/// RGBA8, rows top to bottom. For a map image, the top row is the north edge.
#[derive(Debug, Clone, PartialEq)]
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

    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
    }

    /// Half size, each pixel the mean of a 2x2 block (a single row or column halves in one direction).
    pub fn half(&self) -> Self {
        let (w, h) = ((self.width / 2).max(1), (self.height / 2).max(1));
        let mut out = Image::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let mut acc = [0u32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = self.get((2 * x + dx).min(self.width - 1), (2 * y + dy).min(self.height - 1));
                    for k in 0..4 {
                        acc[k] += p[k] as u32;
                    }
                }
                out.put(x, y, acc.map(|v| ((v + 2) / 4) as u8));
            }
        }
        out
    }

    /// The full mip chain, this image first, down to 1 x 1.
    pub fn mips(&self) -> Vec<Image> {
        let mut levels = vec![self.clone()];
        while levels.last().is_some_and(|l| l.width > 1 || l.height > 1) {
            let next = levels.last().expect("not empty").half();
            levels.push(next);
        }
        levels
    }
}
