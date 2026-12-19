//! France's terrain model (IGN RGE ALTI) from the Géoplateforme's open WMS-R service, and rough
//! outlines of France and Portugal to pick each country's sources.
//!
//! What the service returns (checked 2026-12-19 against real answers):
//! - layer `ELEVATION.ELEVATIONGRIDCOVERAGE.HIGHRES`, CRS EPSG:4326 (latitude first in WMS 1.3.0);
//! - `image/x-bil;bits=32`: raw little-endian float32, no header, row 0 at the north, each value
//!   the pixel's area (the box's edges are pixel edges);
//! - outside France (Spain included) and over the sea, -99999; at coasts, blends of it (-99415):
//!   anything under -1000 is no data;
//! - the finest level is 0.0000429° (about 5 m by 3.4 m): finer requests repeat values;
//! - up to 5010 px a side, no key.
//!
//! Licensed Licence Ouverte 2.0 (Etalab), attribution in [`RGEALTI_ATTRIBUTION`].

use crate::http::{Client, Fetched};
use crate::local::LatLon;
use anyhow::{Result, ensure};
use std::collections::{BTreeSet, HashMap};

pub const RGEALTI_ATTRIBUTION: &str =
    "Elevation in France: RGE ALTI®, © IGN – Géoplateforme (data.geopf.fr), Licence Ouverte 2.0 (Etalab).";

const WMS: &str = "https://data.geopf.fr/wms-r/wms";
const LAYER: &str = "ELEVATION.ELEVATIONGRIDCOVERAGE.HIGHRES";
/// Tiles are this many degrees square (about 2 km), as MDT05's.
pub const TILE_DEG: f64 = 0.02;
/// Pixels a tile side: a little finer than the service's own cells (466 a tile).
const TILE_PX: usize = 512;
/// Under this is no data.
const NODATA_BELOW: f32 = -1000.0;

/// Mainland France (latitude, longitude): the land borders within a few km, the coasts out to sea.
/// Corsica is a box.
const MAINLAND: [(f64, f64); 37] = [
    (51.20, 2.50),
    (50.75, 3.20),
    (50.30, 4.20),
    (49.95, 4.85),
    (49.55, 5.80),
    (49.45, 6.40),
    (49.20, 6.70),
    (49.00, 8.20),
    (48.00, 7.60),
    (47.58, 7.58),
    (47.45, 7.00),
    (46.95, 6.45),
    (46.40, 6.10),
    (46.20, 5.95),
    (46.40, 6.80),
    (45.90, 7.00),
    (45.40, 7.15),
    (44.90, 6.75),
    (44.40, 6.95),
    (44.15, 7.65),
    (43.78, 7.53),
    (43.00, 7.60),
    (42.30, 3.40),
    (42.43, 3.17),
    (42.45, 2.10),
    (42.43, 1.78),
    (42.60, 1.75),
    (42.65, 1.40),
    (42.75, 0.60),
    (42.85, -0.40),
    (43.05, -1.10),
    (43.38, -1.79),
    (43.60, -2.50),
    (48.00, -5.50),
    (48.90, -5.30),
    (50.00, -1.50),
    (51.10, 1.60),
];
const CORSICA: (f64, f64, f64, f64) = (41.30, 8.50, 43.10, 9.65);

fn inside(poly: &[(f64, f64)], p: LatLon) -> bool {
    let mut c = false;
    for k in 0..poly.len() {
        let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
        if (a.0 > p.lat) != (b.0 > p.lat) && p.lon < a.1 + (p.lat - a.0) * (b.1 - a.1) / (b.0 - a.0) {
            c = !c;
        }
    }
    c
}

pub fn in_france(p: LatLon) -> bool {
    let (s, w, n, e) = CORSICA;
    (p.lat >= s && p.lat <= n && p.lon >= w && p.lon <= e) || inside(&MAINLAND, p)
}

/// Mainland Portugal: west of Spain's outline, in its box. (Madeira and the Azores are left out.)
pub fn in_portugal(p: LatLon) -> bool {
    (36.90..=42.20).contains(&p.lat) && (-9.60..=-6.15).contains(&p.lon) && !crate::mdt::in_spain(p)
}

pub fn tile_url(t: (i32, i32)) -> String {
    let (s, w) = (t.0 as f64 * TILE_DEG, t.1 as f64 * TILE_DEG);
    format!(
        "{WMS}?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&LAYERS={LAYER}&STYLES=&CRS=EPSG:4326\
         &BBOX={s:.2},{w:.2},{:.2},{:.2}&WIDTH={TILE_PX}&HEIGHT={TILE_PX}&FORMAT=image/x-bil;bits=32",
        s + TILE_DEG,
        w + TILE_DEG
    )
}

/// A tile's heights, row 0 at the north; None where there's no data.
struct Grid {
    south: f64,
    west: f64,
    z: Vec<f32>,
}

impl Grid {
    fn parse(t: (i32, i32), body: &[u8]) -> Result<Self> {
        ensure!(
            body.len() == TILE_PX * TILE_PX * 4,
            "an RGE ALTI tile of {} bytes, not {}",
            body.len(),
            TILE_PX * TILE_PX * 4
        );
        let z = body
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        Ok(Grid {
            south: t.0 as f64 * TILE_DEG,
            west: t.1 as f64 * TILE_DEG,
            z,
        })
    }

    fn at(&self, col: usize, row: usize) -> Option<f64> {
        let v = self.z[row * TILE_PX + col];
        (v.is_finite() && v > NODATA_BELOW).then_some(v as f64)
    }

    /// Bilinear between pixel centres; None if any of the four has no data.
    fn sample(&self, p: LatLon) -> Option<f64> {
        let cell = TILE_DEG / TILE_PX as f64;
        let x = (p.lon - self.west) / cell - 0.5;
        let y = (self.south + TILE_DEG - p.lat) / cell - 0.5;
        let last = (TILE_PX - 1) as f64;
        let (x, y) = (x.clamp(0.0, last), y.clamp(0.0, last));
        let (c0, r0) = (x.floor() as usize, y.floor() as usize);
        let (c1, r1) = ((c0 + 1).min(TILE_PX - 1), (r0 + 1).min(TILE_PX - 1));
        let (fx, fy) = (x - c0 as f64, y - r0 as f64);
        let top = self.at(c0, r0)? * (1.0 - fx) + self.at(c1, r0)? * fx;
        let bottom = self.at(c0, r1)? * (1.0 - fx) + self.at(c1, r1)? * fx;
        Some(top * (1.0 - fy) + bottom * fy)
    }
}

pub struct RgeAlti {
    tiles: HashMap<(i32, i32), Grid>,
}

impl RgeAlti {
    /// Fetches (or reads from the cache) every tile in `tiles` (cells of `TILE_DEG`, as
    /// `mdt::tiles_along` gives), one at a time.
    pub fn load(client: &Client, tiles: &BTreeSet<(i32, i32)>, mut progress: impl FnMut(usize, usize)) -> Result<Self> {
        let mut out = HashMap::new();
        for (k, t) in tiles.iter().enumerate() {
            progress(k + 1, tiles.len());
            // Errors come as XML with HTTP 200: only a body of the right size is a tile.
            let whole = |b: &[u8]| b.len() == TILE_PX * TILE_PX * 4;
            if let Fetched::Body(b) = client.get("rgealti", &tile_url(*t), |_, _| false, whole)? {
                out.insert(*t, Grid::parse(*t, &b)?);
            }
        }
        Ok(Self { tiles: out })
    }

    pub fn sample(&self, p: LatLon) -> Option<f64> {
        self.tiles.get(&crate::local::grid_cell(p, TILE_DEG))?.sample(p)
    }

    /// Tiles with any data.
    pub fn len(&self) -> usize {
        self.tiles
            .values()
            .filter(|g| g.z.iter().any(|v| *v > NODATA_BELOW))
            .count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_countries_are_told_apart() {
        let france = [
            (43.977, 7.391),
            (48.85, 2.35),
            (45.76, 4.84),
            (42.70, 9.45),
            (43.48, -1.55),
        ];
        for (lat, lon) in france {
            assert!(in_france(LatLon::new(lat, lon)), "{lat},{lon}");
        }
        // Spain, Italy (Ventimiglia, Turin), Switzerland (Geneva's east), Andorra, Belgium.
        for (lat, lon) in [
            (42.82, -1.64),
            (43.79, 7.61),
            (45.07, 7.69),
            (46.52, 6.63),
            (42.51, 1.52),
            (50.85, 4.35),
        ] {
            assert!(!in_france(LatLon::new(lat, lon)), "{lat},{lon}");
        }
        assert!(in_portugal(LatLon::new(40.32, -7.61)), "Serra da Estrela");
        assert!(in_portugal(LatLon::new(38.72, -9.14)), "Lisbon");
        assert!(!in_portugal(LatLon::new(40.42, -3.70)), "Madrid");
        assert!(!in_portugal(LatLon::new(42.0, -8.0)) || !crate::mdt::in_spain(LatLon::new(42.0, -8.0)));
    }

    #[test]
    fn the_url_asks_latitude_first_for_float32() {
        let u = tile_url((2198, 369));
        assert!(u.contains("BBOX=43.96,7.38,43.98,7.40"), "{u}");
        assert!(u.contains("FORMAT=image/x-bil;bits=32") && u.contains("WIDTH=512"));
    }

    /// A tile whose height is its row number (0 at the north), with a nodata corner.
    fn tile() -> Grid {
        let mut body = Vec::new();
        for row in 0..TILE_PX {
            for col in 0..TILE_PX {
                let v: f32 = if row < 2 && col < 2 { -99415.0 } else { row as f32 };
                body.extend_from_slice(&v.to_le_bytes());
            }
        }
        Grid::parse((2198, 369), &body).unwrap()
    }

    #[test]
    fn heights_are_read_north_down_between_pixel_centres() {
        let g = tile();
        let cell = TILE_DEG / TILE_PX as f64;
        // Row 100's centre, mid tile.
        let lat = g.south + TILE_DEG - 100.5 * cell;
        let h = g.sample(LatLon::new(lat, g.west + TILE_DEG / 2.0)).unwrap();
        assert!((h - 100.0).abs() < 1e-6, "{h}");
        // Half way to row 101.
        let h = g
            .sample(LatLon::new(lat - cell / 2.0, g.west + TILE_DEG / 2.0))
            .unwrap();
        assert!((h - 100.5).abs() < 1e-6, "{h}");
        // The north-west corner is no data (a coast's blend counts as none).
        assert!(g.sample(LatLon::new(g.south + TILE_DEG, g.west)).is_none());
    }

    #[test]
    fn a_tile_of_the_wrong_size_is_refused() {
        assert!(Grid::parse((0, 0), b"<ServiceException/>").is_err());
    }
}
