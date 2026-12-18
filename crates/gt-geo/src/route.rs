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

struct Edge {
    to: i64,
    cost: f64,
    way: usize,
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
/// One-way tags are ignored: a closed road is driven either way, and a track's reverse layout is
/// planned anyway.
pub fn plan(data: &RoadData, waypoints: &[LatLon], max_snap_m: f64) -> Result<Route> {
    anyhow::ensure!(waypoints.len() >= 2, "a route needs at least two points");
    let frame = LocalFrame::new(waypoints[0]);
    let en = |id: &i64| frame.to_en(data.nodes[id]);
    // Every stretch between two consecutive nodes: (from, to, way, cost per metre).
    let mut segments: Vec<(i64, i64, usize, f64)> = Vec::new();
    for (wi, w) in data.ways.iter().enumerate() {
        let k = class_cost(w.tag("highway"));
        for pair in w.nodes.windows(2) {
            if pair[0] != pair[1] {
                segments.push((pair[0], pair[1], wi, k));
            }
        }
    }
    anyhow::ensure!(!segments.is_empty(), "no drivable roads in the area");

    // Where each waypoint lands: a segment, how far along it (0 to 1), and the point.
    let mut snaps: Vec<(usize, f64, (f64, f64))> = Vec::new();
    for p in waypoints {
        let (e, n) = frame.to_en(*p);
        let (si, t, q, d) = segments
            .iter()
            .enumerate()
            .map(|(si, (a, b, _, _))| {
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
            .min_by(|a, b| a.3.total_cmp(&b.3))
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
        let (a, b, _, _) = segments[si];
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
    let link = |a: i64, b: i64, way: usize, k: f64, graph: &mut HashMap<i64, Vec<Edge>>| {
        let ((ea, na), (eb, nb)) = (at(&a), at(&b));
        let cost = ((ea - eb).powi(2) + (na - nb).powi(2)).sqrt() * k;
        graph.entry(a).or_default().push(Edge { to: b, cost, way });
        graph.entry(b).or_default().push(Edge { to: a, cost, way });
    };
    for (si, &(a, b, way, k)) in segments.iter().enumerate() {
        match splits.get_mut(&si) {
            None => link(a, b, way, k, &mut graph),
            Some(cuts) => {
                cuts.sort_by(|x, y| x.0.total_cmp(&y.0));
                let mut chain = vec![a];
                chain.extend(cuts.iter().map(|c| c.1));
                chain.push(b);
                for pair in chain.windows(2) {
                    link(pair[0], pair[1], way, k, &mut graph);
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
        segment_way: ways,
    })
}

fn shortest(graph: &HashMap<i64, Vec<Edge>>, from: i64, to: i64) -> Option<(Vec<i64>, Vec<usize>)> {
    let mut dist: HashMap<i64, f64> = HashMap::from([(from, 0.0)]);
    let mut prev: HashMap<i64, (i64, usize)> = HashMap::new();
    let mut heap = BinaryHeap::from([Item(0.0, from)]);
    while let Some(Item(d, u)) = heap.pop() {
        if u == to {
            break;
        }
        if d > dist[&u] {
            continue;
        }
        for e in &graph[&u] {
            let nd = d + e.cost;
            if dist.get(&e.to).is_none_or(|&old| nd < old) {
                dist.insert(e.to, nd);
                prev.insert(e.to, (u, e.way));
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

    #[test]
    fn says_when_a_point_is_far_from_any_road() {
        let d = square();
        let err = plan(&d, &[LatLon::new(28.01, -16.0), LatLon::new(28.0, -16.0)], 50.0).unwrap_err();
        assert!(err.to_string().contains("no road within"), "{err}");
    }
}
