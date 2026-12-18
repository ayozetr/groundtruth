//! Orthophotos of Spain (PNOA, IGN) from the IGN's open WMS, one image per area asked for.
//!
//! Checked against the service on 2026-12-18: layer `OI.OrthoimageCoverage`, CRS EPSG:4326 (in
//! WMS 1.3.0 the bounding box is latitude first), JPEG, up to 4096 px, licence "CC BY 4.0 scne.es".
//! Only Spain is covered; elsewhere tracks keep their generic ground texture.

use crate::http::{Client, Fetched};
use anyhow::{Context, Result};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

pub const PNOA_ATTRIBUTION: &str =
    "Orthophoto in Spain: PNOA, © Instituto Geográfico Nacional de España (CNIG), CC BY 4.0 scne.es.";

const WMS: &str = "https://www.ign.es/wms-inspire/pnoa-ma";

/// An area in degrees: south, west, north, east.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
}

/// RGBA8, rows from north to south.
pub struct Photo {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn url(a: Area, width: u32, height: u32) -> String {
    format!(
        "{WMS}?SERVICE=WMS&REQUEST=GetMap&VERSION=1.3.0&LAYERS=OI.OrthoimageCoverage&STYLES=&CRS=EPSG:4326\
         &BBOX={:.7},{:.7},{:.7},{:.7}&WIDTH={width}&HEIGHT={height}&FORMAT=image/jpeg",
        a.south, a.west, a.north, a.east
    )
}

pub fn decode_jpeg(bytes: &[u8]) -> Result<Photo> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut dec = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let rgba = dec.decode().map_err(|e| anyhow::anyhow!("decoding JPEG: {e:?}"))?;
    let info = dec.info().context("JPEG without header info")?;
    let (width, height) = (info.width as u32, info.height as u32);
    anyhow::ensure!(
        rgba.len() == (width * height * 4) as usize,
        "JPEG decoded to an unexpected size"
    );
    Ok(Photo { width, height, rgba })
}

/// The orthophoto of `area` at `width` x `height` pixels (cached).
pub fn fetch(client: &Client, area: Area, width: u32, height: u32) -> Result<Photo> {
    let u = url(area, width, height);
    // The WMS reports errors as XML with HTTP 200: only a JPEG is a good answer.
    let jpeg = |b: &[u8]| b.starts_with(&[0xff, 0xd8]);
    match client.get("pnoa", &u, |_, _| false, jpeg)? {
        Fetched::Body(b) => decode_jpeg(&b),
        Fetched::Missing => anyhow::bail!("no orthophoto for {area:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bbox_is_latitude_first() {
        let u = url(
            Area {
                south: 28.425,
                west: -16.388,
                north: 28.4273,
                east: -16.3854,
            },
            512,
            256,
        );
        assert!(
            u.contains("BBOX=28.4250000,-16.3880000,28.4273000,-16.3854000&WIDTH=512&HEIGHT=256"),
            "{u}"
        );
    }

    /// A real answer when given (`GT_TEST_PNOA=/path/to/answer.jpg`); skipped otherwise.
    #[test]
    fn decodes_a_real_answer() {
        let Some(path) = std::env::var_os("GT_TEST_PNOA") else {
            return;
        };
        let p = decode_jpeg(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!((p.width, p.height), (512, 512));
        assert!(p.rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    }
}
