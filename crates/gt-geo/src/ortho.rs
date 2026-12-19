//! Orthophotos from national open WMS services, one image per area asked for. All are asked in
//! EPSG:4326, where WMS 1.3.0 puts latitude first, as JPEG.
//!
//! - Spain, PNOA (IGN), checked 2026-12-18: layer `OI.OrthoimageCoverage`, up to 4096 px,
//!   CC BY 4.0 scne.es.
//! - France, BD ORTHO (IGN, Géoplateforme), checked 2026-12-19: layer `ORTHOIMAGERY.ORTHOPHOTOS`,
//!   up to 5010 px, Licence Ouverte 2.0.
//! - Portugal, Ortos 2025 (DGT, 25 cm), checked 2026-12-19: layer `Ortos2025-RGB`, up to 4000 px
//!   in its own CRS but about 3000 in EPSG:4326 (it reprojects, and 4000 fails with HTTP 500),
//!   CC BY 4.0.
//!
//! Elsewhere tracks keep their generic ground texture.

use crate::http::{Client, Fetched};
use crate::local::LatLon;
use anyhow::{Context, Result};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

pub const PNOA_ATTRIBUTION: &str =
    "Orthophoto in Spain: PNOA, © Instituto Geográfico Nacional de España (CNIG), CC BY 4.0 scne.es.";

pub const BD_ORTHO_ATTRIBUTION: &str =
    "Orthophoto in France: BD ORTHO®, © IGN – Géoplateforme (data.geopf.fr), Licence Ouverte 2.0 (Etalab).";
pub const DGT_ATTRIBUTION: &str = "Orthophoto in Portugal: Fonte: Direção-Geral do Território (DGT), Ortos 2025, CC BY 4.0; resampled and cut into tiles.";

/// Whose orthophoto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Pnoa,
    BdOrtho,
    Dgt,
}

impl Provider {
    /// The provider whose country holds every point, if any.
    pub fn for_route(points: &[LatLon]) -> Option<Self> {
        if points.iter().all(|p| crate::mdt::in_spain(*p)) {
            Some(Provider::Pnoa)
        } else if points.iter().all(|p| crate::rgealti::in_france(*p)) {
            Some(Provider::BdOrtho)
        } else if points.iter().all(|p| crate::rgealti::in_portugal(*p)) {
            Some(Provider::Dgt)
        } else {
            None
        }
    }

    pub fn attribution(self) -> &'static str {
        match self {
            Provider::Pnoa => PNOA_ATTRIBUTION,
            Provider::BdOrtho => BD_ORTHO_ATTRIBUTION,
            Provider::Dgt => DGT_ATTRIBUTION,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Provider::Pnoa => "PNOA",
            Provider::BdOrtho => "BD ORTHO",
            Provider::Dgt => "DGT",
        }
    }

    fn service(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Provider::Pnoa => (
                "pnoa",
                "https://www.ign.es/wms-inspire/pnoa-ma",
                "OI.OrthoimageCoverage",
            ),
            Provider::BdOrtho => ("bdortho", "https://data.geopf.fr/wms-r/wms", "ORTHOIMAGERY.ORTHOPHOTOS"),
            Provider::Dgt => (
                "dgtortos",
                "https://geo.dgterritorio.gov.pt/wms/ortos2025",
                "Ortos2025-RGB",
            ),
        }
    }
}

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

pub fn url(provider: Provider, a: Area, width: u32, height: u32) -> String {
    let (_, wms, layer) = provider.service();
    format!(
        "{wms}?SERVICE=WMS&REQUEST=GetMap&VERSION=1.3.0&LAYERS={layer}&STYLES=&CRS=EPSG:4326\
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
pub fn fetch(client: &Client, provider: Provider, area: Area, width: u32, height: u32) -> Result<Photo> {
    let u = url(provider, area, width, height);
    // The WMS reports errors as XML with HTTP 200: only a JPEG is a good answer.
    let jpeg = |b: &[u8]| b.starts_with(&[0xff, 0xd8]);
    match client.get(provider.service().0, &u, |_, _| false, jpeg)? {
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
            Provider::Pnoa,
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

    #[test]
    fn each_country_gets_its_own_photos() {
        let p = |lat, lon| LatLon::new(lat, lon);
        assert_eq!(
            Provider::for_route(&[p(28.37, -16.37), p(28.41, -16.34)]),
            Some(Provider::Pnoa)
        );
        assert_eq!(
            Provider::for_route(&[p(43.97, 7.39), p(43.98, 7.40)]),
            Some(Provider::BdOrtho)
        );
        assert_eq!(Provider::for_route(&[p(40.32, -7.61)]), Some(Provider::Dgt));
        // Across a border, or elsewhere: none.
        assert_eq!(Provider::for_route(&[p(43.33, -1.85), p(43.38, -1.70)]), None);
        assert_eq!(Provider::for_route(&[p(45.07, 7.69)]), None);
        let u = url(
            Provider::Dgt,
            Area {
                south: 40.3,
                west: -7.62,
                north: 40.31,
                east: -7.61,
            },
            256,
            256,
        );
        assert!(u.starts_with("https://geo.dgterritorio.gov.pt/wms/ortos2025?") && u.contains("LAYERS=Ortos2025-RGB"));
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
