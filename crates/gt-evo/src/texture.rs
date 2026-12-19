//! EVO textures: a `.texture` (`TextureMetadata`: size, format, tiling) and a `.texturemips` with
//! every mip level cut into 64 KiB tiles, row by row, stored raw so the game can stream them. For
//! BC1 a tile is 512 x 256 texels (128 x 64 blocks of 8 bytes, 1,024 bytes a row); a mip smaller
//! than a tile fills its top-left corner. Checked against the game's own textures.

use gt_mesh::Image;
use serde_json::{Value, json};

const TILE: usize = 64 * 1024;
const TILE_W_BLOCKS: usize = 128;
const TILE_H_BLOCKS: usize = 64;
const BLOCK: usize = 8;

/// An image as BC1 loaded whole, not streamed: every mip level one after another, block rows in
/// order, as the game keeps its own untiled textures (a 512 px R32 shadow map with 3 levels is
/// exactly their sizes added up). For the ground photos, whose tiled form only ever showed its
/// smallest levels in the game.
pub fn bc1_whole(img: &Image) -> (Value, Vec<u8>) {
    let levels = img.mips();
    let dds = gt_ac::dds::encode_dxt1(img);
    let meta = json!({
        "width": img.width, "height": img.height, "mipLevels": levels.len(), "depthOrArraySize": 1,
        "format": "PixelFormat_BC1UNormSrgb",
    });
    (meta, dds[128..].to_vec())
}

/// An image as BC1 (sRGB colour, no alpha): the `.texture` message as JSON, and the `.texturemips`.
pub fn bc1(img: &Image) -> (Value, Vec<u8>) {
    let levels = img.mips();
    // The DDS writer's blocks, without its 128-byte header, mip after mip.
    let dds = gt_ac::dds::encode_dxt1(img);
    let mut body = &dds[128..];
    let mut mips = Vec::new();
    let (mut offsets, mut counts, mut pitches) = (Vec::new(), Vec::new(), Vec::new());
    let mut tiles = 0usize;
    for l in &levels {
        let (bw, bh) = (
            l.width.div_ceil(4).max(1) as usize,
            l.height.div_ceil(4).max(1) as usize,
        );
        let (level, rest) = body.split_at(bw * bh * BLOCK);
        body = rest;
        let (tx, ty) = (bw.div_ceil(TILE_W_BLOCKS), bh.div_ceil(TILE_H_BLOCKS));
        offsets.push(tiles);
        counts.push(tx * ty);
        for y in 0..ty {
            for x in 0..tx {
                let mut tile = vec![0u8; TILE];
                for row in 0..TILE_H_BLOCKS {
                    let by = y * TILE_H_BLOCKS + row;
                    if by >= bh {
                        break;
                    }
                    let bx0 = x * TILE_W_BLOCKS;
                    let n = (bw - bx0).min(TILE_W_BLOCKS);
                    let src = &level[(by * bw + bx0) * BLOCK..(by * bw + bx0 + n) * BLOCK];
                    tile[row * TILE_W_BLOCKS * BLOCK..][..n * BLOCK].copy_from_slice(src);
                }
                mips.extend_from_slice(&tile);
                pitches.push(TILE_W_BLOCKS * BLOCK);
                tiles += 1;
            }
        }
    }
    let meta = json!({
        "width": img.width, "height": img.height, "mipLevels": levels.len(), "depthOrArraySize": 1,
        "format": "PixelFormat_BC1UNormSrgb", "isTiled": true,
        // As the game's own track textures that matter up close: streamed in at full detail.
        "priority": "Priority_High",
        "tilingInfo": {
            "tileWidthInTexels": TILE_W_BLOCKS * 4, "tileHeightInTexels": TILE_H_BLOCKS * 4, "tileDepthInTexels": 1,
            "tileOffsetForSubresource": offsets, "tileCountForSubresource": counts, "rowPitchForTile": pitches,
        },
    });
    (meta, mips)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_texture_is_its_levels_one_after_another() {
        let img = Image::new(512, 256);
        let (meta, mips) = bc1_whole(&img);
        assert_eq!(meta["mipLevels"], 10);
        assert!(meta.get("isTiled").is_none());
        // BC1 is half a byte a texel; levels below 4 px still take a whole block.
        let mut want = 0;
        let (mut w, mut h) = (512usize, 256usize);
        for _ in 0..10 {
            want += w.div_ceil(4) * h.div_ceil(4) * 8;
            (w, h) = ((w / 2).max(1), (h / 2).max(1));
        }
        assert_eq!(mips.len(), want);
    }

    /// The game's own 4096 x 2048 BC1 texture has 13 mips in 94 tiles: 64, 16, 4, then one each.
    #[test]
    fn tiles_like_the_game() {
        let (meta, mips) = bc1(&Image::new(4096, 2048));
        assert_eq!(meta["mipLevels"], 13);
        let counts: Vec<u64> = meta["tilingInfo"]["tileCountForSubresource"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect();
        assert_eq!(&counts[..4], &[64, 16, 4, 1]);
        assert_eq!(counts.iter().sum::<u64>(), 94);
        assert_eq!(mips.len(), 94 * TILE);
    }

    #[test]
    fn a_small_mip_fills_the_top_left_of_its_tile() {
        let mut img = Image::new(8, 8);
        for y in 0..8 {
            for x in 0..8 {
                img.put(x, y, [200, 30, 30, 255]);
            }
        }
        let (_, mips) = bc1(&img);
        // Two blocks on the first row of the first tile, nothing after them on that row.
        assert!(mips[..16].iter().any(|b| *b != 0));
        assert!(mips[16..1024].iter().all(|b| *b == 0));
        // The second block row starts one row pitch in.
        assert!(mips[1024..1040].iter().any(|b| *b != 0));
    }
}
