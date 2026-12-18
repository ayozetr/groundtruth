//! Reading parts of a big remote GeoTIFF (a Cloud Optimized GeoTIFF) without downloading it:
//! the file is fetched in fixed-size blocks with HTTP range requests, as the TIFF decoder asks for
//! them, and the blocks are cached on disk.

use crate::http::Client;
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use tiff::decoder::{Decoder, Limits};

/// The largest COG tile side accepted (WorldCover's are 1024).
const MAX_TILE_SIDE: u32 = 4096;

/// Generous but bounded: a Copernicus tile is 3600 x 3600 floats (52 MB).
pub(crate) fn tiff_limits() -> Limits {
    let mut l = Limits::default();
    l.decoding_buffer_size = 256 << 20;
    l.ifd_value_size = 64 << 20;
    l.intermediate_buffer_size = 256 << 20;
    l
}
use tiff::tags::Tag;

/// Blocks fetched at once. A COG's header and offset tables fit in the first one or two; an image
/// tile is usually a few of them.
const BLOCK: u64 = 64 * 1024;

/// A remote file seen as `Read + Seek`.
pub struct RangeFile<'a> {
    client: &'a Client,
    kind: &'static str,
    url: String,
    len: u64,
    pos: u64,
    blocks: HashMap<u64, Vec<u8>>,
}

impl<'a> RangeFile<'a> {
    pub fn open(client: &'a Client, kind: &'static str, url: &str) -> Result<Self> {
        let len = client.content_length(kind, url)?;
        Ok(Self {
            client,
            kind,
            url: url.to_string(),
            len,
            pos: 0,
            blocks: HashMap::new(),
        })
    }

    fn block(&mut self, k: u64) -> std::io::Result<&Vec<u8>> {
        if !self.blocks.contains_key(&k) {
            let start = k * BLOCK;
            let len = BLOCK.min(self.len - start);
            let data = self
                .client
                .get_range(self.kind, &self.url, start, len)
                .map_err(std::io::Error::other)?;
            if data.len() as u64 != len {
                return Err(std::io::Error::other(format!(
                    "range {start}+{len} came back with {} bytes",
                    data.len()
                )));
            }
            self.blocks.insert(k, data);
        }
        Ok(&self.blocks[&k])
    }
}

impl Read for RangeFile<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.len || buf.is_empty() {
            return Ok(0);
        }
        let (k, off) = (self.pos / BLOCK, (self.pos % BLOCK) as usize);
        let block = self.block(k)?;
        let n = (block.len() - off).min(buf.len());
        buf[..n].copy_from_slice(&block[off..off + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for RangeFile<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let p = match to {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::End(d) => self.len as i64 + d,
            SeekFrom::Current(d) => self.pos as i64 + d,
        };
        if p < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "seek before start",
            ));
        }
        self.pos = p as u64;
        Ok(self.pos)
    }
}

/// A tiled, single-band 8-bit GeoTIFF read tile by tile. Tiles are inflated here rather than by
/// the `tiff` crate, which refuses palette images (WorldCover is one): only uncompressed and
/// deflate tiles without a predictor are supported, which is what the files we read use.
pub struct Cog<'a> {
    decoder: Decoder<RangeFile<'a>>,
    pub width: u32,
    pub height: u32,
    tile_w: u32,
    tile_h: u32,
    /// Longitude and latitude of the image's north-west corner, and degrees per pixel.
    pub lon0: f64,
    pub lat0: f64,
    pub dlon: f64,
    pub dlat: f64,
    offsets: Vec<u64>,
    counts: Vec<u64>,
    compression: u16,
    tiles: HashMap<u32, Vec<u8>>,
}

impl<'a> Cog<'a> {
    pub fn open(file: RangeFile<'a>) -> Result<Self> {
        let mut decoder = Decoder::new(file)?.with_limits(tiff_limits());
        let (width, height) = decoder.dimensions()?;
        let (tile_w, tile_h) = decoder.chunk_dimensions();
        let scale = decoder.get_tag(Tag::ModelPixelScaleTag)?.into_f64_vec()?;
        let tie = decoder.get_tag(Tag::ModelTiepointTag)?.into_f64_vec()?;
        let keys = decoder.get_tag(Tag::GeoKeyDirectoryTag)?.into_u16_vec()?;
        // GTRasterTypeGeoKey 2 means the tiepoint is a pixel's centre: move it to the corner.
        let pixel_is_point = keys
            .chunks(4)
            .skip(1)
            .any(|k| k.len() == 4 && k[0] == 1025 && k[3] == 2);
        let half = if pixel_is_point { 0.5 } else { 0.0 };
        anyhow::ensure!(
            scale.len() >= 2 && tie.len() >= 6,
            "GeoTIFF without pixel scale or tiepoint"
        );
        let (dlon, dlat) = (scale[0], scale[1]);
        anyhow::ensure!(dlon > 0.0 && dlat > 0.0, "GeoTIFF with pixel size {dlon} x {dlat}");
        anyhow::ensure!(
            (1..=MAX_TILE_SIDE).contains(&tile_w) && (1..=MAX_TILE_SIDE).contains(&tile_h),
            "unsupported COG tile size {tile_w}x{tile_h}"
        );
        let offsets = decoder.get_tag(Tag::TileOffsets)?.into_u64_vec()?;
        let counts = decoder.get_tag(Tag::TileByteCounts)?.into_u64_vec()?;
        anyhow::ensure!(
            offsets.len() == counts.len(),
            "COG tile offsets and byte counts differ in length"
        );
        let compression = decoder.get_tag(Tag::Compression)?.into_u16()?;
        let predictor = decoder
            .find_tag(Tag::Predictor)?
            .map(|v| v.into_u16())
            .transpose()?
            .unwrap_or(1);
        let bits = decoder.get_tag(Tag::BitsPerSample)?.into_u16()?;
        anyhow::ensure!(
            matches!(compression, 1 | 8 | 32946) && predictor == 1 && bits == 8,
            "unsupported COG: compression {compression}, predictor {predictor}, {bits} bits"
        );
        Ok(Self {
            offsets,
            counts,
            compression,
            decoder,
            width,
            height,
            tile_w,
            tile_h,
            lon0: tie[3] - (tie[0] + half) * dlon,
            lat0: tie[4] + (tie[1] + half) * dlat,
            dlon,
            dlat,
            tiles: HashMap::new(),
        })
    }

    /// The pixel value at a longitude and latitude; `None` outside the image.
    pub fn value(&mut self, lon: f64, lat: f64) -> Result<Option<u8>> {
        let x = ((lon - self.lon0) / self.dlon).floor();
        let y = ((self.lat0 - lat) / self.dlat).floor();
        if x < 0.0 || y < 0.0 || x >= self.width as f64 || y >= self.height as f64 {
            return Ok(None);
        }
        let (x, y) = (x as u32, y as u32);
        let across = self.width.div_ceil(self.tile_w);
        let index = (y / self.tile_h) * across + x / self.tile_w;
        if !self.tiles.contains_key(&index) {
            let data = self.read_tile(index).with_context(|| format!("reading tile {index}"))?;
            self.tiles.insert(index, data);
        }
        // Tiles are stored full size, even at the image's edges.
        let data = &self.tiles[&index];
        Ok(data
            .get(((y % self.tile_h) * self.tile_w + x % self.tile_w) as usize)
            .copied())
    }

    fn read_tile(&mut self, index: u32) -> Result<Vec<u8>> {
        let i = index as usize;
        let (offset, count) = (*self.offsets.get(i).context("no such tile")?, self.counts[i]);
        let size = (self.tile_w * self.tile_h) as usize;
        // A compressed tile is never much larger than the raw one.
        anyhow::ensure!(count <= 2 * size as u64 + 4096, "tile {index} claims {count} bytes");
        let file = self.decoder.inner();
        file.seek(SeekFrom::Start(offset))?;
        let mut raw = vec![0; count as usize];
        file.read_exact(&mut raw)?;
        let data = if self.compression == 1 {
            raw
        } else {
            // Read no further than one tile: a deflate bomb stops there.
            let mut out = Vec::with_capacity(size);
            flate2::read::ZlibDecoder::new(&raw[..])
                .take(size as u64)
                .read_to_end(&mut out)?;
            out
        };
        anyhow::ensure!(
            data.len() >= size,
            "tile {index} inflated to {} bytes, expected {size}",
            data.len()
        );
        Ok(data)
    }
}
