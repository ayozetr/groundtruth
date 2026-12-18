//! Land cover from ESA WorldCover 2021 (10 m, worldwide, CC BY 4.0): which ground is forest.
//!
//! Checked on 2026-12-18: 3 x 3 degree Cloud Optimized GeoTIFFs on AWS, 36,000 px square, 8-bit
//! classes in 1,024 px deflate tiles, served with range requests. Only the tiles a track touches are
//! read (see `cog`).

use crate::cog::{Cog, RangeFile};
use crate::http::Client;
use crate::local::LatLon;
use anyhow::Result;
use std::collections::HashMap;

pub const WORLDCOVER_ATTRIBUTION: &str = "Land cover: © ESA WorldCover project 2021 / Contains modified \
Copernicus Sentinel data (2021) processed by ESA WorldCover consortium, CC BY 4.0.";

const BASE: &str = "https://esa-worldcover.s3.eu-central-1.amazonaws.com/v200/2021/map";

/// WorldCover classes.
pub const TREE_COVER: u8 = 10;
pub const SHRUBLAND: u8 = 20;

/// The file covering the 3-degree square whose south-west corner is (`lat`, `lon`).
pub fn tile_name(lat: i32, lon: i32) -> String {
    let ns = if lat >= 0 { 'N' } else { 'S' };
    let ew = if lon >= 0 { 'E' } else { 'W' };
    format!(
        "ESA_WorldCover_10m_2021_v200_{ns}{:02}{ew}{:03}_Map.tif",
        lat.abs(),
        lon.abs()
    )
}

fn corner(p: LatLon) -> (i32, i32) {
    ((p.lat / 3.0).floor() as i32 * 3, (p.lon / 3.0).floor() as i32 * 3)
}

pub struct WorldCover<'a> {
    client: &'a Client,
    tiles: HashMap<(i32, i32), Option<Cog<'a>>>,
}

impl<'a> WorldCover<'a> {
    pub fn new(client: &'a Client) -> Self {
        Self {
            client,
            tiles: HashMap::new(),
        }
    }

    /// The class at `p`, or `None` where WorldCover has no file (open sea).
    pub fn class(&mut self, p: LatLon) -> Result<Option<u8>> {
        let key = corner(p);
        if !self.tiles.contains_key(&key) {
            let url = format!("{BASE}/{}", tile_name(key.0, key.1));
            // The open sea has no file: HEAD answers 404 (or 403 on S3 without listing rights).
            let cog = match RangeFile::open(self.client, "worldcover", &url) {
                Ok(f) => Some(Cog::open(f)?),
                Err(e) if e.to_string().contains("HTTP 404") || e.to_string().contains("HTTP 403") => None,
                Err(e) => return Err(e),
            };
            self.tiles.insert(key, cog);
        }
        match self.tiles.get_mut(&key).and_then(Option::as_mut) {
            Some(cog) => cog.value(p.lon, p.lat),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_tiles_by_their_3_degree_corner() {
        assert_eq!(corner(LatLon::new(28.4, -16.4)), (27, -18));
        assert_eq!(tile_name(27, -18), "ESA_WorldCover_10m_2021_v200_N27W018_Map.tif");
        assert_eq!(corner(LatLon::new(40.4, -3.7)), (39, -6));
        assert_eq!(corner(LatLon::new(-0.5, 0.5)), (-3, 0));
        assert_eq!(tile_name(-3, 0), "ESA_WorldCover_10m_2021_v200_S03E000_Map.tif");
    }

    /// Reads the real WorldCover over Tenerife. Needs the network: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn reads_the_real_map() {
        let client = Client::new(Client::default_cache_dir()).unwrap();
        let mut wc = WorldCover::new(&client);
        // Pine forest above La Esperanza, the town of La Laguna, and the sea off the north coast.
        assert_eq!(wc.class(LatLon::new(28.4255, -16.3880)).unwrap(), Some(TREE_COVER));
        assert_eq!(wc.class(LatLon::new(28.4875, -16.3160)).unwrap(), Some(50));
        assert_eq!(wc.class(LatLon::new(28.6000, -16.4000)).unwrap(), Some(80));
    }
}
