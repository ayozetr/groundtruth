//! Building footprints and floor counts from Spain's Catastro (INSPIRE Buildings WFS).
//!
//! Checked against the service on 2026-12-18:
//! - `typenames=bu:BuildingPart` carries `numberOfFloorsAboveGround` (on `bu:Building` it's empty);
//!   parts with 0 floors above ground are courtyards, terraces or basements;
//! - with `srsname` and the bbox in `urn:ogc:def:crs:EPSG::4326` the order is latitude first, in
//!   the bbox and in `posList`;
//! - an area with no buildings answers an `ExceptionReport` "No records founded"; a 2 km box in a
//!   town doesn't answer in 100 s, a 400 m one takes about 20 s, so the corridor is fetched in
//!   0.004-degree tiles.

use crate::http::{Client, Fetched};
use crate::local::{LatLon, cells_along};
use anyhow::{Context, Result};
use std::collections::{BTreeSet, HashSet};

pub const CATASTRO_ATTRIBUTION: &str =
    "Buildings in Spain: © Dirección General del Catastro (Sede Electrónica del Catastro), INSPIRE WFS.";

const WFS: &str = "https://ovc.catastro.meh.es/INSPIRE/wfsBU.aspx";
pub const TILE_DEG: f64 = 0.004;
const NO_RECORDS: &str = "No records founded";

/// One part of a building: its footprint and how many floors it rises above the ground.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub id: String,
    /// Exterior ring, closing point not repeated.
    pub outline: Vec<LatLon>,
    pub floors: u32,
}

pub fn tile_url(t: (i32, i32)) -> String {
    let (s, w) = (t.0 as f64 * TILE_DEG, t.1 as f64 * TILE_DEG);
    let crs = "urn:ogc:def:crs:EPSG::4326";
    format!(
        "{WFS}?service=WFS&version=2.0.0&request=GetFeature&typenames=bu:BuildingPart&srsname={crs}\
         &bbox={s:.4},{w:.4},{:.4},{:.4},{crs}",
        s + TILE_DEG,
        w + TILE_DEG
    )
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let i = text.find(open)? + open.len();
    let j = text[i..].find(close)? + i;
    Some(&text[i..j])
}

/// Parses a GetFeature answer. Parts without a usable footprint or with no floors above ground are
/// left out.
pub fn parse(body: &[u8]) -> Result<Vec<Part>> {
    // The service declares ISO-8859-1; ids and numbers are ASCII, so a lossy read is enough.
    let text = String::from_utf8_lossy(body);
    if text.contains("ExceptionReport") {
        anyhow::ensure!(
            text.contains(NO_RECORDS),
            "Catastro error: {}",
            text.chars().take(400).collect::<String>()
        );
        return Ok(Vec::new());
    }
    anyhow::ensure!(text.contains("FeatureCollection"), "not a WFS feature collection");
    let mut out = Vec::new();
    for chunk in text.split("<bu-ext2d:BuildingPart ").skip(1) {
        let chunk = chunk.split("</bu-ext2d:BuildingPart>").next().unwrap_or(chunk);
        let id = between(chunk, "gml:id=\"", "\"").unwrap_or_default().to_string();
        let floors: u32 = between(chunk, "<bu-ext2d:numberOfFloorsAboveGround>", "<")
            .and_then(|v| v.trim().parse::<u32>().ok())
            .unwrap_or(0)
            // As OSM's: nothing on these roads is taller, and a garbage value mustn't be a tower.
            .min(60);
        let Some(exterior) = between(chunk, "<gml:exterior>", "</gml:exterior>") else {
            continue;
        };
        let Some(pos) = between(exterior, ">", "</gml:posList>").and_then(|p| p.rsplit('>').next()) else {
            continue;
        };
        let nums: Vec<f64> = pos.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        let mut outline: Vec<LatLon> = nums
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| LatLon::new(c[0], c[1]))
            .collect();
        if outline.len() > 1 && outline.first() == outline.last() {
            outline.pop();
        }
        if floors == 0 || outline.len() < 3 {
            continue;
        }
        out.push(Part { id, outline, floors });
    }
    Ok(out)
}

/// Every building part within `margin_m` of the route, fetched tile by tile (cached), each once.
pub fn load(
    client: &Client,
    route: &[LatLon],
    margin_m: f64,
    mut progress: impl FnMut(usize, usize),
) -> Result<Vec<Part>> {
    let tiles: BTreeSet<(i32, i32)> = cells_along(route, margin_m, TILE_DEG);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (k, t) in tiles.iter().enumerate() {
        progress(k + 1, tiles.len());
        // Only an answer that reads in full is cached.
        let valid = |b: &[u8]| parse(b).is_ok();
        if let Fetched::Body(b) = client.get("catastro", &tile_url(*t), |_, _| false, valid)? {
            for part in parse(&b).with_context(|| format!("Catastro tile {t:?}"))? {
                // A part crossing a tile edge comes back from both tiles.
                if seen.insert(part.id.clone()) {
                    out.push(part);
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The service's real layout for one part (trimmed: the real one also has addresses, dates,
    /// references and an envelope), and the no-records answer.
    const ANSWER: &str = r#"<?xml version="1.0" encoding="ISO-8859-1"?>
<gml:FeatureCollection gml:id="ES.SDGC.BU">
<gml:featureMember>
<bu-ext2d:BuildingPart gml:id="ES.SDGC.BU.1117314CS7511N_part1">
      <bu-ext2d:geometry>
         <gml:Surface gml:id="Surface_ES.SDGC.BU.1117314CS7511N_part1" srsName="urn:ogc:def:crs:EPSG::4326">
           <gml:patches><gml:PolygonPatch><gml:exterior><gml:LinearRing>
                      <gml:posList srsDimension="2" count="6"> 28.486967 -16.315834 28.486977 -16.315867 28.48708 -16.315827 28.487077 -16.315817 28.48707 -16.315791 28.486967 -16.315834</gml:posList>
           </gml:LinearRing></gml:exterior></gml:PolygonPatch></gml:patches>
         </gml:Surface>
      </bu-ext2d:geometry>
      <bu-ext2d:numberOfFloorsAboveGround>6</bu-ext2d:numberOfFloorsAboveGround>
      <bu-ext2d:heightBelowGround uom="m">3</bu-ext2d:heightBelowGround>
</bu-ext2d:BuildingPart>
</gml:featureMember>
<gml:featureMember>
<bu-ext2d:BuildingPart gml:id="ES.SDGC.BU.1117314CS7511N_part2">
      <gml:exterior><gml:LinearRing><gml:posList srsDimension="2" count="4">28.4 -16.3 28.5 -16.3 28.5 -16.2 28.4 -16.3</gml:posList></gml:LinearRing></gml:exterior>
      <bu-ext2d:numberOfFloorsAboveGround>0</bu-ext2d:numberOfFloorsAboveGround>
</bu-ext2d:BuildingPart>
</gml:featureMember>
</gml:FeatureCollection>"#;

    #[test]
    fn a_long_error_with_accents_is_reported_not_a_panic() {
        // ISO-8859-1 bytes become 3-byte replacement characters; one straddles byte 400.
        let mut body = b"<ows:ExceptionReport>".to_vec();
        body.extend(std::iter::repeat_n(b'x', 378));
        body.extend([0xe1, 0xe9, 0xed]);
        let err = parse(&body).unwrap_err();
        assert!(err.to_string().starts_with("Catastro error"), "{err}");
    }

    #[test]
    fn parses_parts_latitude_first_and_skips_zero_floors() {
        let parts = parse(ANSWER.as_bytes()).unwrap();
        assert_eq!(parts.len(), 1);
        let p = &parts[0];
        assert_eq!(p.floors, 6);
        assert_eq!(p.outline.len(), 5);
        assert_eq!(p.outline[0], LatLon::new(28.486967, -16.315834));
        let none = "<ExceptionReport><Exception><ExceptionText><![CDATA[No records founded for BBOX and SRS provided]]></ExceptionText></Exception></ExceptionReport>";
        assert!(parse(none.as_bytes()).unwrap().is_empty());
        assert!(parse(b"<ExceptionReport>Something else</ExceptionReport>").is_err());
    }

    /// A real answer when given (`GT_TEST_CATASTRO=/path`, BuildingPart over
    /// 28.4870,-16.3170,28.4880,-16.3155: 180 parts); skipped otherwise.
    #[test]
    fn reads_a_real_answer() {
        let Some(path) = std::env::var_os("GT_TEST_CATASTRO") else {
            return;
        };
        let parts = parse(&std::fs::read(path).unwrap()).unwrap();
        assert!(parts.len() > 100 && parts.len() <= 180, "{}", parts.len());
        assert!(
            parts
                .iter()
                .all(|p| (1..=20).contains(&p.floors) && p.outline.len() >= 3)
        );
        assert!(parts.iter().all(|p| {
            p.outline
                .iter()
                .all(|q| (28.48..28.49).contains(&q.lat) && (-16.32..-16.31).contains(&q.lon))
        }));
    }

    #[test]
    fn tile_bbox_is_latitude_first() {
        let u = tile_url((7121, -4079));
        assert!(
            u.contains("bbox=28.4840,-16.3160,28.4880,-16.3120,urn:ogc:def:crs:EPSG::4326"),
            "{u}"
        );
    }
}
