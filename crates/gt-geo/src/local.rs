//! WGS84 coordinates to a local east-north-up frame in metres, around an origin near the track.
//!
//! A track spans a few tens of kilometres at most, so a tangent plane at its centre keeps the error far
//! below what the elevation data can resolve. Going through ECEF (rather than an equirectangular
//! approximation) keeps distances right at any latitude.

use glam::DVec3;

/// WGS84 semi-major axis and flattening.
const A: f64 = 6_378_137.0;
const F: f64 = 1.0 / 298.257_223_563;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LatLon {
    pub lat: f64,
    pub lon: f64,
}

impl LatLon {
    pub fn new(lat: f64, lon: f64) -> Self {
        Self { lat, lon }
    }
}

impl std::str::FromStr for LatLon {
    type Err = anyhow::Error;

    /// Parses `"lat,lon"` in decimal degrees.
    fn from_str(s: &str) -> anyhow::Result<Self> {
        let (a, b) = s
            .split_once(',')
            .ok_or_else(|| anyhow::anyhow!("expected \"lat,lon\", got {s:?}"))?;
        let lat: f64 = a.trim().parse()?;
        let lon: f64 = b.trim().parse()?;
        anyhow::ensure!((-90.0..=90.0).contains(&lat), "latitude out of range: {lat}");
        anyhow::ensure!((-180.0..=180.0).contains(&lon), "longitude out of range: {lon}");
        Ok(Self { lat, lon })
    }
}

fn ecef(p: LatLon, h: f64) -> DVec3 {
    let e2 = F * (2.0 - F);
    let (sl, cl) = p.lat.to_radians().sin_cos();
    let (so, co) = p.lon.to_radians().sin_cos();
    let n = A / (1.0 - e2 * sl * sl).sqrt();
    DVec3::new((n + h) * cl * co, (n + h) * cl * so, (n * (1.0 - e2) + h) * sl)
}

/// A tangent plane at `origin`. `to_enu` gives (east, north) in metres; heights are handled separately
/// (elevation above the ellipsoid's tangent plane is not what a driver feels; the DEM's own heights are).
#[derive(Debug, Clone, Copy)]
pub struct LocalFrame {
    pub origin: LatLon,
    o: DVec3,
    e: DVec3,
    n: DVec3,
}

impl LocalFrame {
    pub fn new(origin: LatLon) -> Self {
        let (sl, cl) = origin.lat.to_radians().sin_cos();
        let (so, co) = origin.lon.to_radians().sin_cos();
        Self {
            origin,
            o: ecef(origin, 0.0),
            e: DVec3::new(-so, co, 0.0),
            n: DVec3::new(-sl * co, -sl * so, cl),
        }
    }

    /// (east, north) in metres from the origin.
    pub fn to_en(&self, p: LatLon) -> (f64, f64) {
        let d = ecef(p, 0.0) - self.o;
        (d.dot(self.e), d.dot(self.n))
    }

    /// Inverse of `to_en`, by Newton iteration on the forward map (two or three steps reach
    /// micrometres for points within 100 km).
    pub fn to_latlon(&self, east: f64, north: f64) -> LatLon {
        let mut p = LatLon::new(
            self.origin.lat + north / 111_320.0,
            self.origin.lon + east / (111_320.0 * self.origin.lat.to_radians().cos().max(1e-6)),
        );
        for _ in 0..6 {
            let (e, n) = self.to_en(p);
            let (de, dn) = (east - e, north - n);
            if de.abs() < 1e-7 && dn.abs() < 1e-7 {
                break;
            }
            // Local Jacobian by finite differences: cheap and robust enough for this use.
            let h = 1e-6;
            let (e1, n1) = self.to_en(LatLon::new(p.lat + h, p.lon));
            let (e2, n2) = self.to_en(LatLon::new(p.lat, p.lon + h));
            let (a, b, c, d) = ((e1 - e) / h, (e2 - e) / h, (n1 - n) / h, (n2 - n) / h);
            let det = a * d - b * c;
            p.lat += (d * de - b * dn) / det;
            p.lon += (-c * de + a * dn) / det;
        }
        p
    }
}

/// The cell of a grid of `deg`-degree squares that holds `p`, as (row, column) from the equator and
/// the meridian.
pub fn grid_cell(p: LatLon, deg: f64) -> (i32, i32) {
    ((p.lat / deg).floor() as i32, (p.lon / deg).floor() as i32)
}

/// The cells of a `deg`-degree grid within `margin_m` of a polyline, sampled every 50 m.
pub fn cells_along(points: &[LatLon], margin_m: f64, deg: f64) -> std::collections::BTreeSet<(i32, i32)> {
    let mut out = std::collections::BTreeSet::new();
    let mut dense = Vec::new();
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let d = ((b.lat - a.lat) * 111_320.0).hypot((b.lon - a.lon) * 111_320.0 * a.lat.to_radians().cos());
        let n = (d / 50.0).ceil().max(1.0) as usize;
        for k in 0..n {
            let t = k as f64 / n as f64;
            dense.push(LatLon::new(a.lat + (b.lat - a.lat) * t, a.lon + (b.lon - a.lon) * t));
        }
    }
    dense.extend(points.last().copied());
    for p in dense {
        let dlat = margin_m / 111_320.0;
        let dlon = margin_m / (111_320.0 * p.lat.to_radians().cos().max(1e-6));
        let (s, w) = grid_cell(LatLon::new(p.lat - dlat, p.lon - dlon), deg);
        let (n, e) = grid_cell(LatLon::new(p.lat + dlat, p.lon + dlon), deg);
        for i in s..=n {
            for j in w..=e {
                out.insert((i, j));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_within_a_micrometre() {
        let f = LocalFrame::new(LatLon::new(28.35, -16.45));
        for (e, n) in [(0.0, 0.0), (12_000.0, -7_500.0), (-30_000.0, 25_000.0)] {
            let p = f.to_latlon(e, n);
            let (e2, n2) = f.to_en(p);
            assert!((e - e2).abs() < 1e-6 && (n - n2).abs() < 1e-6, "{e},{n} -> {e2},{n2}");
        }
    }

    #[test]
    fn one_degree_of_latitude_is_about_111_km() {
        let f = LocalFrame::new(LatLon::new(28.0, -16.0));
        let (_, n) = f.to_en(LatLon::new(29.0, -16.0));
        assert!((n - 110_860.0).abs() < 300.0, "{n}");
    }

    #[test]
    fn parses_lat_lon() {
        let p: LatLon = " 28.4, -16.3 ".parse().unwrap();
        assert_eq!(p, LatLon::new(28.4, -16.3));
        assert!("91,0".parse::<LatLon>().is_err());
        assert!("28.4".parse::<LatLon>().is_err());
    }
}
