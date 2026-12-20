//! From waypoints to finished tracks: roads, route, elevation, geometry, buildings, trees,
//! cameras, then each requested format. Every front end (the command line, the app) runs this and
//! gets its progress as [`Event`]s.

use anyhow::{Context, Result};
use gt_geo::catastro::{self, CATASTRO_ATTRIBUTION};
use gt_geo::dem::{COPERNICUS_ATTRIBUTION, Dem};
use gt_geo::http::Client;
use gt_geo::landcover::{TREE_COVER, WORLDCOVER_ATTRIBUTION, WorldCover};
use gt_geo::mdt::{self, Elevation, MDT05_ATTRIBUTION, Mdt05};
use gt_geo::ortho::{self, Provider};
use gt_geo::osm::{self, BBox, Way};
use gt_geo::rgealti::{RGEALTI_ATTRIBUTION, RgeAlti};
use gt_geo::route;
use gt_geo::{LatLon, LocalFrame};
use gt_mesh::profile::Structure;
use gt_mesh::{Image, Kind, Mesh, Profile, Surface, road, terrain};
use gt_track::{Meta, Track};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// What part of the build an [`Event`] belongs to, in the order they run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Roads,
    Elevation,
    Route,
    Orthophoto,
    Geometry,
    Buildings,
    Trees,
    Barriers,
    Cameras,
    Ac,
    Problem,
    Gltf,
    Evo,
    Done,
}

impl Stage {
    /// A short lowercase name, as the command line prints it.
    pub fn name(self) -> &'static str {
        match self {
            Stage::Roads => "roads",
            Stage::Elevation => "elevation",
            Stage::Route => "route",
            Stage::Orthophoto => "orthophoto",
            Stage::Geometry => "geometry",
            Stage::Buildings => "buildings",
            Stage::Trees => "trees",
            Stage::Barriers => "barriers",
            Stage::Cameras => "cameras",
            Stage::Ac => "ac",
            Stage::Evo => "evo",
            Stage::Problem => "problem",
            Stage::Gltf => "gltf",
            Stage::Done => "done",
        }
    }
}

/// One line of progress.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub stage: Stage,
    pub text: String,
    /// For stages that fetch in pieces: this piece and how many there are.
    pub step: Option<(usize, usize)>,
}

/// How far apart a stage's points may be.
pub const MAX_SPAN_M: f64 = 50_000.0;

pub struct Options {
    pub waypoints: Vec<LatLon>,
    pub name: Option<String>,
    pub id: Option<String>,
    pub country: String,
    pub city: String,
    pub reach: f64,
    pub out: PathBuf,
    pub cache: PathBuf,
    pub formats: Vec<Format>,
    pub elevation: ElevationSource,
    pub ortho: OrthoSource,
    /// Metres per orthophoto pixel.
    pub ortho_res: f64,
    pub trees: bool,
    /// Guardrails where the ground drops beside the road, and walls and barriers from the map.
    pub barriers: bool,
    /// The first metres of every road meeting the stage.
    pub side_roads: bool,
    /// The ground beyond `reach`, coarse and seen only, out to [`terrain::FAR_M`], so the world
    /// doesn't end at the modelled ground's edge.
    pub far_ground: bool,
    pub tree_spacing: f64,
    pub tree_reach: f64,
    pub buildings: bool,
    pub building_reach: f64,
    pub directions: gt_track::Directions,
    /// The AI follows a racing line (true) or the centreline.
    pub racing_line: bool,
    /// Set from elsewhere to stop the build at its next step, with [`CANCELLED`].
    pub cancel: Option<Arc<AtomicBool>>,
    /// With the EVO format: also copy the package into EVO's mods folder and list it in the menus.
    pub install_evo: bool,
    /// Also write a light model for a quick look, `<id>.preview` in `out` ([`preview_path`]).
    pub preview: bool,
}

/// Where a build with `preview` set writes the track's light model.
pub fn preview_path(out: &std::path::Path, id: &str) -> PathBuf {
    out.join(format!("{id}.preview"))
}

/// The error a cancelled build stops with.
pub const CANCELLED: &str = "cancelled";

impl Options {
    fn cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed))
    }
}

/// Trees are drawn out to this distance from the camera.
const TREE_VIEW_M: f32 = 1200.0;
/// Trees this close to the road's edge get a solid trunk.
const TREE_COLLIDE_M: f64 = 20.0;
/// Canopy height when it can't be measured (outside Spain, or a sample that makes no sense).
const DEFAULT_CANOPY_M: f64 = 12.0;

/// Whether (e, n) lies inside a ring (even-odd rule).
fn inside(ring: &[(f64, f64)], e: f64, n: f64) -> bool {
    let mut c = false;
    for k in 0..ring.len() {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        if (a.1 > n) != (b.1 > n) && e < a.0 + (n - a.1) * (b.0 - a.0) / (b.1 - a.1) {
            c = !c;
        }
    }
    c
}

/// Whether terrain tiles get an orthophoto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "clap", derive(clap::ValueEnum))]
pub enum OrthoSource {
    /// The country's own when the whole route is in Spain (PNOA), France (BD ORTHO) or Portugal
    /// (DGT), else the generic ground texture.
    Auto,
    /// The generic ground texture everywhere.
    None,
}

/// Fetches an orthophoto for each terrain tile and maps it onto the tile: the image covers the
/// tile's latitude-longitude box and each vertex's UV comes from its own coordinates, so the
/// photo lies where it was taken. Returns the images, indexed by `Mesh::image`.
/// An image's mean colour at these UVs.
fn mean_colour(img: &Image, uvs: &[[f32; 2]]) -> [u8; 3] {
    let mut sum = [0u64; 3];
    for uv in uvs {
        let x = ((uv[0].clamp(0.0, 1.0) * (img.width - 1) as f32) as usize).min(img.width as usize - 1);
        let y = ((uv[1].clamp(0.0, 1.0) * (img.height - 1) as f32) as usize).min(img.height as usize - 1);
        let k = (y * img.width as usize + x) * 4;
        for c in 0..3 {
            sum[c] += img.rgba[k + c] as u64;
        }
    }
    let n = uvs.len().max(1) as u64;
    sum.map(|s| (s / n) as u8)
}

/// Metres per photo pixel on the far ground.
const FAR_PHOTO_RES: f64 = 4.0;

fn drape_orthophotos(
    client: &Client,
    provider: Provider,
    frame: &LocalFrame,
    tiles: &mut [Mesh],
    res_m: f64,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(Event),
) -> Result<Vec<Image>> {
    #[allow(unused_macros)]
    macro_rules! say {
        ($stage:ident, $($arg:tt)+) => {
            progress(Event { stage: Stage::$stage, text: format!($($arg)+), step: None })
        };
    }
    macro_rules! tick {
        ($stage:ident, $k:expr, $n:expr, $($arg:tt)+) => {
            progress(Event { stage: Stage::$stage, text: format!($($arg)+), step: Some(($k, $n)) })
        };
    }
    let mut images = Vec::new();
    let n = tiles.iter().filter(|m| m.kind == Kind::Terrain).count();
    for m in tiles.iter_mut().filter(|m| m.kind == Kind::Terrain) {
        let ll: Vec<LatLon> = m
            .positions
            .iter()
            .map(|p| frame.to_latlon(p[0] as f64, p[1] as f64))
            .collect();
        let area = ortho::Area {
            south: ll.iter().map(|p| p.lat).fold(f64::MAX, f64::min),
            west: ll.iter().map(|p| p.lon).fold(f64::MAX, f64::min),
            north: ll.iter().map(|p| p.lat).fold(f64::MIN, f64::max),
            east: ll.iter().map(|p| p.lon).fold(f64::MIN, f64::max),
        };
        let (e0, n0) = frame.to_en(LatLon::new(area.south, area.west));
        let (e1, n1) = frame.to_en(LatLon::new(area.north, area.east));
        // Powers of two, so every mip level halves cleanly: the nearest one, so a 257 m tile at
        // 0.5 m gets 512 px rather than 1024. Capped at 2048.
        // The far ground is only seen from afar: 4 m a pixel is plenty.
        let res_m = if m.style == 2 { FAR_PHOTO_RES.max(res_m) } else { res_m };
        let px = |metres: f64| {
            let want = (metres / res_m).max(16.0);
            let up = (want.ceil() as u32).next_power_of_two();
            let p = if (up as f64) > want * 1.5 { up / 2 } else { up };
            p.min(2048)
        };
        let (w, h) = (px(e1 - e0), px(n1 - n0));
        let photo = ortho::fetch(client, provider, area, w, h)?;
        m.uvs = ll
            .iter()
            .map(|p| {
                [
                    ((p.lon - area.west) / (area.east - area.west)) as f32,
                    ((area.north - p.lat) / (area.north - area.south)) as f32,
                ]
            })
            .collect();
        m.image = Some(images.len());
        images.push(Image {
            width: photo.width,
            height: photo.height,
            rgba: photo.rgba,
        });
        let k = images.len();
        tick!(Orthophoto, k, n, "{} tile {k}/{n} ({w}x{h} px)", provider.name());
        anyhow::ensure!(!cancelled(), CANCELLED);
    }
    Ok(images)
}

/// Where heights come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "clap", derive(clap::ValueEnum))]
pub enum ElevationSource {
    /// The country's own bare-ground model when the whole route is in Spain (IGN MDT05, 5 m) or
    /// France (IGN RGE ALTI, about 5 m), else Copernicus.
    Auto,
    /// Copernicus GLO-30 (30 m, surface model) everywhere.
    Copernicus,
    /// IGN MDT05 wherever it has data, Copernicus elsewhere.
    Mdt05,
    /// IGN RGE ALTI wherever it has data, Copernicus elsewhere.
    RgeAlti,
}

/// What to write. Each game is an exporter of the same neutral track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "clap", derive(clap::ValueEnum))]
pub enum Format {
    /// Assetto Corsa track folder.
    Ac,
    /// The neutral track: `<id>.glb` (meshes) and `<id>.track.json` (layout, AI path, centreline).
    Gltf,
    /// Assetto Corsa EVO mod package: `<id>.kspkg` and `<id>.groundtruth.json` (needs EVO or its
    /// SDK installed: their schemas are read at run time).
    Evo,
}

const OSM_BUILDINGS_ATTRIBUTION: &str = "Buildings: © OpenStreetMap contributors, ODbL; floors from building:levels or height where mapped, else a default by kind.";

const OSM_ATTRIBUTION: &str = "Roads: © OpenStreetMap contributors, available under the Open Database Licence \
(ODbL), https://www.openstreetmap.org/copyright. The road centreline this track was built from is in \
centreline.geojson, under the ODbL.";

/// Carriageway width in metres from a way's tags: `width`, else `lanes`, else `narrow`, else its class.
pub fn road_width(w: &Way) -> f64 {
    if let Some(v) = w.tag("width").and_then(|s| {
        s.trim()
            .trim_end_matches('m')
            .trim()
            .replace(',', ".")
            .parse::<f64>()
            .ok()
    }) && (2.0..40.0).contains(&v)
    {
        return v.max(3.0);
    }
    if let Some(l) = w
        .tag("lanes")
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|l| (1.0..=8.0).contains(l))
    {
        return (l * 3.2).max(4.0);
    }
    if w.tag("narrow") == Some("yes") {
        return 4.5;
    }
    match w.tag("highway") {
        Some("motorway") => 11.0,
        Some("trunk") => 9.0,
        Some("primary") => 7.5,
        Some("secondary") => 6.5,
        Some("tertiary") => 6.0,
        Some("unclassified") | Some("residential") => 5.5,
        Some("living_street") => 4.5,
        Some("service") => 4.0,
        Some("track") => 3.5,
        Some(h) if h.ends_with("_link") => 5.0,
        _ => 5.5,
    }
}

/// Which sides of a way (left, right, as it is drawn) have a footway: OSM's `sidewalk` (`both`,
/// `left`, `right`, `yes` for both) and `sidewalk:left`, `:right`, `:both`. A footway mapped as a
/// way of its own (`separate`) still runs beside the road.
pub fn road_sidewalks(w: &Way) -> (bool, bool) {
    let yes = |v: Option<&str>| matches!(v, Some("yes" | "separate"));
    let (mut l, mut r) = match w.tag("sidewalk") {
        Some("both" | "yes" | "separate") => (true, true),
        Some("left") => (true, false),
        Some("right") => (false, true),
        _ => (false, false),
    };
    if let Some(b) = w.tag("sidewalk:both") {
        (l, r) = (yes(Some(b)), yes(Some(b)));
    }
    if let Some(v) = w.tag("sidewalk:left") {
        l = yes(Some(v));
    }
    if let Some(v) = w.tag("sidewalk:right") {
        r = yes(Some(v));
    }
    (l, r)
}

/// What carries a way: OSM's `bridge` (any value but `no`) or `tunnel` (any but `no`; a
/// `building_passage` is a tunnel too, short).
pub fn road_structure(w: &Way) -> Structure {
    let set = |k| w.tag(k).is_some_and(|v| v != "no");
    if set("bridge") {
        Structure::Bridge
    } else if set("tunnel") {
        Structure::Tunnel
    } else {
        Structure::Ground
    }
}

/// What a way's tags say about its painted lines: `lane_markings` and `overtaking`.
pub fn road_marks(w: &Way) -> gt_mesh::markings::Marks {
    gt_mesh::markings::Marks {
        painted: match w.tag("lane_markings") {
            Some("no") => Some(false),
            Some("yes") => Some(true),
            _ => None,
        },
        no_overtaking: matches!(w.tag("overtaking"), Some("no")),
    }
}

/// What a way is made of, from OSM's `surface` (the classes mapcreator settled on):
/// sealed, gravel (compacted, unpaved), or dirt (loose). An untagged `highway=track` is unsealed in
/// its own right: dirt at `tracktype=grade4` or `grade5`, gravel otherwise. An untagged main road
/// is sealed; an untagged minor road is `None`, left to its neighbours (`fill_surfaces`).
pub fn road_surface(w: &Way) -> Option<Surface> {
    let surface = w.tag("surface").map(|s| s.to_ascii_lowercase());
    Some(match surface.as_deref() {
        Some("asphalt" | "paved" | "chipseal" | "sealed" | "paving_stones" | "sett" | "metal") => Surface::Asphalt,
        Some(s) if s == "concrete" || s.starts_with("concrete:") => Surface::Asphalt,
        Some("unpaved" | "gravel" | "fine_gravel" | "compacted" | "pebblestone" | "rock" | "grass" | "woodchips") => {
            Surface::Gravel
        }
        Some("dirt" | "earth" | "ground" | "mud" | "sand") => Surface::Dirt,
        _ if w.tag("highway") == Some("track") => match w.tag("tracktype") {
            Some("grade4" | "grade5") => Surface::Dirt,
            _ => Surface::Gravel,
        },
        _ if matches!(
            w.tag("highway"),
            Some("unclassified" | "service" | "residential" | "living_street")
        ) =>
        {
            return None;
        }
        _ => Surface::Asphalt,
    })
}

/// Fills untagged stretches from their neighbours: a stretch between two unsealed ones, or at an
/// end next to an unsealed one, takes that surface (the nearer one before it if they differ); any
/// other untagged stretch is sealed. A minor road left untagged between forest tracks is very
/// likely a forest track too; one between two tarmac roads very likely tarmac.
pub fn fill_surfaces(tagged: &[Option<Surface>]) -> Vec<Surface> {
    let mut out: Vec<Surface> = Vec::with_capacity(tagged.len());
    let mut i = 0;
    while i < tagged.len() {
        if let Some(s) = tagged[i] {
            out.push(s);
            i += 1;
            continue;
        }
        let end = (i..tagged.len()).find(|&k| tagged[k].is_some()).unwrap_or(tagged.len());
        let before = i.checked_sub(1).and_then(|k| tagged[k]);
        let after = tagged.get(end).copied().flatten();
        let fill = match (before, after) {
            (Some(b), Some(a)) if !b.is_sealed() && !a.is_sealed() => b,
            (Some(b), None) if !b.is_sealed() => b,
            (None, Some(a)) if !a.is_sealed() => a,
            _ => Surface::Asphalt,
        };
        out.extend(std::iter::repeat_n(fill, end - i));
        i = end;
    }
    out
}

/// Lowercase ASCII, digits and underscores, accents folded.
/// Whether `id` can name a track folder: 1 to 64 of a-z, 0-9 and _. Anything else could reach
/// outside the output folder (`..`, `/`, an absolute path) when it is joined to it, and the build
/// clears the folder it names before writing.
pub fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !windows_device(id)
}

/// Names Windows keeps for devices: a folder or file called so can't be made (or opens the device).
fn windows_device(id: &str) -> bool {
    matches!(id, "con" | "prn" | "aux" | "nul")
        || ((id.starts_with("com") || id.starts_with("lpt")) && id.len() == 4 && id.as_bytes()[3].is_ascii_digit())
}

pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let c = match c {
            'á' | 'à' | 'ä' | 'â' | 'Á' | 'À' | 'Ä' | 'Â' => 'a',
            'é' | 'è' | 'ë' | 'ê' | 'É' | 'È' | 'Ë' | 'Ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' | 'Í' | 'Ì' | 'Ï' | 'Î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'Ó' | 'Ò' | 'Ö' | 'Ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' | 'Ú' | 'Ù' | 'Ü' | 'Û' => 'u',
            'ñ' | 'Ñ' => 'n',
            'ç' | 'Ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let mut out = out.trim_end_matches('_').to_string();
    // Room for "gt_" and a "_2" the app may add, within valid_id's 64.
    out.truncate(56);
    let out = out.trim_end_matches('_').to_string();
    if out.is_empty() {
        "groundtruth_track".into()
    } else {
        format!("gt_{out}")
    }
}

/// The names of the roads the route runs on, longest share first, without repeats.
fn road_names(data: &osm::RoadData, r: &route::Route) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for &wi in &r.segment_way {
        let w = &data.ways[wi];
        let label = match (w.tag("name"), w.tag("ref")) {
            (Some(n), Some(r)) => Some(format!("{n} ({r})")),
            (Some(n), None) => Some(n.to_string()),
            (None, Some(r)) => Some(r.to_string()),
            (None, None) => None,
        };
        if let Some(n) = label
            && !names.contains(&n)
        {
            names.push(n);
        }
    }
    names
}

fn geojson(r: &route::Route, names: &[String]) -> String {
    let coords: Vec<[f64; 2]> = r.points.iter().map(|p| [p.lon, p.lat]).collect();
    serde_json::to_string_pretty(&serde_json::json!({
        "type": "FeatureCollection",
        "features": [{
            "type": "Feature",
            "properties": { "roads": names, "source": "OpenStreetMap", "license": "ODbL-1.0" },
            "geometry": { "type": "LineString", "coordinates": coords },
        }],
    }))
    .expect("a JSON value always serialises")
}

/// Builds the track `o` describes, reporting each step to `progress`. Returns the AC folder when
/// the AC format was asked for.
pub fn generate(o: &Options, progress: &mut dyn FnMut(Event)) -> Result<Option<PathBuf>> {
    let planned = plan(o, progress)?;
    build(o, planned, progress)
}

/// A route found and measured, before any geometry is made: enough to review the stage (its line,
/// heights, bends and surfaces) and then to build it.
pub struct Plan {
    client: Client,
    /// The roads around the route, for the side roads at its junctions.
    data: osm::RoadData,
    route: route::Route,
    /// The names of the roads it follows, in order.
    pub names: Vec<String>,
    pub frame: LocalFrame,
    elevation: Elevation,
    pub profile: Profile,
    /// The height the track's coordinates are measured from: the start's.
    pub h_ref: f64,
    pub unsealed_m: f64,
    started: Instant,
}

impl Plan {
    /// The route's points, start to finish.
    pub fn points(&self) -> &[LatLon] {
        &self.route.points
    }
}

/// Finds the route through `o.waypoints` and its heights: the part of the build that is quick
/// enough to redo whenever a waypoint moves.
pub fn plan(o: &Options, progress: &mut dyn FnMut(Event)) -> Result<Plan> {
    macro_rules! say {
        ($stage:ident, $($arg:tt)+) => {{
            anyhow::ensure!(!o.cancelled(), CANCELLED);
            progress(Event { stage: Stage::$stage, text: format!($($arg)+), step: None })
        }};
    }
    #[allow(unused_macros)]
    macro_rules! tick {
        ($stage:ident, $k:expr, $n:expr, $($arg:tt)+) => {
            progress(Event { stage: Stage::$stage, text: format!($($arg)+), step: Some(($k, $n)) })
        };
    }
    let t0 = Instant::now();
    let client = Client::new(o.cache.clone())?;

    let span = {
        let f = LocalFrame::new(o.waypoints[0]);
        o.waypoints
            .iter()
            .map(|p| {
                let (e, n) = f.to_en(*p);
                (e * e + n * n).sqrt()
            })
            .fold(0.0, f64::max)
    };
    // Heights and roads are loaded for the whole box: a stage is a few kilometres, not a country.
    anyhow::ensure!(
        span <= MAX_SPAN_M,
        "the points are {:.0} km apart; a stage can span at most {:.0} km",
        span / 1000.0,
        MAX_SPAN_M / 1000.0
    );
    let area = BBox::around(&o.waypoints, (span * 0.3).clamp(1000.0, 5000.0));
    say!(
        Roads,
        "asking Overpass for {:.4},{:.4} - {:.4},{:.4}",
        area.south,
        area.west,
        area.north,
        area.east
    );
    let data = osm::fetch(&client, area)?;
    say!(Roads, "{} ways, {} nodes", data.ways.len(), data.nodes.len());
    let r = route::plan(&data, &o.waypoints, 100.0)?;
    let names = road_names(&data, &r);

    // The local frame's origin is the middle of the route, so coordinates stay small.
    let (mut lat0, mut lat1, mut lon0, mut lon1) = (90.0f64, -90.0f64, 180.0f64, -180.0f64);
    for p in &r.points {
        lat0 = lat0.min(p.lat);
        lat1 = lat1.max(p.lat);
        lon0 = lon0.min(p.lon);
        lon1 = lon1.max(p.lon);
    }
    let frame = LocalFrame::new(LatLon::new((lat0 + lat1) / 2.0, (lon0 + lon1) / 2.0));
    let pts: Vec<(f64, f64)> = r.points.iter().map(|p| frame.to_en(*p)).collect();
    let widths: Vec<f64> = r.segment_way.iter().map(|&wi| road_width(&data.ways[wi])).collect();

    // The ground is modelled out to `reach`, plus room for the terrain's ramps and smoothing.
    let margin = o.reach + 200.0;
    let use_mdt = match o.elevation {
        ElevationSource::Copernicus | ElevationSource::RgeAlti => false,
        ElevationSource::Mdt05 => true,
        ElevationSource::Auto => r.points.iter().all(|p| mdt::in_spain(*p)),
    };
    let use_rge = match o.elevation {
        ElevationSource::Copernicus | ElevationSource::Mdt05 => false,
        ElevationSource::RgeAlti => true,
        ElevationSource::Auto => r.points.iter().all(|p| gt_geo::rgealti::in_france(*p)),
    };
    say!(Elevation, "loading Copernicus GLO-30");
    // The far ground needs heights much further out: Copernicus has them everywhere.
    let far_margin = if o.far_ground {
        margin.max(terrain::FAR_M + 100.0)
    } else {
        margin
    };
    let copernicus = Dem::load(&client, BBox::around(&r.points, far_margin))?;
    let mdt05 = if use_mdt {
        let tiles = mdt::tiles_along(&r.points, margin);
        let m = Mdt05::load(&client, &tiles, |k, n| tick!(Elevation, k, n, "IGN MDT05 tile {k}/{n}"))?;
        say!(
            Elevation,
            "MDT05 5 m from {} tiles, Copernicus where it has no data",
            m.len()
        );
        (!m.is_empty()).then_some(m)
    } else {
        None
    };
    let rgealti = if use_rge {
        let tiles = mdt::tiles_along(&r.points, margin);
        let g = RgeAlti::load(&client, &tiles, |k, n| {
            tick!(Elevation, k, n, "IGN RGE ALTI tile {k}/{n}")
        })?;
        say!(
            Elevation,
            "RGE ALTI 5 m from {} tiles, Copernicus where it has no data",
            g.len()
        );
        (!g.is_empty()).then_some(g)
    } else {
        None
    };
    let elevation = Elevation {
        mdt05,
        rgealti,
        copernicus,
    };
    let height = |e: f64, n: f64| elevation.height(frame.to_latlon(e, n));
    let mut p = Profile::build(&pts, &widths, height);
    let tagged: Vec<Option<Surface>> = r.segment_way.iter().map(|&wi| road_surface(&data.ways[wi])).collect();
    let surfaces = fill_surfaces(&tagged);
    p.set_surfaces(&surfaces);
    let structures: Vec<_> = r.segment_way.iter().map(|&wi| road_structure(&data.ways[wi])).collect();
    p.level_structures(&structures, height);
    let runs = p.structure_runs();
    let count = |k| runs.iter().filter(|r| r.2 == k).count();
    let (bridges, tunnels) = (count(Structure::Bridge), count(Structure::Tunnel));
    if bridges + tunnels > 0 {
        say!(Route, "{bridges} bridges and {tunnels} tunnels, laid level across");
    }
    let unsealed_m: f64 = p
        .surface_runs()
        .iter()
        .filter(|r| !r.2.is_sealed())
        .map(|r| r.1 - r.0)
        .sum();
    if unsealed_m > 0.0 {
        say!(Route, "{:.2} km unsealed (gravel or dirt)", unsealed_m / 1000.0);
    }
    let h_ref = p.height[0];
    say!(
        Route,
        "{:.2} km on {}",
        p.length() / 1000.0,
        if names.is_empty() {
            "unnamed roads".into()
        } else {
            names.join(", ")
        }
    );

    // A bend tighter than the road's half width plus its verge folds the inside of the ribbon over
    // itself. Real roads rarely have one; a route that doubles back on itself does.
    let folds: Vec<f64> = (0..p.len())
        .filter(|&i| p.curvature[i].abs() * (p.width[i] / 2.0 + road::VERGE) > 1.0)
        .map(|i| p.s[i])
        .collect();
    if let (Some(a), Some(b)) = (folds.first(), folds.last()) {
        say!(
            Route,
            "warning: {} m of bends too tight to draw cleanly, between {a:.0} m and {b:.0} m",
            folds.len()
        );
    }
    let tightest = p
        .curvature
        .iter()
        .map(|k| 1.0 / k.abs().max(1e-6))
        .fold(f64::MAX, f64::min);
    say!(Route, "tightest bend radius {tightest:.0} m");
    // Said now, not after every download: the track itself refuses shorter ones.
    anyhow::ensure!(
        p.length() >= gt_track::layout::MIN_LENGTH_M,
        "the route is {:.0} m long; a track needs at least {:.0} m",
        p.length(),
        gt_track::layout::MIN_LENGTH_M
    );
    Ok(Plan {
        client,
        data,
        route: r,
        names,
        frame,
        elevation,
        profile: p,
        h_ref,
        unsealed_m,
        started: t0,
    })
}

/// Makes the geometry for a planned route and writes each format `o` asks for.
pub fn build(o: &Options, plan: Plan, progress: &mut dyn FnMut(Event)) -> Result<Option<PathBuf>> {
    macro_rules! say {
        ($stage:ident, $($arg:tt)+) => {{
            anyhow::ensure!(!o.cancelled(), CANCELLED);
            progress(Event { stage: Stage::$stage, text: format!($($arg)+), step: None })
        }};
    }
    macro_rules! tick {
        ($stage:ident, $k:expr, $n:expr, $($arg:tt)+) => {
            progress(Event { stage: Stage::$stage, text: format!($($arg)+), step: Some(($k, $n)) })
        };
    }
    let Plan {
        client,
        data,
        route: r,
        names,
        frame,
        elevation,
        profile: p,
        h_ref,
        unsealed_m,
        started: t0,
    } = plan;
    let height = |e: f64, n: f64| elevation.height(frame.to_latlon(e, n));

    let mut meshes = road::road_meshes(&p, h_ref);
    meshes.extend(road::end_walls(&p, h_ref));
    meshes.extend(gt_mesh::bridges::bridge_meshes(&p, h_ref, height));
    {
        let idx = terrain::StationIndex::new(&p);
        meshes.extend(gt_mesh::bridges::tunnel_meshes(&p, h_ref, height, |e, n| {
            terrain::ground_height(&p, &idx, e, n, height(e, n))
        }));
    }
    let mut ground = terrain::terrain_meshes(&p, o.reach, h_ref, height);
    if o.far_ground {
        let far = terrain::far_terrain(&p, o.reach, terrain::FAR_M, h_ref, height);
        say!(
            Geometry,
            "far ground: {} tiles out to {:.0} km",
            far.len(),
            terrain::FAR_M / 1000.0
        );
        ground.extend(far);
    }
    let provider = match o.ortho {
        OrthoSource::None => None,
        OrthoSource::Auto => Provider::for_route(&r.points),
    };
    let images = if let Some(provider) = provider {
        drape_orthophotos(
            &client,
            provider,
            &frame,
            &mut ground,
            o.ortho_res,
            &|| o.cancelled(),
            progress,
        )?
    } else {
        Vec::new()
    };
    // Banks too steep for a photo taken from above get the ground's own look instead: the road's
    // own banks past 35 degrees, natural slopes only past 60.
    if !images.is_empty() {
        let idx = terrain::StationIndex::new(&p);
        let max = |e: f64, n: f64| terrain::photo_max_slope(&p, &idx, e, n);
        let steep: Vec<Mesh> = ground
            .iter_mut()
            .filter_map(|m| {
                let img = &images[m.image?];
                let mut s = terrain::split_steep(m, max)?;
                // The photo's colours there, stretched or not, are still the bank's.
                s.tint = Some(mean_colour(img, &s.uvs));
                Some(s)
            })
            .collect();
        ground.extend(steep);
    }
    // Later images (the sign atlas) aren't photos.
    let photos = images.len();
    let tri: usize = ground.iter().map(|m| m.triangles.len()).sum();
    say!(
        Geometry,
        "{} road and verge meshes, {} terrain meshes ({tri} triangles)",
        meshes.len(),
        ground.len()
    );
    meshes.extend(ground);

    // The roads meeting the stage, their first metres (not driveways or car parks).
    let (side, side_ways) = if o.side_roads {
        // The ways offered, by their index in the map data (a side road's `source` indexes this).
        let kept: Vec<usize> = (0..data.ways.len())
            .filter(|&i| {
                !matches!(
                    data.ways[i].tag("service"),
                    Some("driveway" | "parking_aisle" | "drive-through")
                )
            })
            .collect();
        let ways: Vec<gt_mesh::side_roads::RoadLine> = kept
            .iter()
            .map(|&i| &data.ways[i])
            .map(|w| {
                let line = w
                    .nodes
                    .iter()
                    .filter_map(|id| data.nodes.get(id))
                    .map(|q| frame.to_en(*q))
                    .collect();
                (
                    line,
                    road_width(w),
                    road_surface(w).unwrap_or(gt_mesh::Surface::Asphalt),
                )
            })
            .collect();
        let side = gt_mesh::side_roads::find(&p, &ways);
        let idx = terrain::StationIndex::new(&p);
        let sm = gt_mesh::side_roads::meshes(&p, &side, h_ref, |e, n| {
            terrain::ground_height(&p, &idx, e, n, height(e, n))
        });
        say!(Geometry, "{} side roads at the junctions", sm.len());
        meshes.extend(sm);
        (side, kept)
    } else {
        (Vec::new(), Vec::new())
    };

    // The road's painted lines, the edge line broken where a side road joins.
    let marks: Vec<_> = r.segment_way.iter().map(|&wi| road_marks(&data.ways[wi])).collect();
    let lines =
        gt_mesh::markings::marking_meshes(&p, h_ref, &marks, |e, n| gt_mesh::side_roads::on_any(&side, e, n, 0.5));
    say!(Geometry, "road lines: {} stretches painted", lines.len());
    meshes.extend(lines);

    // Footways with kerbs where the map has them, turned to the stage's direction.
    let walk_tags: Vec<(bool, bool)> = r
        .segment_way
        .iter()
        .zip(&r.segment_forward)
        .map(|(&wi, &fwd)| {
            let (l, rt) = road_sidewalks(&data.ways[wi]);
            if fwd { (l, rt) } else { (rt, l) }
        })
        .collect();
    let walks = gt_mesh::sidewalks::stations(&p, &walk_tags, |e, n| gt_mesh::side_roads::on_any(&side, e, n, 0.5));
    let footways = gt_mesh::sidewalks::sidewalk_meshes(&p, h_ref, &walks);
    if !footways.is_empty() {
        say!(Geometry, "{} footways with kerbs", footways.len());
    }
    meshes.extend(footways);

    // Where cameras mustn't stand: building footprints, and trunks.
    let mut obstacles: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut trunks: Vec<(f64, f64)> = Vec::new();
    let mut building_count = 0;
    let mut building_source = None;
    if o.buildings {
        let reach = o.building_reach.min(o.reach - 10.0);
        // The Catastro in Spain (real floor counts); OSM elsewhere.
        let outlines: Vec<(Vec<LatLon>, u32)> = if r.points.iter().all(|p| mdt::in_spain(*p)) {
            building_source = Some(CATASTRO_ATTRIBUTION);
            catastro::load(&client, &r.points, reach, |k, n| {
                tick!(Buildings, k, n, "Catastro tile {k}/{n}")
            })?
            .into_iter()
            .map(|part| (part.outline, part.floors))
            .collect()
        } else {
            say!(Buildings, "asking Overpass for OSM buildings");
            building_source = Some(OSM_BUILDINGS_ATTRIBUTION);
            osm::fetch_buildings(&client, &r.points, reach)?
                .into_iter()
                .map(|b| (b.outline, b.floors))
                .collect()
        };
        let footprints: Vec<gt_mesh::buildings::Footprint> = outlines
            .iter()
            .map(|(outline, floors)| gt_mesh::buildings::Footprint {
                ring: outline.iter().map(|q| frame.to_en(*q)).collect(),
                floors: (*floors).min(30),
            })
            .collect();
        let (kept, on_road) = gt_mesh::buildings::keep_off_road(&p, footprints, reach, 1.0);
        // And off the side roads.
        let before = kept.len();
        let kept: Vec<_> = kept
            .into_iter()
            .filter(|f| !gt_mesh::side_roads::crosses(&side, &f.ring))
            .collect();
        let on_road = on_road + (before - kept.len());
        building_count = kept.len();
        obstacles.extend(kept.iter().map(|f| f.ring.clone()));
        let idx = terrain::StationIndex::new(&p);
        let bm = gt_mesh::buildings::building_meshes(&kept, h_ref, |e, n| {
            terrain::ground_height(&p, &idx, e, n, height(e, n))
        });
        say!(
            Buildings,
            "{building_count} parts within {reach:.0} m in {} meshes ({on_road} left out for touching the road)",
            bm.len()
        );
        meshes.extend(bm);
    }

    let mut props = Vec::new();
    let mut tree_count = 0;
    if o.trees {
        say!(Trees, "reading ESA WorldCover");
        let mut wc = WorldCover::new(&client);
        let mut failure = None;
        let idx = terrain::StationIndex::new(&p);
        let spec = gt_mesh::trees::Spec {
            spacing: o.tree_spacing,
            reach: o.tree_reach.min(o.reach - 10.0),
            clearance: 1.5,
        };
        let trees = gt_mesh::trees::place(
            &p,
            spec,
            |e, n| match wc.class(frame.to_latlon(e, n)) {
                // Not inside a building: WorldCover's 10 m cells mix trees and roofs.
                Ok(_) if obstacles.iter().any(|ring| inside(ring, e, n)) => false,
                Ok(_) if gt_mesh::side_roads::on_any(&side, e, n, 1.5) => false,
                Ok(c) => c == Some(TREE_COVER),
                Err(err) => {
                    failure.get_or_insert(err);
                    false
                }
            },
            |e, n| {
                // Where there's a bare-ground model, the canopy is the surface model (Copernicus)
                // minus it.
                let ll = frame.to_latlon(e, n);
                elevation
                    .ground(ll)
                    .map(|ground| elevation.copernicus.sample(ll) - ground)
                    .filter(|h| (4.0..40.0).contains(h))
                    .map(|h| h.clamp(6.0, 30.0))
                    .unwrap_or(DEFAULT_CANOPY_M)
            },
            |e, n| terrain::ground_height(&p, &idx, e, n, height(e, n)),
        );
        if let Some(err) = failure {
            return Err(err.context("reading WorldCover"));
        }
        tree_count = trees.len();
        props.extend(gt_mesh::props::trees(&trees, h_ref));
        trunks.extend(trees.iter().map(|t| (t.east, t.north)));
        let tree_meshes = gt_mesh::trees::tree_meshes(&trees, h_ref, TREE_VIEW_M);
        let colliders = gt_mesh::trees::trunk_colliders(&p, &trees, h_ref, TREE_COLLIDE_M);
        say!(Trees, "{tree_count} in {} meshes", tree_meshes.len());
        meshes.extend(tree_meshes);
        meshes.extend(colliders);
    }

    // Signs from the map (here) and bend warnings (once the ways of driving it are known).
    let mut signs: Vec<gt_mesh::signs::Sign> = Vec::new();
    if o.barriers {
        // Clear of every gate either layout has: 50 m in from each end and at each finish.
        let (len, run) = (p.length(), gt_track::layout::runoff(p.length()));
        let start = gt_track::layout::START_GATE_M;
        // And clear of the junctions, so no rail runs across a side road.
        let mut gates = vec![start, len - run, len - start, run];
        gates.extend(gt_mesh::side_roads::junctions(&p, &side));
        let rails = gt_mesh::barriers::guardrails(&p, h_ref, height, &gates);
        props.extend(gt_mesh::barriers::guardrail_props(&p, h_ref, height, &gates));
        let reach = o.building_reach.min(o.reach - 10.0);
        say!(Barriers, "asking Overpass for walls and barriers");
        let found = osm::fetch_barriers(&client, &r.points, reach)?;
        let lines: Vec<gt_mesh::barriers::MapBarrier> = found
            .iter()
            .map(|b| gt_mesh::barriers::MapBarrier {
                line: b.line.iter().map(|q| frame.to_en(*q)).collect(),
                kind: match b.kind {
                    osm::BarrierKind::Wall => gt_mesh::barriers::MapKind::Wall,
                    osm::BarrierKind::Rail => gt_mesh::barriers::MapKind::Rail,
                    osm::BarrierKind::WireFence => gt_mesh::barriers::MapKind::WireFence,
                    osm::BarrierKind::WoodFence => gt_mesh::barriers::MapKind::WoodFence,
                    osm::BarrierKind::Hedge => gt_mesh::barriers::MapKind::Hedge,
                },
            })
            .collect();
        let idx = terrain::StationIndex::new(&p);
        let walls = gt_mesh::barriers::map_barriers(
            &p,
            &lines,
            h_ref,
            |e, n| terrain::ground_height(&p, &idx, e, n, height(e, n)),
            reach,
        );
        props.extend(gt_mesh::barriers::map_barrier_props(
            &p,
            &lines,
            h_ref,
            |e, n| terrain::ground_height(&p, &idx, e, n, height(e, n)),
            reach,
        ));
        let of = |k: osm::BarrierKind| found.iter().filter(|b| b.kind == k).count();
        say!(
            Barriers,
            "{} guardrails; from the map {} walls, {} fences, {} hedges and {} road barriers, in {} meshes",
            rails.len(),
            of(osm::BarrierKind::Wall),
            of(osm::BarrierKind::WireFence) + of(osm::BarrierKind::WoodFence),
            of(osm::BarrierKind::Hedge),
            of(osm::BarrierKind::Rail),
            walls.len()
        );
        meshes.extend(rails);
        meshes.extend(walls);

        // Signs: stops and give-ways on the side roads, milestones beside the stage.
        say!(Barriers, "asking Overpass for signs");
        let nodes: Vec<(gt_mesh::signs::SignKind, f64, f64, String)> = osm::fetch_signs(&client, &r.points, reach)?
            .into_iter()
            .map(|s| {
                let (e, n) = frame.to_en(s.pos);
                let kind = match s.kind {
                    osm::SignKind::Stop => gt_mesh::signs::SignKind::Stop,
                    osm::SignKind::GiveWay => gt_mesh::signs::SignKind::GiveWay,
                    osm::SignKind::Milestone => gt_mesh::signs::SignKind::Milestone,
                };
                (kind, e, n, s.label.unwrap_or_default())
            })
            .collect();
        signs = gt_mesh::signs::place(&p, &side, &nodes, h_ref, |e, n| {
            terrain::ground_height(&p, &idx, e, n, height(e, n))
        });

        // Direction signs before the junctions of real roads (not tracks, lanes or streets),
        // naming where they go: their mapped destination, else the place they head for.
        let places = match osm::fetch_places(&client, osm::BBox::around(&r.points, 15_000.0)) {
            Ok(found) => found,
            Err(e) => {
                say!(Barriers, "no place names for direction signs: {e:#}");
                Vec::new()
            }
        };
        let places: Vec<gt_mesh::signs::NamedPlace> = places
            .into_iter()
            .map(|pl| {
                let (e, n) = frame.to_en(pl.pos);
                (e, n, pl.name, pl.rank)
            })
            .collect();
        let names: Vec<Option<String>> = side
            .iter()
            .map(|road| {
                let way = &data.ways[side_ways[road.source]];
                let signed = matches!(
                    way.tag("highway"),
                    Some("primary" | "secondary" | "tertiary" | "unclassified" | "trunk")
                );
                let tag = way.tag("destination");
                signed
                    .then(|| gt_mesh::signs::destination(road, tag, &places))
                    .flatten()
            })
            .collect();
        signs.extend(gt_mesh::signs::directions(&p, &side, &names, h_ref, |e, n| {
            terrain::ground_height(&p, &idx, e, n, height(e, n))
        }));

        let count = |k| signs.iter().filter(|s| s.kind == k).count();
        say!(
            Barriers,
            "{} direction signs from {} places nearby",
            count(gt_mesh::signs::SignKind::DirectionLeft) + count(gt_mesh::signs::SignKind::DirectionRight),
            places.len()
        );
        say!(
            Barriers,
            "{} signs: {} stops, {} give-ways, {} milestones (of {} mapped nearby)",
            signs.len(),
            count(gt_mesh::signs::SignKind::Stop),
            count(gt_mesh::signs::SignKind::GiveWay),
            count(gt_mesh::signs::SignKind::Milestone),
            nodes.len()
        );
    }

    // Stop and give-way lines across the side roads that would have them: sealed roads wide
    // enough for paint, of a class that meets a road with priority. A stop where the map has a
    // stop sign, give way elsewhere.
    let junction_lines: Vec<_> = side
        .iter()
        .map(|r| {
            let w = &data.ways[side_ways[r.source]];
            let class = matches!(
                w.tag("highway"),
                Some("trunk" | "primary" | "secondary" | "tertiary" | "unclassified" | "residential")
            ) || w.tag("highway").is_some_and(|h| h.ends_with("_link"));
            let painted = match road_marks(w).painted {
                Some(p) => p,
                None => class && r.surface.is_sealed() && r.width >= gt_mesh::markings::MIN_PAINTED_WIDTH_M,
            };
            painted.then(|| {
                let stop = signs.iter().any(|s| {
                    s.kind == gt_mesh::signs::SignKind::Stop
                        && (s.pos[0] - r.line[0].0).hypot(s.pos[1] - r.line[0].1) < 30.0
                });
                if stop {
                    gt_mesh::markings::Junction::Stop
                } else {
                    gt_mesh::markings::Junction::GiveWay
                }
            })
        })
        .collect();
    let jl = gt_mesh::markings::junction_meshes(&p, &side, &junction_lines, h_ref);
    say!(
        Geometry,
        "{} stop and give-way lines across the side roads",
        junction_lines.iter().flatten().count()
    );
    meshes.extend(jl);

    let name = o
        .name
        .clone()
        .unwrap_or_else(|| names.first().cloned().unwrap_or_else(|| "Real road".into()));
    let id = o.id.clone().unwrap_or_else(|| slug(&name));
    anyhow::ensure!(
        valid_id(&id),
        "the track id {id:?} must be 1 to 64 lowercase letters, digits or underscores"
    );
    let description = format!(
        "{:.1} km of real road{}{}, built by Groundtruth from OpenStreetMap and open elevation data.",
        p.length() / 1000.0,
        if unsealed_m > 0.0 {
            format!(", {:.1} km of it unsealed", unsealed_m / 1000.0)
        } else {
            String::new()
        },
        if names.is_empty() {
            String::new()
        } else {
            format!(" ({})", names.join(", "))
        }
    );
    let wmin = p.width.iter().cloned().fold(f64::MAX, f64::min);
    let wmax = p.width.iter().cloned().fold(0.0, f64::max);
    let attribution = format!(
        "{name}\nBuilt with Groundtruth (GPL-3.0-or-later).\n\n{OSM_ATTRIBUTION}\n\n{}{COPERNICUS_ATTRIBUTION}\n\nThe real road may be open to traffic: this is a simulation, not a guide to driving it.\n",
        [
            (elevation.mdt05.is_some(), MDT05_ATTRIBUTION),
            (elevation.rgealti.is_some(), RGEALTI_ATTRIBUTION),
            (photos > 0, provider.map_or("", |p| p.attribution())),
            (tree_count > 0, WORLDCOVER_ATTRIBUTION),
            (building_count > 0, building_source.unwrap_or_default()),
        ]
        .iter()
        .filter(|(used, _)| *used)
        .map(|(_, text)| format!("{text}\n\n"))
        .collect::<String>()
    );
    let meta = Meta {
        name,
        description,
        country: o.country.clone(),
        city: o.city.clone(),
        lat: frame.origin.lat,
        lon: frame.origin.lon,
        length_m: p.length(),
        width_m: (wmin, wmax),
        roads: names.clone(),
    };
    let centreline = geojson(&r, &names);
    // An existing folder in the other shape (one layout or several) would keep stale files.
    let dir = o.out.join(&id);
    if dir.join(gt_ac::install::MARKER).exists() && !dir.is_symlink() {
        // Only ever a folder directly inside the output folder.
        // Canonical paths where the drive allows (some virtual drives refuse); else as given.
        let inside = match (dir.canonicalize(), o.out.canonicalize()) {
            (Ok(d), Ok(out)) => d.parent() == Some(out.as_path()),
            _ => dir.parent() == Some(o.out.as_path()),
        };
        anyhow::ensure!(
            inside,
            "{} is not inside {}; not clearing it",
            dir.display(),
            o.out.display()
        );
        std::fs::remove_dir_all(&dir).with_context(|| format!("clearing {}", dir.display()))?;
    }
    // Roadside dressing for games with models of their own: marker posts, mirrors at blind
    // junctions, lamps through villages, rocks and shrubs.
    {
        let idx = terrain::StationIndex::new(&p);
        let ground = |e: f64, n: f64| terrain::ground_height(&p, &idx, e, n, height(e, n));
        let rails: Vec<Vec<(f64, f64)>> = if o.barriers {
            [1.0, -1.0]
                .iter()
                .map(|&side| gt_mesh::barriers::drop_runs(&p, height, side))
                .collect()
        } else {
            vec![Vec::new(), Vec::new()]
        };
        let junctions = gt_mesh::side_roads::junctions(&p, &side);
        let posts = gt_mesh::dressing::marker_posts(
            &p,
            h_ref,
            |side, s| {
                let i = p.index_at(s);
                rails[usize::from(side < 0.0)]
                    .iter()
                    .any(|r| s >= r.0 - 4.0 && s <= r.1 + 4.0)
                    || if side > 0.0 { walks[i].0 } else { walks[i].1 }
            },
            &junctions,
        );
        let mirrors = gt_mesh::dressing::mirrors(&p, &side, h_ref, ground);
        let village = gt_mesh::dressing::VILLAGE_M;
        let lamps = gt_mesh::dressing::lamps(
            &p,
            h_ref,
            |e, n| {
                obstacles
                    .iter()
                    .any(|ring| ring.iter().any(|q| (q.0 - e).hypot(q.1 - n) < village))
            },
            |i| walks[i].1,
        );
        let scattered = gt_mesh::dressing::scatter(&p, h_ref, ground, |e, n| {
            height(e, n) > 0.5
                && !gt_mesh::side_roads::on_any(&side, e, n, 2.0)
                && !trunks.iter().any(|&(x, y)| (x - e).hypot(y - n) < 3.0)
                && !obstacles
                    .iter()
                    .any(|ring| inside(ring, e, n) || ring.iter().any(|q| (q.0 - e).hypot(q.1 - n) < 4.0))
        });
        say!(
            Geometry,
            "dressing: {} marker posts, {} mirrors, {} lamps, {} rocks and shrubs",
            posts.len(),
            mirrors.len(),
            lamps.len(),
            scattered.len()
        );
        // For a game without models of its own (AC): posts, rocks and shrubs of ours.
        let own: Vec<_> = posts.iter().chain(&scattered).cloned().collect();
        meshes.extend(gt_mesh::dressing::meshes(&own));
        props.extend(posts);
        props.extend(mirrors);
        props.extend(lamps);
        props.extend(scattered);
    }

    let mut track = Track::new(
        id.clone(),
        meta,
        p,
        h_ref,
        meshes,
        images,
        attribution,
        centreline,
        o.directions,
    )?;
    track.props = props;
    if !o.racing_line {
        for v in &mut track.variants {
            v.ai = gt_track::AiPath::build_with(&v.profile, track.h_ref, false);
        }
    }
    if o.barriers {
        // A warning before every hairpin and very tight bend (grades 1 and 2), each way it's driven.
        let idx = terrain::StationIndex::new(&track.profile);
        let before = signs.len();
        for v in &track.variants {
            let tight: Vec<(f64, bool)> = gt_track::pacenotes::notes(&v.ai)
                .iter()
                .filter(|n| n.grade <= 2)
                .map(|n| (n.start, n.side == gt_track::pacenotes::Side::Left))
                .collect();
            let range = (gt_track::layout::START_GATE_M + 10.0, v.layout.finish_s());
            signs.extend(gt_mesh::signs::bends(
                &v.profile,
                &tight,
                range,
                &side,
                track.h_ref,
                |e, n| terrain::ground_height(&track.profile, &idx, e, n, height(e, n)),
            ));
        }
        say!(Barriers, "{} bend warnings", signs.len() - before);
    }
    if !signs.is_empty() {
        track.meshes.extend(gt_mesh::signs::meshes(&signs, track.images.len()));
        track.images.push(gt_mesh::signs::atlas_for(&signs));
        track.props.extend(signs.iter().filter_map(|s| {
            use gt_mesh::props::PropKind;
            use gt_mesh::signs::SignKind;
            let kind = match s.kind {
                SignKind::Stop => PropKind::Stop,
                SignKind::GiveWay => PropKind::GiveWay,
                SignKind::BendLeft => PropKind::BendLeft,
                SignKind::BendRight => PropKind::BendRight,
                SignKind::Milestone | SignKind::DirectionLeft | SignKind::DirectionRight => return None,
            };
            Some(gt_mesh::props::Prop {
                kind,
                pos: [s.pos[0] as f32, s.pos[1] as f32, s.pos[2] as f32],
                heading: s.face.1.atan2(s.face.0) as f32,
                length: 0.0,
            })
        }));
    }
    let idx = terrain::StationIndex::new(&track.profile);
    let blocked = |e: f64, n: f64| {
        trunks.iter().any(|&(x, y)| (x - e).hypot(y - n) < 3.0)
            || obstacles
                .iter()
                .any(|ring| inside(ring, e, n) || ring.iter().any(|&(x, y)| (x - e).hypot(y - n) < 3.0))
    };
    let ground = |e: f64, n: f64| terrain::ground_height(&track.profile, &idx, e, n, height(e, n));
    let cams: Vec<_> = track
        .variants
        .iter()
        .map(|v| gt_track::cameras::plan(&v.profile, track.h_ref, ground, blocked))
        .collect();
    for (v, c) in track.variants.iter_mut().zip(cams) {
        say!(Cameras, "{} TV cameras ({})", c.len(), v.name);
        v.cameras = c;
    }

    if o.preview {
        let trees: Vec<[f32; 4]> = track
            .props
            .iter()
            .filter(|q| q.kind == gt_mesh::props::PropKind::Tree)
            .map(|q| [q.pos[0], q.pos[1], q.pos[2], q.length])
            .collect();
        let pv = gt_mesh::preview::Preview::build(&track.meshes, &track.images, &trees);
        std::fs::create_dir_all(&o.out)?;
        let path = preview_path(&o.out, &id);
        std::fs::write(&path, pv.encode()).with_context(|| format!("writing {}", path.display()))?;
        say!(Geometry, "preview: {} triangles", pv.triangles.len());
    }

    let mut ac_dir = None;
    for format in &o.formats {
        match format {
            Format::Ac => {
                let written =
                    gt_ac::track::write_track(&dir, &track).with_context(|| format!("writing {}", dir.display()))?;
                say!(
                    Ac,
                    "{} ({:.1} MB of KN5)",
                    dir.display(),
                    written.kn5_bytes as f64 / 1e6
                );
                for (name, line, pits) in &written.variants {
                    say!(Ac, "{name}: {} AI points, {pits} grid spots", line.pos.len());
                }
                let problems = gt_ac::track::validate(&dir, &id)?;
                for pr in &problems {
                    say!(Problem, "{pr}");
                }
                anyhow::ensure!(problems.is_empty(), "the AC track failed validation");
                say!(Ac, "validation ok");
                ac_dir = Some(dir.clone());
            }
            Format::Evo => {
                let game = gt_evo::game::Game::find()
                    .ok_or_else(|| anyhow::anyhow!("Assetto Corsa EVO wasn't found in any Steam library"))?;
                let schemas = gt_evo::schema::Schemas::from_program(&game.schemas)?;
                let pkg = gt_evo::track::Package::build(&track, &schemas, &game.bases(&schemas))?;
                let (kspkg, _) = gt_evo::game::write(&pkg, &o.out)?;
                say!(
                    Evo,
                    "{} ({} files, {:.1} MB)",
                    kspkg.display(),
                    pkg.files.len(),
                    std::fs::metadata(&kspkg)?.len() as f64 / 1e6
                );
                if o.install_evo {
                    let dest = gt_evo::game::install(&kspkg, &game)?;
                    say!(
                        Evo,
                        "installed: the track and its tables added at the end of {} (Steam's file check undoes it)",
                        dest.display()
                    );
                }
            }
            Format::Gltf => {
                std::fs::create_dir_all(&o.out)?;
                let glb = o.out.join(format!("{id}.glb"));
                let json = o.out.join(format!("{id}.track.json"));
                std::fs::write(&glb, gt_track::gltf::glb(&track))
                    .with_context(|| format!("writing {}", glb.display()))?;
                std::fs::write(&json, gt_track::json::track_json(&track))
                    .with_context(|| format!("writing {}", json.display()))?;
                say!(Gltf, "{} and {}", glb.display(), json.display());
            }
        }
    }
    say!(Done, "in {:.1} s", t0.elapsed().as_secs_f64());
    Ok(ac_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn way(tags: &[(&str, &str)]) -> Way {
        Way {
            id: 1,
            nodes: vec![],
            tags: tags
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<HashMap<_, _>>(),
        }
    }

    #[test]
    fn width_from_tags() {
        assert_eq!(road_width(&way(&[("highway", "tertiary"), ("width", "7 m")])), 7.0);
        assert_eq!(road_width(&way(&[("highway", "tertiary"), ("width", "6,5")])), 6.5);
        assert_eq!(road_width(&way(&[("highway", "secondary"), ("lanes", "1")])), 4.0);
        assert_eq!(road_width(&way(&[("highway", "secondary")])), 6.5);
        assert_eq!(road_width(&way(&[("highway", "track"), ("width", "200")])), 3.5);
    }

    #[test]
    fn the_tags_say_whether_a_road_is_painted_and_overtaking_allowed() {
        let m = road_marks(&way(&[("highway", "tertiary"), ("lane_markings", "no")]));
        assert_eq!(m.painted, Some(false));
        assert!(road_marks(&way(&[("overtaking", "no")])).no_overtaking);
        assert_eq!(road_structure(&way(&[("bridge", "viaduct")])), Structure::Bridge);
        assert_eq!(
            road_structure(&way(&[("bridge", "no"), ("tunnel", "yes")])),
            Structure::Tunnel
        );
        assert_eq!(road_structure(&way(&[("layer", "1")])), Structure::Ground);
        assert_eq!(road_sidewalks(&way(&[("sidewalk", "right")])), (false, true));
        assert_eq!(
            road_sidewalks(&way(&[("sidewalk", "both"), ("sidewalk:left", "no")])),
            (false, true)
        );
        assert_eq!(road_sidewalks(&way(&[("sidewalk:both", "separate")])), (true, true));
        assert_eq!(road_sidewalks(&way(&[("sidewalk", "no")])), (false, false));
        assert_eq!(road_marks(&way(&[("highway", "primary")])), Default::default());
    }

    #[test]
    fn surface_from_tags() {
        use Surface::*;
        assert_eq!(road_surface(&way(&[("highway", "tertiary")])), Some(Asphalt));
        assert_eq!(road_surface(&way(&[("highway", "unclassified")])), None);
        assert_eq!(
            road_surface(&way(&[("highway", "tertiary"), ("surface", "concrete:plates")])),
            Some(Asphalt)
        );
        assert_eq!(
            road_surface(&way(&[("highway", "unclassified"), ("surface", "unpaved")])),
            Some(Gravel)
        );
        assert_eq!(road_surface(&way(&[("highway", "track")])), Some(Gravel));
        assert_eq!(
            road_surface(&way(&[("highway", "track"), ("tracktype", "grade5")])),
            Some(Dirt)
        );
        assert_eq!(
            road_surface(&way(&[("highway", "track"), ("surface", "asphalt")])),
            Some(Asphalt)
        );
        assert_eq!(
            road_surface(&way(&[("highway", "service"), ("surface", "Earth")])),
            Some(Dirt)
        );
    }

    #[test]
    fn untagged_stretches_take_their_neighbours() {
        use Surface::*;
        let f = |v: &[Option<Surface>]| fill_surfaces(v);
        // Between gravel and dirt: the one before. Between tarmac and gravel: tarmac.
        assert_eq!(
            f(&[Some(Gravel), None, None, Some(Dirt)]),
            vec![Gravel, Gravel, Gravel, Dirt]
        );
        assert_eq!(f(&[Some(Asphalt), None, Some(Gravel)]), vec![Asphalt, Asphalt, Gravel]);
        // At the ends, next to unsealed: unsealed. Nothing tagged at all: tarmac.
        assert_eq!(f(&[None, Some(Gravel)]), vec![Gravel, Gravel]);
        assert_eq!(f(&[Some(Dirt), None]), vec![Dirt, Dirt]);
        assert_eq!(f(&[None, None]), vec![Asphalt, Asphalt]);
    }

    #[test]
    fn ids_that_could_leave_the_output_folder_are_refused() {
        for bad in ["", ".", "..", "../x", "/home", "a/b", "A", "pista ñ", &"a".repeat(65)] {
            assert!(!valid_id(bad), "{bad:?}");
        }
        assert!(valid_id("gt_cuesta_las_tablas_2"));
        // Windows' device names can't be folders.
        for dev in ["con", "nul", "aux", "prn", "com1", "lpt9"] {
            assert!(!valid_id(dev), "{dev}");
        }
        assert!(valid_id("console") && valid_id("com") && valid_id("com10"));
        // Every slug is a valid id, however long the name.
        assert!(valid_id(&slug(&"Carretera muy larga ".repeat(20))));
    }

    #[test]
    fn slugs_fold_accents() {
        assert_eq!(
            slug("Carretera de La Esperanza (TF-24)"),
            "gt_carretera_de_la_esperanza_tf_24"
        );
        assert_eq!(slug("Subida a Ñuñoa"), "gt_subida_a_nunoa");
        assert_eq!(slug("--"), "groundtruth_track");
    }
}
