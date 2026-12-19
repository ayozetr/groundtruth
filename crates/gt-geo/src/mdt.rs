//! Spain's 5 m terrain model (IGN MDT05) from the IGN's open WCS service, and the combined
//! elevation the generator samples: MDT05 where it has data, Copernicus GLO-30 elsewhere.
//!
//! What the service actually returns (checked 2026-12-18 against real answers):
//! - coverage `Elevacion4258_5` covers the Peninsula, the Balearics and the Canaries alike;
//! - `format=application/asc` answers `multipart/related` with an ArcGrid ASCII part whose heights
//!   have millimetres (the GeoTIFF option is 16-bit integers, whole metres: unusable);
//! - the sea, and land outside Spain inside the coverage's envelope (Portugal), read `0.000`;
//! - outside the envelope it answers HTTP 400 "Image extent does not intersect with desired region".
//!
//! MDT05 is a terrain model (bare ground), unlike Copernicus (surface: tree tops, roofs), and is
//! licensed CC BY 4.0 with the attribution in [`MDT05_ATTRIBUTION`].

use crate::dem::Dem;
use crate::http::{Client, Fetched};
use crate::local::LatLon;
use anyhow::{Context, Result};
use std::collections::{BTreeSet, HashMap};

/// The largest grid side accepted from the WCS.
const MAX_GRID_SIDE: f64 = 8000.0;

pub const MDT05_ATTRIBUTION: &str =
    "Elevation in Spain: MDT05, © Instituto Geográfico Nacional de España (CNIG), CC BY 4.0, https://www.ign.es.";

const WCS: &str = "https://servicios.idee.es/wcs-inspire/mdt";
const COVERAGE: &str = "Elevacion4258_5";
/// Tiles are this many degrees square (about 2 km): small enough to fetch only along the route.
pub const TILE_DEG: f64 = 0.02;

/// Spain's mainland as a rough polygon (latitude, longitude): the Portuguese border and the Pyrenees
/// follow the real line within a few km, the coasts run out to sea. Portugal, Andorra and France
/// are outside. Islands and the African cities are boxes.
const MAINLAND: [(f64, f64); 32] = [
    (44.20, -9.90),
    (41.87, -9.90),
    (41.87, -8.87),
    (42.12, -8.20),
    (41.92, -7.20),
    (41.98, -6.58),
    (41.60, -6.20),
    (41.20, -6.70),
    (40.90, -6.85),
    (40.25, -6.85),
    (39.67, -7.53),
    (39.10, -7.00),
    (38.90, -7.03),
    (38.75, -7.25),
    (38.20, -7.30),
    (37.55, -7.50),
    (37.17, -7.40),
    (35.90, -7.40),
    (35.90, -1.50),
    (37.40, 0.60),
    (40.20, 1.20),
    (41.40, 3.60),
    (42.43, 3.25),
    (42.45, 2.10),
    (42.43, 1.78),
    (42.43, 1.42),
    (42.65, 1.40),
    (42.75, 0.60),
    (42.85, -0.40),
    (43.05, -1.10),
    (43.38, -1.79),
    (44.20, -1.79),
];

const ISLANDS: [(f64, f64, f64, f64); 4] = [
    (38.60, 1.10, 40.15, 4.40),     // Balearics
    (27.50, -18.30, 29.60, -13.20), // Canaries
    (35.85, -5.40, 35.93, -5.27),   // Ceuta
    (35.26, -2.98, 35.32, -2.91),   // Melilla
];

pub fn in_spain(p: LatLon) -> bool {
    if ISLANDS
        .iter()
        .any(|&(s, w, n, e)| p.lat >= s && p.lat <= n && p.lon >= w && p.lon <= e)
    {
        return true;
    }
    let mut inside = false;
    for k in 0..MAINLAND.len() {
        let (a, b) = (MAINLAND[k], MAINLAND[(k + 1) % MAINLAND.len()]);
        if (a.0 > p.lat) != (b.0 > p.lat) && p.lon < a.1 + (p.lat - a.0) * (b.1 - a.1) / (b.0 - a.0) {
            inside = !inside;
        }
    }
    inside
}

/// An ArcGrid ASCII grid. Rows run north to south.
#[derive(Debug)]
pub struct Grid {
    ncols: usize,
    nrows: usize,
    /// Longitude of the grid's west edge and latitude of its south edge (cell corners).
    xll: f64,
    yll: f64,
    cell: f64,
    nodata: Option<f64>,
    z: Vec<f32>,
}

impl Grid {
    /// Parses the ASCII grid out of the service's multipart answer (or a bare `.asc`).
    pub fn parse(body: &[u8]) -> Result<Self> {
        let text = String::from_utf8_lossy(body);
        let start = text.find("ncols").context("no ArcGrid header (ncols) in the answer")?;
        let mut lines = text[start..].lines();
        let mut header: HashMap<String, f64> = HashMap::new();
        let mut first_row = None;
        for line in lines.by_ref() {
            let mut parts = line.split_whitespace();
            match (parts.next(), parts.next()) {
                (Some(k), Some(v)) if k.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) => {
                    header.insert(
                        k.to_ascii_lowercase(),
                        v.parse().with_context(|| format!("header {k}={v}"))?,
                    );
                }
                _ => {
                    first_row = Some(line);
                    break;
                }
            }
        }
        let get = |k: &str| {
            header
                .get(k)
                .copied()
                .with_context(|| format!("ArcGrid header lacks {k}"))
        };
        let (cols, rows) = (get("ncols")?, get("nrows")?);
        // A tile is about 400 x 400; anything far larger is a bad answer, not one to allocate for.
        anyhow::ensure!(
            (2.0..=MAX_GRID_SIDE).contains(&cols) && (2.0..=MAX_GRID_SIDE).contains(&rows),
            "implausible grid {cols}x{rows}"
        );
        let (ncols, nrows) = (cols as usize, rows as usize);
        let cell = get("cellsize")?;
        anyhow::ensure!(cell > 0.0, "degenerate grid cell {cell}");
        let mut z = Vec::with_capacity(ncols * nrows);
        for line in first_row.into_iter().chain(lines) {
            if line.starts_with("--") {
                break; // the next multipart section
            }
            for v in line.split_whitespace() {
                z.push(v.parse::<f32>().with_context(|| format!("grid value {v:?}"))?);
            }
            if z.len() >= ncols * nrows {
                break;
            }
        }
        anyhow::ensure!(
            z.len() == ncols * nrows,
            "grid has {} values, expected {}",
            z.len(),
            ncols * nrows
        );
        Ok(Self {
            ncols,
            nrows,
            xll: get("xllcorner")?,
            yll: get("yllcorner")?,
            cell,
            nodata: header.get("nodata_value").copied(),
            z,
        })
    }

    /// Bilinear height between cell centres; `None` outside the grid or where any of the four cells
    /// is missing: nodata, or 0 (the sea, or land outside Spain), so no false heights are blended in.
    pub fn sample(&self, p: LatLon) -> Option<f64> {
        let fx = (p.lon - self.xll) / self.cell - 0.5;
        let fy = (self.yll + self.nrows as f64 * self.cell - p.lat) / self.cell - 0.5;
        if fx < -0.5 || fy < -0.5 || fx > self.ncols as f64 - 0.5 || fy > self.nrows as f64 - 0.5 {
            return None;
        }
        let (fx, fy) = (
            fx.clamp(0.0, (self.ncols - 1) as f64),
            fy.clamp(0.0, (self.nrows - 1) as f64),
        );
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.ncols - 1), (y0 + 1).min(self.nrows - 1));
        let (tx, ty) = (fx - x0 as f64, fy - y0 as f64);
        let mut v = [0.0; 4];
        for (k, (x, y)) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].into_iter().enumerate() {
            let z = self.z[y * self.ncols + x] as f64;
            if z == 0.0 || self.nodata.is_some_and(|n| (z - n).abs() < 1e-6) {
                return None;
            }
            v[k] = z;
        }
        let top = v[0] * (1.0 - tx) + v[1] * tx;
        let bottom = v[2] * (1.0 - tx) + v[3] * tx;
        Some(top * (1.0 - ty) + bottom * ty)
    }
}

fn tile_of(p: LatLon) -> (i32, i32) {
    crate::local::grid_cell(p, TILE_DEG)
}

/// The tiles within `margin_m` of a polyline.
pub fn tiles_along(points: &[LatLon], margin_m: f64) -> BTreeSet<(i32, i32)> {
    crate::local::cells_along(points, margin_m, TILE_DEG)
}

pub fn tile_url(t: (i32, i32)) -> String {
    let (s, w) = (t.0 as f64 * TILE_DEG, t.1 as f64 * TILE_DEG);
    format!(
        "{WCS}?service=WCS&request=GetCoverage&version=2.0.1&coverageId={COVERAGE}\
         &subset=Lat({s:.2},{:.2})&subset=Long({w:.2},{:.2})&format=application/asc",
        s + TILE_DEG,
        w + TILE_DEG
    )
}

pub struct Mdt05 {
    tiles: HashMap<(i32, i32), Grid>,
}

impl Mdt05 {
    /// Fetches (or reads from the cache) every tile in `tiles`, one at a time to be gentle with the
    /// public service. Tiles outside the coverage are skipped.
    pub fn load(client: &Client, tiles: &BTreeSet<(i32, i32)>, mut progress: impl FnMut(usize, usize)) -> Result<Self> {
        let mut out = HashMap::new();
        for (k, t) in tiles.iter().enumerate() {
            progress(k + 1, tiles.len());
            let url = tile_url(*t);
            let outside = |status: u16, body: &[u8]| {
                status == 400 && String::from_utf8_lossy(body).contains("does not intersect")
            };
            // Only an answer that reads in full is cached: a truncated grid would fail every build.
            let grid = |b: &[u8]| Grid::parse(b).is_ok();
            if let Fetched::Body(b) = client.get("mdt05", &url, outside, grid)? {
                out.insert(
                    *t,
                    Grid::parse(&b).with_context(|| format!("reading MDT05 tile {t:?}"))?,
                );
            }
        }
        Ok(Self { tiles: out })
    }

    pub fn sample(&self, p: LatLon) -> Option<f64> {
        self.tiles.get(&tile_of(p))?.sample(p)
    }

    pub fn len(&self) -> usize {
        self.tiles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }
}

/// The elevation a track is built on: a country's own terrain model where it has data (MDT05 in
/// Spain, RGE ALTI in France), Copernicus everywhere else.
pub struct Elevation {
    pub mdt05: Option<Mdt05>,
    pub rgealti: Option<crate::rgealti::RgeAlti>,
    pub copernicus: Dem,
}

impl Elevation {
    /// The bare ground from a country's terrain model, where there is one.
    pub fn ground(&self, p: LatLon) -> Option<f64> {
        self.mdt05
            .as_ref()
            .and_then(|m| m.sample(p))
            .or_else(|| self.rgealti.as_ref().and_then(|r| r.sample(p)))
    }

    pub fn height(&self, p: LatLon) -> f64 {
        self.ground(p).unwrap_or_else(|| self.copernicus.sample(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The service's real framing (multipart, CRLF, an aux.xml and a .prj part after the grid), with
    /// a 4 x 3 grid instead of the real 444 x 444.
    const ANSWER: &[u8] = b"\r\n--wcs\r\nContent-Type: application/asc\r\nContent-Description: coverage data\r\n\
Content-Transfer-Encoding: binary\r\nContent-ID: coverage/out.asc\r\nContent-Disposition: INLINE; filename=out.asc\r\n\r\n\
ncols        4\r\nnrows        3\r\nxllcorner    -16.400000000000\r\nyllcorner    28.410000000000\r\n\
cellsize     0.010000000000\r\n 10.000 20.000 30.000 40.000\r\n 50.000 60.000 70.000 80.000\r\n\
 90.000 100.000 0.000 120.000\r\n\r\n--wcs\r\nContent-Type: application/octet-stream\r\n\r\n<PAMDataset>\n</PAMDataset>\n\r\n\
--wcs\r\nContent-ID: coverage/out.prj\r\n\r\nGEOGCS[\"GCS_WGS_1984\"]\r\n--wcs--\r\n";

    #[test]
    fn refuses_a_grid_too_large_to_be_real() {
        // Before the cap this asked for 40 GB and aborted.
        let huge = b"ncols 100000\nnrows 100000\nxllcorner 0\nyllcorner 0\ncellsize 5\n1 2 3\n";
        let err = Grid::parse(huge).unwrap_err();
        assert!(err.to_string().contains("implausible grid"), "{err}");
    }

    #[test]
    fn parses_the_multipart_answer() {
        let g = Grid::parse(ANSWER).unwrap();
        assert_eq!((g.ncols, g.nrows, g.z.len()), (4, 3, 12));
        // Centre of the top-left cell: west edge + half a cell, north edge - half a cell.
        let h = g.sample(LatLon::new(28.44 - 0.005, -16.40 + 0.005)).unwrap();
        assert!((h - 10.0).abs() < 1e-9, "{h}");
        // Halfway between the first two cells of the top row.
        let h = g.sample(LatLon::new(28.435, -16.39)).unwrap();
        assert!((h - 15.0).abs() < 1e-9, "{h}");
        // Next to the 0 (sea or outside Spain): no value, so Copernicus is used there.
        assert!(g.sample(LatLon::new(28.415, -16.38)).is_none());
        assert!(g.sample(LatLon::new(28.50, -16.39)).is_none());
    }

    /// A real answer for Lat(28.41,28.42) Long(-16.40,-16.39), when given (`GT_TEST_MDT=/path`);
    /// skipped otherwise, so the suite stays offline.
    #[test]
    fn reads_a_real_answer() {
        let Some(path) = std::env::var_os("GT_TEST_MDT") else {
            return;
        };
        let g = Grid::parse(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!((g.ncols, g.nrows), (222, 222));
        // The first value of the file is the north-west cell's centre.
        let nw = LatLon::new(28.42 - g.cell / 2.0, -16.40 + g.cell / 2.0);
        assert!((g.sample(nw).unwrap() - 1365.010).abs() < 1e-3);
    }

    #[test]
    fn tiles_follow_the_route() {
        let t = tiles_along(&[LatLon::new(28.405, -16.405), LatLon::new(28.405, -16.345)], 100.0);
        // Along one row of tiles, about 0.06 degrees long: 3 or 4 tiles plus their neighbours' edges.
        assert!(t.iter().all(|(i, _)| *i == 1420), "{t:?}");
        assert!((3..=5).contains(&t.len()), "{t:?}");
        assert!(tile_url((1420, -821)).contains("subset=Lat(28.40,28.42)&subset=Long(-16.42,-16.40)"));
    }

    #[test]
    fn knows_roughly_where_spain_is() {
        let yes = [
            (28.4, -16.4, "Tenerife"),
            (40.4, -3.7, "Madrid"),
            (39.57, 2.65, "Palma"),
            (38.88, -6.97, "Badajoz"),
            (38.68, -7.10, "Olivenza"),
            (42.24, -8.72, "Vigo"),
            (42.00, -7.00, "Ourense border side"),
            (43.32, -1.98, "San Sebastián"),
            (42.43, 1.0, "Pallars, Pyrenees"),
            (42.36, 1.46, "La Seu d'Urgell"),
            (36.72, -4.42, "Málaga"),
            (41.39, 2.17, "Barcelona"),
            (35.89, -5.32, "Ceuta"),
        ];
        let no = [
            (38.80, -9.38, "Sintra"),
            (41.15, -8.61, "Porto"),
            (38.88, -7.16, "Elvas"),
            (39.02, -7.07, "Campo Maior"),
            (41.80, -6.76, "Bragança"),
            (37.02, -7.93, "Faro"),
            (42.51, 1.52, "Andorra la Vella"),
            (43.49, -1.47, "Bayonne"),
            (42.70, 2.89, "Perpignan"),
            (48.8, 2.3, "Paris"),
            (34.02, -6.84, "Rabat"),
        ];
        for (lat, lon, name) in yes {
            assert!(in_spain(LatLon::new(lat, lon)), "{name} should be in Spain");
        }
        for (lat, lon, name) in no {
            assert!(!in_spain(LatLon::new(lat, lon)), "{name} shouldn't be in Spain");
        }
    }
}
