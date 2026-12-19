//! The route a track follows: the shortest drive along OSM roads through the given waypoints.

use crate::local::{LatLon, LocalFrame};
use crate::osm::RoadData;
use anyhow::Result;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

/// A route as OSM drew it: its nodes in driving order, and for each segment the way it runs on.
#[derive(Debug, Clone)]
pub struct Route {
    pub points: Vec<LatLon>,
    /// `segment_way[i]` is the index in `RoadData::ways` of the way between `points[i]` and `points[i + 1]`.
    pub segment_way: Vec<usize>,
    /// Whether segment `i` runs the way its way is drawn (OSM's `left` and `right` are the drawn
    /// direction's).
    pub segment_forward: Vec<bool>,
}

/// Small roads cost more, so the route keeps to the road a driver would take when two are about as
/// short; a waypoint is the way to force a particular one.
fn class_cost(highway: Option<&str>) -> f64 {
    match highway {
        Some("track") => 3.0,
        Some("service") => 2.0,
        Some("living_street") | Some("residential") => 1.3,
        _ => 1.0,
    }
}

/// Which ways a stretch is driven, as its way is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dir {
    Both,
    Forward,
    Backward,
}

/// How far apart two roads can be and still count as equally near a waypoint: a dual carriageway's
/// halves.
const CARRIAGEWAY_M: f64 = 20.0;
/// Roads this close to the nearest count as meeting at the same junction.
const JUNCTION_M: f64 = 5.0;
/// How far the other carriageway can be when the nearer one runs the wrong way.
const MEDIAN_M: f64 = 60.0;

/// One-way only where a road is split into one carriageway per direction (motorways, trunk roads
/// and slip roads): there the two directions are separate roads, and ignoring that makes a route
/// hop between them. Elsewhere a closed road is driven either way, one-way street or not.
fn direction(w: &crate::osm::Way) -> Dir {
    let highway = w.tag("highway").unwrap_or("");
    let split = matches!(highway, "motorway" | "trunk") || highway.ends_with("_link");
    if !split {
        return Dir::Both;
    }
    match w.tag("oneway") {
        Some("yes" | "1" | "true") => Dir::Forward,
        Some("-1" | "reverse") => Dir::Backward,
        Some(_) => Dir::Both,
        // Motorways and their slip roads are one-way unless tagged otherwise.
        None if highway == "motorway" || highway == "motorway_link" => Dir::Forward,
        None => Dir::Both,
    }
}

struct Edge {
    to: i64,
    cost: f64,
    way: usize,
    /// Along the way as drawn.
    forward: bool,
}

#[derive(PartialEq)]
struct Item(f64, i64);
impl Eq for Item {}
impl Ord for Item {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.partial_cmp(&self.0).unwrap_or(Ordering::Equal)
    }
}
impl PartialOrd for Item {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// Builds the route through `waypoints` (at least two). Each waypoint snaps to the nearest point of
/// the nearest road, splitting that stretch there; an error says how far the road was when it's more
/// than `max_snap_m`. Snapping to the nearest road node instead would pick a side street's node over
/// a motorway whose nodes are hundreds of metres apart.
///
/// One-way tags count only on dual carriageways (see [`direction`]): elsewhere a closed road is
/// driven either way, and a track's reverse layout is the same road backwards.
pub fn plan(data: &RoadData, waypoints: &[LatLon], max_snap_m: f64) -> Result<Route> {
    // If one-way carriageways leave no way through (an area cut too tight to turn round in, say),
    // a route that ignores them beats none.
    plan_with(data, waypoints, max_snap_m, true)
        .or_else(|e| plan_with(data, waypoints, max_snap_m, false).map_err(|_| e))
}

fn plan_with(data: &RoadData, waypoints: &[LatLon], max_snap_m: f64, one_way: bool) -> Result<Route> {
    anyhow::ensure!(waypoints.len() >= 2, "a route needs at least two points");
    let frame = LocalFrame::new(waypoints[0]);
    let en = |id: &i64| frame.to_en(data.nodes[id]);
    // Every stretch between two consecutive nodes: (from, to, way, cost per metre, direction).
    let mut segments: Vec<(i64, i64, usize, f64, Dir)> = Vec::new();
    for (wi, w) in data.ways.iter().enumerate() {
        let dir = if one_way { direction(w) } else { Dir::Both };
        let k = class_cost(w.tag("highway"));
        for pair in w.nodes.windows(2) {
            if pair[0] != pair[1] {
                segments.push((pair[0], pair[1], wi, k, dir));
            }
        }
    }
    anyhow::ensure!(!segments.is_empty(), "no drivable roads in the area");

    // Where each waypoint lands: a segment, how far along it (0 to 1), and the point.
    let mut snaps: Vec<(usize, f64, (f64, f64))> = Vec::new();
    let pts: Vec<(f64, f64)> = waypoints.iter().map(|p| frame.to_en(*p)).collect();
    for (ki, p) in waypoints.iter().enumerate() {
        let (e, n) = pts[ki];
        // The way the stage runs here: from the point before to the point after.
        let (from, to) = (pts[ki.saturating_sub(1)], pts[(ki + 1).min(pts.len() - 1)]);
        let travel = (to.0 - from.0, to.1 - from.1);
        let candidates: Vec<(usize, f64, (f64, f64), f64)> = segments
            .iter()
            .enumerate()
            .map(|(si, (a, b, _, _, _))| {
                let (ea, na) = en(a);
                let (eb, nb) = en(b);
                let (de, dn) = (eb - ea, nb - na);
                let len2 = de * de + dn * dn;
                let t = if len2 > 0.0 {
                    (((e - ea) * de + (n - na) * dn) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let q = (ea + t * de, na + t * dn);
                (si, t, q, ((e - q.0).powi(2) + (n - q.1).powi(2)).sqrt())
            })
            .collect();
        let nearest = candidates.iter().map(|c| c.3).fold(f64::MAX, f64::min);
        // A dual carriageway's two halves are a few metres apart: of the roads about as near, take
        // one that can be driven the way the stage goes, so the route doesn't start on the
        // opposite carriageway and turn round at the next junction.
        let drivable = |c: &&(usize, f64, (f64, f64), f64)| {
            let (a, b, _, _, dir) = segments[c.0];
            let ((ea, na), (eb, nb)) = (en(&a), en(&b));
            let along = (eb - ea) * travel.0 + (nb - na) * travel.1;
            match dir {
                Dir::Both => true,
                Dir::Forward => along >= 0.0,
                Dir::Backward => along <= 0.0,
            }
        };
        // How well a stretch lines up with the stage here, 0 (across) to 1 (along).
        let aligned = |c: &(usize, f64, (f64, f64), f64)| {
            let (a, b, _, _, _) = segments[c.0];
            let ((ea, na), (eb, nb)) = (en(&a), en(&b));
            let (de, dn) = (eb - ea, nb - na);
            let norm = (de.hypot(dn) * travel.0.hypot(travel.1)).max(1e-9);
            ((de * travel.0 + dn * travel.1) / norm).abs()
        };
        let closest = |within: f64, split_only: bool| {
            let fit: Vec<_> = candidates
                .iter()
                .filter(|c| c.3 <= within)
                .filter(|c| !split_only || segments[c.0].4 != Dir::Both)
                .filter(drivable)
                .collect();
            let best = fit.iter().map(|c| c.3).fold(f64::MAX, f64::min);
            // At a junction several roads are about as near: take the one the stage runs along.
            fit.into_iter()
                .filter(|c| c.3 <= best + JUNCTION_M)
                .max_by(|a, b| aligned(a).total_cmp(&aligned(b)).then(b.3.total_cmp(&a.3)))
        };
        // About as near and drivable; else the other carriageway of a road with a wide median;
        // else simply the nearest.
        let (si, t, q, d) = *closest(nearest + CARRIAGEWAY_M, false)
            .or_else(|| closest(nearest + MEDIAN_M, true))
            .or_else(|| candidates.iter().min_by(|a, b| a.3.total_cmp(&b.3)))
            .expect("segments is not empty");
        anyhow::ensure!(
            d <= max_snap_m,
            "no road within {max_snap_m} m of {:.6},{:.6} (nearest is {d:.0} m away)",
            p.lat,
            p.lon
        );
        snaps.push((si, t, q));
    }

    // Waypoints near a node take the node; the rest become new nodes (negative ids) that split
    // their segment, chained in order when several land on the same one.
    let mut extra: HashMap<i64, LatLon> = HashMap::new();
    let mut snapped = Vec::new();
    let mut splits: HashMap<usize, Vec<(f64, i64)>> = HashMap::new();
    for (k, &(si, t, q)) in snaps.iter().enumerate() {
        let (a, b, _, _, _) = segments[si];
        let (ea, na) = en(&a);
        let (eb, nb) = en(&b);
        let len = ((eb - ea).powi(2) + (nb - na).powi(2)).sqrt();
        let id = if t * len < 1.0 {
            a
        } else if (1.0 - t) * len < 1.0 {
            b
        } else {
            let id = -(k as i64) - 1;
            extra.insert(id, frame.to_latlon(q.0, q.1));
            splits.entry(si).or_default().push((t, id));
            id
        };
        snapped.push(id);
    }
    let at = |id: &i64| -> (f64, f64) { extra.get(id).map(|p| frame.to_en(*p)).unwrap_or_else(|| en(id)) };
    let mut graph: HashMap<i64, Vec<Edge>> = HashMap::new();
    let link = |a: i64, b: i64, way: usize, k: f64, dir: Dir, graph: &mut HashMap<i64, Vec<Edge>>| {
        let ((ea, na), (eb, nb)) = (at(&a), at(&b));
        let cost = ((ea - eb).powi(2) + (na - nb).powi(2)).sqrt() * k;
        if dir != Dir::Backward {
            graph.entry(a).or_default().push(Edge {
                to: b,
                cost,
                way,
                forward: true,
            });
        }
        if dir != Dir::Forward {
            graph.entry(b).or_default().push(Edge {
                to: a,
                cost,
                way,
                forward: false,
            });
        }
    };
    for (si, &(a, b, way, k, dir)) in segments.iter().enumerate() {
        match splits.get_mut(&si) {
            None => link(a, b, way, k, dir, &mut graph),
            Some(cuts) => {
                cuts.sort_by(|x, y| x.0.total_cmp(&y.0));
                let mut chain = vec![a];
                chain.extend(cuts.iter().map(|c| c.1));
                chain.push(b);
                for pair in chain.windows(2) {
                    link(pair[0], pair[1], way, k, dir, &mut graph);
                }
            }
        }
    }

    let mut nodes = vec![snapped[0]];
    let mut ways = Vec::new();
    for pair in snapped.windows(2) {
        if pair[0] == pair[1] {
            continue;
        }
        let (path, path_ways) = shortest(&graph, pair[0], pair[1])
            .ok_or_else(|| anyhow::anyhow!("no road connects the waypoints inside the area"))?;
        nodes.extend_from_slice(&path[1..]);
        ways.extend(path_ways);
    }
    anyhow::ensure!(nodes.len() >= 2, "the waypoints snap to the same point of the road");
    Ok(Route {
        points: nodes
            .iter()
            .map(|n| extra.get(n).copied().unwrap_or_else(|| data.nodes[n]))
            .collect(),
        segment_way: ways.iter().map(|w| w.0).collect(),
        segment_forward: ways.iter().map(|w| w.1).collect(),
    })
}

/// One step of a path: its way, and whether it runs along it as drawn.
type Step = (usize, bool);

/// The cheapest path from `from` to `to`: its nodes and its steps.
fn shortest(graph: &HashMap<i64, Vec<Edge>>, from: i64, to: i64) -> Option<(Vec<i64>, Vec<Step>)> {
    let mut dist: HashMap<i64, f64> = HashMap::from([(from, 0.0)]);
    let mut prev: HashMap<i64, (i64, Step)> = HashMap::new();
    let mut heap = BinaryHeap::from([Item(0.0, from)]);
    while let Some(Item(d, u)) = heap.pop() {
        if u == to {
            break;
        }
        if d > dist[&u] {
            continue;
        }
        // A one-way stretch's far end may lead nowhere.
        for e in graph.get(&u).into_iter().flatten() {
            let nd = d + e.cost;
            if dist.get(&e.to).is_none_or(|&old| nd < old) {
                dist.insert(e.to, nd);
                prev.insert(e.to, (u, (e.way, e.forward)));
                heap.push(Item(nd, e.to));
            }
        }
    }
    if from != to && !prev.contains_key(&to) {
        return None;
    }
    let (mut path, mut ways, mut cur) = (vec![to], Vec::new(), to);
    while cur != from {
        let (p, w) = prev[&cur];
        path.push(p);
        ways.push(w);
        cur = p;
    }
    path.reverse();
    ways.reverse();
    Some((path, ways))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osm::Way;

    fn way(id: i64, nodes: &[i64], highway: &str) -> Way {
        Way {
            id,
            nodes: nodes.to_vec(),
            tags: HashMap::from([("highway".into(), highway.into())]),
        }
    }

    /// A square: 1-2-3 along the north side as a track, 1-4-3 round the south as a road of the same length.
    fn square() -> RoadData {
        let nodes = HashMap::from([
            (1, LatLon::new(28.0, -16.0)),
            (2, LatLon::new(28.001, -16.0)),
            (3, LatLon::new(28.001, -15.999)),
            (4, LatLon::new(28.0, -15.999)),
        ]);
        RoadData {
            nodes,
            ways: vec![way(10, &[1, 2, 3], "track"), way(11, &[1, 4, 3], "tertiary")],
        }
    }

    #[test]
    fn prefers_the_road_to_the_track() {
        let d = square();
        let r = plan(&d, &[LatLon::new(28.0, -16.0), LatLon::new(28.001, -15.999)], 50.0).unwrap();
        assert_eq!(r.points.len(), 3);
        assert_eq!(r.segment_way, vec![1, 1]);
        assert_eq!(r.segment_forward, vec![true, true]);
        // Backwards along the same way.
        let back = plan(&d, &[LatLon::new(28.001, -15.999), LatLon::new(28.0, -16.0)], 50.0).unwrap();
        assert_eq!(back.segment_forward, vec![false, false]);
    }

    #[test]
    fn a_waypoint_forces_the_track() {
        let d = square();
        let pts = [
            LatLon::new(28.0, -16.0),
            LatLon::new(28.001, -16.0),
            LatLon::new(28.001, -15.999),
        ];
        let r = plan(&d, &pts, 50.0).unwrap();
        assert_eq!(r.segment_way, vec![0, 0]);
    }

    /// A motorway with nodes 1 km apart and a side street whose node is closer to the click than
    /// any motorway node, though the motorway itself passes 5 m away.
    #[test]
    fn snaps_to_the_nearest_road_not_the_nearest_node() {
        let nodes = HashMap::from([
            (1, LatLon::new(28.0, -16.0)),
            (2, LatLon::new(28.009, -16.0)),
            (3, LatLon::new(28.0045, -15.9997)),
            (4, LatLon::new(28.0045, -15.995)),
        ]);
        let d = RoadData {
            nodes,
            ways: vec![way(10, &[1, 2], "motorway"), way(11, &[3, 4], "residential")],
        };
        let click = |lat: f64| LatLon::new(lat, -16.00005);
        let r = plan(&d, &[click(0.0045 + 28.0 - 0.002), click(28.0045 + 0.002)], 50.0).unwrap();
        // Straight up the motorway, from just beside one click to just beside the other.
        assert_eq!(r.segment_way, vec![0]);
        assert_eq!(r.points.len(), 2);
        assert!(
            (r.points[0].lon + 16.0).abs() < 1e-9 && (r.points[0].lat - 28.0025).abs() < 1e-6,
            "{:?}",
            r.points[0]
        );
        assert!((r.points[1].lat - 28.0065).abs() < 1e-6, "{:?}", r.points[1]);
    }

    /// A motorway's two carriageways, 15 m apart: the east one runs north, the west one south.
    /// Clicks a little nearer the east one, for a stage heading south, take the west one and stay
    /// on it, instead of going north and turning at the junctions.
    #[test]
    fn a_stage_keeps_to_the_carriageway_that_runs_its_way() {
        let mut nodes = HashMap::new();
        for k in 0..=10 {
            let lat = 28.0 + k as f64 * 0.001;
            nodes.insert(100 + k, LatLon::new(lat, -16.0)); // west, southbound
            nodes.insert(200 + k, LatLon::new(lat, -16.0 + 0.000153)); // east, northbound (15 m)
        }
        let west: Vec<i64> = (0..=10).rev().map(|k| 100 + k).collect();
        let east: Vec<i64> = (0..=10).map(|k| 200 + k).collect();
        // Junctions at both ends joining the carriageways.
        let d = RoadData {
            nodes,
            ways: vec![
                Way {
                    id: 1,
                    nodes: west,
                    tags: HashMap::from([("highway".into(), "motorway".into()), ("oneway".into(), "yes".into())]),
                },
                way(2, &east, "motorway"),
                way(3, &[100, 200], "tertiary"),
                way(4, &[110, 210], "tertiary"),
            ],
        };
        let click = |lat: f64| LatLon::new(lat, -16.0 + 0.0001); // 10 m from west, 5 m from east
        let r = plan(&d, &[click(28.0085), click(28.0015)], 50.0).unwrap();
        assert!(r.segment_way.iter().all(|&w| w == 0), "{:?}", r.segment_way);
        assert!(
            r.points.iter().all(|p| (p.lon + 16.0).abs() < 1e-9),
            "left the west carriageway"
        );
        assert!((r.points[0].lat - 28.0085).abs() < 1e-6 && (r.points.last().unwrap().lat - 28.0015).abs() < 1e-6);
    }

    /// A stage starting at a T-junction starts on the road it runs along, not on the side road
    /// whose end is a little nearer.
    #[test]
    fn at_a_junction_the_road_the_stage_follows_wins() {
        let nodes = HashMap::from([
            (1, LatLon::new(28.0, -16.0)),
            (2, LatLon::new(28.002, -16.0)),
            (3, LatLon::new(28.0, -16.002)),
        ]);
        let d = RoadData {
            nodes,
            // 1-2 runs north; 3-1 comes in from the west and ends at the junction.
            ways: vec![way(10, &[1, 2], "secondary"), way(11, &[3, 1], "residential")],
        };
        // Just west of the junction, nearer the side road's last metres than the main road.
        let r = plan(
            &d,
            &[LatLon::new(28.00001, -16.00002), LatLon::new(28.002, -16.0)],
            50.0,
        )
        .unwrap();
        assert_eq!(r.segment_way, vec![0], "{:?}", r.points);
    }

    /// A one-way slip road that ends nowhere is a dead end, not a crash.
    #[test]
    fn a_one_way_dead_end_is_not_a_crash() {
        let nodes = HashMap::from([
            (1, LatLon::new(28.0, -16.0)),
            (2, LatLon::new(28.001, -16.0)),
            (3, LatLon::new(28.002, -16.0)),
            (4, LatLon::new(28.001, -15.999)),
        ]);
        let d = RoadData {
            nodes,
            ways: vec![way(1, &[1, 2, 3], "tertiary"), way(2, &[2, 4], "motorway_link")],
        };
        let r = plan(&d, &[LatLon::new(28.0, -16.0), LatLon::new(28.002, -16.0)], 50.0).unwrap();
        assert_eq!(r.segment_way, vec![0, 0]);
    }

    #[test]
    fn says_when_a_point_is_far_from_any_road() {
        let d = square();
        let err = plan(&d, &[LatLon::new(28.01, -16.0), LatLon::new(28.0, -16.0)], 50.0).unwrap_err();
        assert!(err.to_string().contains("no road within"), "{err}");
    }
}
