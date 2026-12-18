//! Elevation from the Copernicus GLO-30 DEM: 1 arc-second (about 30 m) grids, one GeoTIFF per
//! degree square, served openly from AWS. Its licence allows redistributing derived tracks with the
//! attribution in [`COPERNICUS_ATTRIBUTION`].

use crate::http::{Client, Fetched};
use crate::local::LatLon;
use crate::osm::BBox;
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::io::Cursor;
use tiff::decoder::{Decoder, DecodingResult};
use tiff::tags::Tag;

pub const COPERNICUS_ATTRIBUTION: &str = "Elevation: Copernicus DEM GLO-30, produced using Copernicus WorldDEM-30 \
© DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018 provided under COPERNICUS by the European \
Union and ESA; all rights reserved.";

const BASE: &str = "https://copernicus-dem-30m.s3.amazonaws.com";

/// One tile's grid. `lon0`/`lat0` are the coordinates of pixel (0, 0)'s centre; rows run south.
#[derive(Debug)]
pub struct Tile {
    width: usize,
    height: usize,
    lon0: f64,
    lat0: f64,
    dlon: f64,
    dlat: f64,
    z: Vec<f32>,
}

impl Tile {
    pub fn from_geotiff(bytes: &[u8]) -> Result<Self> {
        let mut dec = Decoder::new(Cursor::new(bytes))?.with_limits(crate::cog::tiff_limits());
        let (w, h) = dec.dimensions()?;
        let scale = dec.get_tag(Tag::ModelPixelScaleTag)?.into_f64_vec()?;
        let tie = dec.get_tag(Tag::ModelTiepointTag)?.into_f64_vec()?;
        anyhow::ensure!(
            scale.len() >= 2 && tie.len() >= 6,
            "GeoTIFF without pixel scale or tiepoint"
        );
        // GTRasterTypeGeoKey (1025): 1 = the tiepoint is a pixel's corner, 2 = its centre. Copernicus is 2.
        let keys = dec.get_tag(Tag::GeoKeyDirectoryTag)?.into_u16_vec()?;
        let pixel_is_point = keys
            .chunks(4)
            .skip(1)
            .any(|k| k.len() == 4 && k[0] == 1025 && k[3] == 2);
        let half = if pixel_is_point { 0.0 } else { 0.5 };
        let (dlon, dlat) = (scale[0], scale[1]);
        let lon0 = tie[3] + (half - tie[0]) * dlon;
        let lat0 = tie[4] - (half - tie[1]) * dlat;
        let z = match dec.read_image()? {
            DecodingResult::F32(v) => v,
            DecodingResult::I16(v) => v.into_iter().map(f32::from).collect(),
            _ => anyhow::bail!("unexpected DEM sample format"),
        };
        anyhow::ensure!(z.len() == w as usize * h as usize, "DEM size mismatch");
        Ok(Self {
            width: w as usize,
            height: h as usize,
            lon0,
            lat0,
            dlon,
            dlat,
            z,
        })
    }

    /// Bilinear height, clamped to the tile's edge pixels.
    pub fn sample(&self, p: LatLon) -> f64 {
        let fx = ((p.lon - self.lon0) / self.dlon).clamp(0.0, (self.width - 1) as f64);
        let fy = ((self.lat0 - p.lat) / self.dlat).clamp(0.0, (self.height - 1) as f64);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (tx, ty) = (fx - x0 as f64, fy - y0 as f64);
        let at = |x: usize, y: usize| self.z[y * self.width + x] as f64;
        let top = at(x0, y0) * (1.0 - tx) + at(x1, y0) * tx;
        let bottom = at(x0, y1) * (1.0 - tx) + at(x1, y1) * tx;
        top * (1.0 - ty) + bottom * ty
    }
}

/// Copernicus' name for the tile whose south-west corner is (`lat`, `lon`), whole degrees.
pub fn tile_name(lat: i32, lon: i32) -> String {
    let ns = if lat >= 0 { 'N' } else { 'S' };
    let ew = if lon >= 0 { 'E' } else { 'W' };
    format!(
        "Copernicus_DSM_COG_10_{ns}{:02}_00_{ew}{:03}_00_DEM",
        lat.abs(),
        lon.abs()
    )
}

/// Every tile an area touches, loaded once. A tile Copernicus doesn't have (open sea) reads as 0 m.
pub struct Dem {
    tiles: HashMap<(i32, i32), Option<Tile>>,
}

impl Dem {
    pub fn load(client: &Client, area: BBox) -> Result<Self> {
        let mut tiles = HashMap::new();
        for lat in area.south.floor() as i32..=area.north.floor() as i32 {
            for lon in area.west.floor() as i32..=area.east.floor() as i32 {
                let name = tile_name(lat, lon);
                let url = format!("{BASE}/{name}/{name}.tif");
                let tile = match client.get(
                    "copernicus",
                    &url,
                    |status, _| status == 403 || status == 404,
                    // Only a tile that reads in full is cached.
                    |b| Tile::from_geotiff(b).is_ok(),
                )? {
                    Fetched::Body(b) => Some(Tile::from_geotiff(&b).with_context(|| format!("reading {name}"))?),
                    Fetched::Missing => None,
                };
                tiles.insert((lat, lon), tile);
            }
        }
        Ok(Self { tiles })
    }

    /// A DEM from tiles already in hand (tests, local files).
    pub fn from_tiles(tiles: HashMap<(i32, i32), Option<Tile>>) -> Self {
        Self { tiles }
    }

    pub fn sample(&self, p: LatLon) -> f64 {
        match self.tiles.get(&(p.lat.floor() as i32, p.lon.floor() as i32)) {
            Some(Some(t)) => t.sample(p),
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_tiles_by_their_south_west_corner() {
        assert_eq!(tile_name(28, -17), "Copernicus_DSM_COG_10_N28_00_W017_00_DEM");
        assert_eq!(tile_name(-1, 5), "Copernicus_DSM_COG_10_S01_00_E005_00_DEM");
    }

    #[test]
    fn bilinear_between_pixel_centres() {
        let t = Tile {
            width: 2,
            height: 2,
            lon0: 0.0,
            lat0: 1.0,
            dlon: 1.0,
            dlat: 1.0,
            z: vec![0.0, 10.0, 20.0, 30.0],
        };
        assert!((t.sample(LatLon::new(1.0, 0.0)) - 0.0).abs() < 1e-9);
        assert!((t.sample(LatLon::new(0.5, 0.5)) - 15.0).abs() < 1e-9);
        assert!((t.sample(LatLon::new(0.0, 1.0)) - 30.0).abs() < 1e-9);
        // Outside the grid it holds the edge.
        assert!((t.sample(LatLon::new(5.0, -3.0)) - 0.0).abs() < 1e-9);
    }

    /// Reads a real Copernicus tile when one is given (`GT_TEST_DEM=/path/to/tile.tif`); skipped otherwise,
    /// so the suite stays offline.
    #[test]
    fn reads_a_real_copernicus_tile() {
        let Some(path) = std::env::var_os("GT_TEST_DEM") else {
            return;
        };
        let t = Tile::from_geotiff(&std::fs::read(path).unwrap()).unwrap();
        assert!(t.dlon > 0.0 && t.dlat > 0.0);
        let mid = LatLon::new(
            t.lat0 - t.dlat * t.height as f64 / 2.0,
            t.lon0 + t.dlon * t.width as f64 / 2.0,
        );
        assert!(t.sample(mid).is_finite());
        // On the Tenerife tile, the summit of Teide (3,715 m) is a known check of the georeferencing.
        if (t.lat0 - 29.0).abs() < 0.01 && (t.lon0 + 17.0).abs() < 0.01 {
            let teide = t.sample(LatLon::new(28.27250, -16.64250));
            assert!((teide - 3715.0).abs() < 40.0, "Teide at {teide} m");
            let sea = t.sample(LatLon::new(28.6, -16.8));
            assert!(sea.abs() < 1.0, "open sea at {sea} m");
        }
    }
}
