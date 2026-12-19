//! Drivable roads from OpenStreetMap, through the Overpass API.

use crate::http::Client;
use crate::local::LatLon;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::HashMap;

/// Public Overpass instances, tried in order. The main one is often at capacity; the others mirror it.
pub const OVERPASS_URLS: &[&str] = &[
    "https://overpass-api.de/api/interpreter",
    "https://overpass.private.coffee/api/interpreter",
    "https://maps.mail.ru/osm/tools/overpass/api/interpreter",
];

/// The `highway` values a car can drive on. Paths, footways, cycleways and the like are left out.
pub const DRIVABLE: &[&str] = &[
    "motorway",
    "motorway_link",
    "trunk",
    "trunk_link",
    "primary",
    "primary_link",
    "secondary",
    "secondary_link",
    "tertiary",
    "tertiary_link",
    "unclassified",
    "residential",
    "living_street",
    "service",
    "track",
    "road",
];

#[derive(Debug, Clone, Copy)]
pub struct BBox {
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
}

impl BBox {
    /// The smallest box holding `points`, grown by `margin_m` metres on every side.
    pub fn around(points: &[LatLon], margin_m: f64) -> Self {
        let mut b = BBox {
            south: 90.0,
            west: 180.0,
            north: -90.0,
            east: -180.0,
        };
        for p in points {
            b.south = b.south.min(p.lat);
            b.north = b.north.max(p.lat);
            b.west = b.west.min(p.lon);
            b.east = b.east.max(p.lon);
        }
        let dlat = margin_m / 111_320.0;
        let dlon = margin_m / (111_320.0 * ((b.south + b.north) / 2.0).to_radians().cos().max(1e-6));
        BBox {
            south: b.south - dlat,
            west: b.west - dlon,
            north: b.north + dlat,
            east: b.east + dlon,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Way {
    pub id: i64,
    pub nodes: Vec<i64>,
    pub tags: HashMap<String, String>,
}

impl Way {
    pub fn tag(&self, k: &str) -> Option<&str> {
        self.tags.get(k).map(String::as_str)
    }
}

#[derive(Debug, Default)]
pub struct RoadData {
    pub nodes: HashMap<i64, LatLon>,
    pub ways: Vec<Way>,
}

#[derive(Deserialize)]
struct Answer {
    elements: Vec<Element>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Element {
    Node {
        id: i64,
        lat: f64,
        lon: f64,
    },
    Way {
        id: i64,
        nodes: Vec<i64>,
        #[serde(default)]
        tags: HashMap<String, String>,
    },
    #[serde(other)]
    Other,
}

pub fn query(bbox: BBox) -> String {
    let filter = DRIVABLE.join("|");
    format!(
        "[out:json][timeout:120];way[\"highway\"~\"^({filter})$\"]({:.6},{:.6},{:.6},{:.6});(._;>;);out body;",
        bbox.south, bbox.west, bbox.north, bbox.east
    )
}

pub fn parse(json: &[u8]) -> Result<RoadData> {
    let answer: Answer = serde_json::from_slice(json).context("parsing the Overpass answer")?;
    let mut data = RoadData::default();
    for e in answer.elements {
        match e {
            Element::Node { id, lat, lon } => {
                data.nodes.insert(id, LatLon::new(lat, lon));
            }
            Element::Way { id, nodes, tags } => data.ways.push(Way { id, nodes, tags }),
            Element::Other => {}
        }
    }
    // A way whose nodes the answer lacks can't be drawn; Overpass's recurse should prevent it, but a
    // truncated answer would leave the route silently wrong, so say so.
    let missing = data
        .ways
        .iter()
        .flat_map(|w| &w.nodes)
        .filter(|n| !data.nodes.contains_key(n))
        .count();
    anyhow::ensure!(
        missing == 0,
        "the Overpass answer lacks {missing} way nodes (truncated?)"
    );
    Ok(data)
}

pub fn fetch(client: &Client, bbox: BBox) -> Result<RoadData> {
    let q = query(bbox);
    let body = client.post_form("overpass", OVERPASS_URLS, &[("data", &q)], reject)?;
    parse(&body)
}

/// Overpass reports overload and timeouts with HTTP 200: as an HTML/XML page, or as JSON whose
/// `remark` says the query failed (with the elements cut short). Neither is a usable answer.
/// An answer that doesn't parse in full (missing nodes from a cut-short response) is rejected too,
/// so it is retried rather than cached.
pub fn reject(body: &[u8]) -> Option<String> {
    if let Some(p) = page_problem(body) {
        return Some(p);
    }
    parse(body).err().map(|e| format!("unusable Overpass answer: {e}"))
}

fn page_problem(body: &[u8]) -> Option<String> {
    let start = body.iter().position(|b| !b.is_ascii_whitespace()).map(|i| body[i]);
    if start != Some(b'{') {
        let text = String::from_utf8_lossy(&body[..body.len().min(4000)]);
        let msg = text
            .lines()
            .find(|l| l.contains("Error"))
            .unwrap_or("not JSON")
            .trim()
            .to_string();
        return Some(format!(
            "Overpass error page: {}",
            msg.chars().take(200).collect::<String>()
        ));
    }
    #[derive(Deserialize)]
    struct Remark {
        remark: Option<String>,
    }
    match serde_json::from_slice::<Remark>(body) {
        Ok(Remark { remark: Some(r) }) if r.contains("error") => Some(format!("Overpass remark: {r}")),
        Ok(_) => None,
        Err(e) => Some(format!("unreadable Overpass JSON: {e}")),
    }
}

/// A wall, fence, hedge or barrier along the ground, as drawn on the map.
#[derive(Debug, Clone, PartialEq)]
pub struct Barrier {
    pub line: Vec<LatLon>,
    pub kind: BarrierKind,
}

/// What a barrier on the map is, as far as drawing it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarrierKind {
    /// A wall, retaining wall or town wall.
    Wall,
    /// A metal or concrete road barrier.
    Rail,
    /// A fence of posts and wire or mesh: what a fence is when the map says nothing more.
    WireFence,
    /// A wooden fence: `fence_type` wood, split rail, picket, pole or panel, or `material=wood`.
    WoodFence,
    Hedge,
}

/// The kind of a way's `barrier` tag (with `fence_type` and `material` for fences); `None` for
/// barriers that aren't lines along the ground (gates, kerbs, ditches...).
pub fn barrier_kind(tags: &HashMap<String, String>) -> Option<BarrierKind> {
    let tag = |k: &str| tags.get(k).map(String::as_str);
    Some(match tag("barrier")? {
        "wall" | "retaining_wall" | "city_wall" => BarrierKind::Wall,
        "guard_rail" | "jersey_barrier" => BarrierKind::Rail,
        "hedge" => BarrierKind::Hedge,
        "fence" => {
            let wood = matches!(
                tag("fence_type"),
                Some("wood" | "split_rail" | "picket" | "pole" | "panel" | "railing")
            ) || tag("material") == Some("wood");
            if wood {
                BarrierKind::WoodFence
            } else {
                BarrierKind::WireFence
            }
        }
        _ => return None,
    })
}

/// Walls, fences, hedges and road barriers within `margin_m` of the route.
pub fn fetch_barriers(client: &Client, route: &[LatLon], margin_m: f64) -> Result<Vec<Barrier>> {
    let body = client.post_form(
        "overpass",
        OVERPASS_URLS,
        &[("data", &barriers_query(route, margin_m))],
        reject,
    )?;
    Ok(barriers(&parse(&body)?))
}

pub fn barriers(data: &RoadData) -> Vec<Barrier> {
    data.ways
        .iter()
        .filter(|w| w.nodes.len() >= 2)
        .filter_map(|w| {
            Some(Barrier {
                kind: barrier_kind(&w.tags)?,
                line: w.nodes.iter().map(|n| data.nodes[n]).collect(),
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Building {
    pub outline: Vec<LatLon>,
    pub floors: u32,
}

/// Floors from a building's tags: `building:levels`, else `height` at 3 m a floor, else a
/// default by kind (checked on a real answer around Sintra, 2026-12-18: 4 of 235 buildings had
/// levels, none a height). `None` for structures without walls to draw.
pub fn building_floors(tags: &HashMap<String, String>) -> Option<u32> {
    let kind = tags.get("building").map(String::as_str).unwrap_or("yes");
    if matches!(
        kind,
        "roof" | "carport" | "collapsed" | "ruins" | "construction" | "no" | "proposed" | "destroyed"
    ) {
        return None;
    }
    let number = |k: &str| {
        tags.get(k).and_then(|v| {
            v.trim()
                .trim_end_matches('m')
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .ok()
        })
    };
    if let Some(l) = number("building:levels").filter(|l| *l >= 1.0) {
        return Some(l.round().min(60.0) as u32);
    }
    if let Some(h) = number("height").filter(|h| *h >= 2.0) {
        return Some((h / 3.0).round().clamp(1.0, 60.0) as u32);
    }
    Some(match kind {
        "garage" | "garages" | "shed" | "hut" | "cabin" | "kiosk" | "barn" | "farm_auxiliary" | "greenhouse" => 1,
        "apartments" | "hotel" | "office" | "commercial" => 4,
        "industrial" | "warehouse" | "retail" | "supermarket" => 2,
        _ => 2,
    })
}

pub fn buildings_query(route: &[LatLon], margin_m: f64) -> String {
    around_query(route, margin_m, "way[\"building\"]")
}

/// Walls and barriers within `margin_m` of the route.
pub fn barriers_query(route: &[LatLon], margin_m: f64) -> String {
    around_query(
        route,
        margin_m,
        "way[\"barrier\"~\"^(wall|retaining_wall|city_wall|guard_rail|jersey_barrier|fence|hedge)$\"]",
    )
}

/// `select` ways within `margin_m` of the route, with their nodes.
fn around_query(route: &[LatLon], margin_m: f64, select: &str) -> String {
    // Overpass's `around` takes a polyline; points every ~100 m keep the query short.
    let mut pts = Vec::new();
    let mut last: Option<LatLon> = None;
    for p in route {
        if last.is_none_or(|l| (p.lat - l.lat).hypot((p.lon - l.lon) * p.lat.to_radians().cos()) * 111_320.0 > 100.0) {
            pts.push(*p);
            last = Some(*p);
        }
    }
    if let (Some(a), Some(b)) = (pts.last(), route.last())
        && a != b
    {
        pts.push(*b);
    }
    let line: Vec<String> = pts.iter().map(|p| format!("{:.6},{:.6}", p.lat, p.lon)).collect();
    format!(
        "[out:json][timeout:180];{select}(around:{margin_m:.0},{});(._;>;);out body;",
        line.join(",")
    )
}

/// A sign OSM maps as a node: a stop or give-way line, or a milestone with its distance.
#[derive(Debug, Clone, PartialEq)]
pub struct SignNode {
    pub pos: LatLon,
    pub kind: SignKind,
    /// A milestone's distance as shown on it (whole kilometres), if mapped.
    pub label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignKind {
    Stop,
    GiveWay,
    Milestone,
}

pub fn signs_query(route: &[LatLon], margin_m: f64) -> String {
    around_query(route, margin_m, "node[\"highway\"~\"^(stop|give_way|milestone)$\"]")
}

/// Stops, give-ways and milestones within `margin_m` of the route.
pub fn fetch_signs(client: &Client, route: &[LatLon], margin_m: f64) -> Result<Vec<SignNode>> {
    let body = client.post_form(
        "overpass",
        OVERPASS_URLS,
        &[("data", &signs_query(route, margin_m))],
        reject,
    )?;
    parse_signs(&body)
}

pub fn parse_signs(json: &[u8]) -> Result<Vec<SignNode>> {
    #[derive(Deserialize)]
    struct Answer {
        elements: Vec<Node>,
    }
    #[derive(Deserialize)]
    struct Node {
        #[serde(default)]
        lat: Option<f64>,
        #[serde(default)]
        lon: Option<f64>,
        #[serde(default)]
        tags: HashMap<String, String>,
    }
    let answer: Answer = serde_json::from_slice(json).context("parsing the Overpass answer")?;
    Ok(answer
        .elements
        .into_iter()
        .filter_map(|n| {
            let kind = match n.tags.get("highway")?.as_str() {
                "stop" => SignKind::Stop,
                "give_way" => SignKind::GiveWay,
                "milestone" => SignKind::Milestone,
                _ => return None,
            };
            // "12", "12.3", "12,3" or "12 km": the whole kilometres.
            let label = n.tags.get("distance").or_else(|| n.tags.get("pk")).and_then(|d| {
                let whole: String = d.trim().chars().take_while(|c| c.is_ascii_digit()).collect();
                (!whole.is_empty() && whole.len() <= 4).then_some(whole)
            });
            if kind == SignKind::Milestone && label.is_none() {
                return None;
            }
            Some(SignNode {
                pos: LatLon::new(n.lat?, n.lon?),
                kind,
                label,
            })
        })
        .collect())
}

/// A named place a direction sign can point to: a city, a town, a village or a hamlet.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub pos: LatLon,
    pub name: String,
    /// 4 a city, 3 a town, 2 a village, 1 a hamlet: how far its name carries on a sign.
    pub rank: u8,
}

/// Places a sign can name: cities, towns, villages and hamlets in `bbox`.
pub fn places_query(bbox: BBox) -> String {
    format!(
        "[out:json][timeout:60];node[\"place\"~\"^(city|town|village|hamlet)$\"][\"name\"]({:.6},{:.6},{:.6},{:.6});out body;",
        bbox.south, bbox.west, bbox.north, bbox.east
    )
}

/// Cities, towns, villages and hamlets in `bbox`.
pub fn fetch_places(client: &Client, bbox: BBox) -> Result<Vec<Place>> {
    let body = client.post_form("overpass", OVERPASS_URLS, &[("data", &places_query(bbox))], reject)?;
    parse_places(&body)
}

pub fn parse_places(json: &[u8]) -> Result<Vec<Place>> {
    #[derive(Deserialize)]
    struct Answer {
        elements: Vec<Node>,
    }
    #[derive(Deserialize)]
    struct Node {
        #[serde(default)]
        lat: Option<f64>,
        #[serde(default)]
        lon: Option<f64>,
        #[serde(default)]
        tags: HashMap<String, String>,
    }
    let answer: Answer = serde_json::from_slice(json).context("parsing the Overpass answer")?;
    Ok(answer
        .elements
        .into_iter()
        .filter_map(|n| {
            let rank = match n.tags.get("place")?.as_str() {
                "city" => 4,
                "town" => 3,
                "village" => 2,
                "hamlet" => 1,
                _ => return None,
            };
            Some(Place {
                pos: LatLon::new(n.lat?, n.lon?),
                name: n.tags.get("name")?.trim().to_string(),
                rank,
            })
        })
        .filter(|p| !p.name.is_empty())
        .collect())
}

/// Buildings within `margin_m` of the route (outer ways only; multipolygon relations are left out).
pub fn fetch_buildings(client: &Client, route: &[LatLon], margin_m: f64) -> Result<Vec<Building>> {
    let body = client.post_form(
        "overpass",
        OVERPASS_URLS,
        &[("data", &buildings_query(route, margin_m))],
        reject,
    )?;
    let data = parse(&body)?;
    Ok(data
        .ways
        .iter()
        .filter(|w| w.nodes.len() >= 4 && w.nodes.first() == w.nodes.last())
        .filter_map(|w| {
            let floors = building_floors(&w.tags)?;
            let outline = w.nodes[..w.nodes.len() - 1].iter().map(|n| data.nodes[n]).collect();
            Some(Building { outline, floors })
        })
        .collect())
}

#[cfg(test)]
mod tests {

    #[test]
    fn places_keep_their_rank_and_need_a_name() {
        let json = br#"{"elements":[
            {"type":"node","lat":28.4,"lon":-16.4,"tags":{"place":"town","name":"Arafo"}},
            {"type":"node","lat":28.3,"lon":-16.3,"tags":{"place":"hamlet","name":"Las Cuevecitas"}},
            {"type":"node","lat":28.3,"lon":-16.3,"tags":{"place":"city","name":"Santa Cruz"}},
            {"type":"node","lat":28.3,"lon":-16.3,"tags":{"place":"village"}}]}"#;
        let p = parse_places(json).unwrap();
        assert_eq!(p.len(), 3);
        assert_eq!((p[0].name.as_str(), p[0].rank), ("Arafo", 3));
        assert_eq!(p[1].rank, 1);
        assert_eq!(p[2].rank, 4);
    }

    use super::*;

    #[test]
    fn barriers_are_told_apart_by_their_tags() {
        let tags = |kv: &[(&str, &str)]| kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        assert_eq!(
            barrier_kind(&tags(&[("barrier", "retaining_wall")])),
            Some(BarrierKind::Wall)
        );
        assert_eq!(
            barrier_kind(&tags(&[("barrier", "jersey_barrier")])),
            Some(BarrierKind::Rail)
        );
        assert_eq!(
            barrier_kind(&tags(&[("barrier", "fence")])),
            Some(BarrierKind::WireFence)
        );
        assert_eq!(
            barrier_kind(&tags(&[("barrier", "fence"), ("fence_type", "chain_link")])),
            Some(BarrierKind::WireFence)
        );
        assert_eq!(
            barrier_kind(&tags(&[("barrier", "fence"), ("fence_type", "split_rail")])),
            Some(BarrierKind::WoodFence)
        );
        assert_eq!(
            barrier_kind(&tags(&[("barrier", "fence"), ("material", "wood")])),
            Some(BarrierKind::WoodFence)
        );
        assert_eq!(barrier_kind(&tags(&[("barrier", "hedge")])), Some(BarrierKind::Hedge));
        assert_eq!(barrier_kind(&tags(&[("barrier", "kerb")])), None);
    }

    #[test]
    fn signs_are_read_with_their_distances() {
        let json = br#"{"elements":[
            {"type":"node","id":1,"lat":28.1,"lon":-16.1,"tags":{"highway":"stop"}},
            {"type":"node","id":2,"lat":28.2,"lon":-16.2,"tags":{"highway":"give_way","direction":"forward"}},
            {"type":"node","id":3,"lat":28.3,"lon":-16.3,"tags":{"highway":"milestone","distance":"12,4"}},
            {"type":"node","id":4,"lat":28.4,"lon":-16.4,"tags":{"highway":"milestone"}},
            {"type":"node","id":5,"lat":28.5,"lon":-16.5,"tags":{"highway":"crossing"}}
        ]}"#;
        let s = parse_signs(json).unwrap();
        assert_eq!(s.len(), 3, "a milestone without a number and other nodes are left out");
        assert_eq!(s[0].kind, SignKind::Stop);
        assert_eq!(s[1].kind, SignKind::GiveWay);
        assert_eq!((s[2].kind, s[2].label.as_deref()), (SignKind::Milestone, Some("12")));
        assert!(signs_query(&[LatLon::new(28.0, -16.0)], 150.0).contains("milestone"));
    }

    #[test]
    fn parses_nodes_and_ways() {
        let json = br#"{"version":0.6,"elements":[
            {"type":"node","id":1,"lat":28.1,"lon":-16.1},
            {"type":"node","id":2,"lat":28.2,"lon":-16.2},
            {"type":"way","id":10,"nodes":[1,2],"tags":{"highway":"tertiary","width":"6"}}]}"#;
        let d = parse(json).unwrap();
        assert_eq!(d.nodes.len(), 2);
        assert_eq!(d.ways[0].tag("width"), Some("6"));
    }

    #[test]
    fn rejects_a_way_with_missing_nodes() {
        let json = br#"{"elements":[{"type":"way","id":10,"nodes":[1,2],"tags":{}}]}"#;
        assert!(parse(json).is_err());
        // So it's retried, not cached.
        assert!(reject(json).unwrap().contains("lacks"), "{:?}", reject(json));
    }

    #[test]
    fn rejects_overpass_error_answers() {
        let html = b"<?xml version=\"1.0\"?>\n<html><body><p><strong>Error</strong>: runtime error: timeout. The server is probably too busy</p></body></html>";
        assert!(reject(html).unwrap().contains("Error"));
        let partial =
            br#"{"elements":[],"remark":"runtime error: Query timed out in \"query\" at line 1 after 61 seconds."}"#;
        assert!(reject(partial).unwrap().contains("timed out"));
        assert!(reject(br#"{"version":0.6,"elements":[]}"#).is_none());
    }

    #[test]
    fn query_names_the_box_and_the_classes() {
        let q = query(BBox {
            south: 1.0,
            west: 2.0,
            north: 3.0,
            east: 4.0,
        });
        assert!(q.contains("(1.000000,2.000000,3.000000,4.000000)"));
        assert!(q.contains("tertiary|tertiary_link"));
    }

    #[test]
    fn floors_from_building_tags() {
        let tags = |kv: &[(&str, &str)]| kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        assert_eq!(building_floors(&tags(&[("building", "yes")])), Some(2));
        assert_eq!(building_floors(&tags(&[("building", "garage")])), Some(1));
        assert_eq!(building_floors(&tags(&[("building", "apartments")])), Some(4));
        assert_eq!(
            building_floors(&tags(&[("building", "house"), ("building:levels", "3")])),
            Some(3)
        );
        assert_eq!(
            building_floors(&tags(&[("building", "yes"), ("height", "12.5 m")])),
            Some(4)
        );
        assert_eq!(building_floors(&tags(&[("building", "roof")])), None);
    }

    #[test]
    fn building_query_follows_the_route_sparsely() {
        let route: Vec<LatLon> = (0..=100)
            .map(|k| LatLon::new(38.79 + k as f64 * 0.0001, -9.39))
            .collect();
        let q = buildings_query(&route, 120.0);
        assert!(
            q.starts_with("[out:json][timeout:180];way[\"building\"](around:120,38.790000,-9.390000,"),
            "{q}"
        );
        // ~1.1 km of route: about a dozen points, the last one included.
        let n = q.matches(",-9.390000").count();
        assert!((10..=14).contains(&n), "{n} points");
        assert!(q.contains("38.800000,-9.390000);"), "{q}");
    }
}
