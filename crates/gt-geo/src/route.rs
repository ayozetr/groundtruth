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

/// Builds the route through `waypoints` (at least two). Each waypoint snaps to the nearest road node;
/// an error says how far that was when it's more than `max_snap_m`.
///
/// One-way tags are ignored: a closed road is driven either way, and a track's reverse layout is
/// planned anyway.
pub fn plan(data: &RoadData, waypoints: &[LatLon], max_snap_m: f64) -> Result<Route> {
    anyhow::ensure!(waypoints.len() >= 2, "a route needs at least two points");
    let frame = LocalFrame::new(waypoints[0]);
    let mut graph: HashMap<i64, Vec<Edge>> = HashMap::new();
    for (wi, w) in data.ways.iter().enumerate() {
        let k = class_cost(w.tag("highway"));
        for pair in w.nodes.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (ea, na) = frame.to_en(data.nodes[&a]);
            let (eb, nb) = frame.to_en(data.nodes[&b]);
            let cost = ((ea - eb).powi(2) + (na - nb).powi(2)).sqrt() * k;
            graph.entry(a).or_default().push(Edge { to: b, cost, way: wi });
            graph.entry(b).or_default().push(Edge { to: a, cost, way: wi });
        }
    }
    anyhow::ensure!(!graph.is_empty(), "no drivable roads in the area");

    let snapped: Vec<i64> = waypoints
        .iter()
        .map(|p| {
            let (e, n) = frame.to_en(*p);
            let (id, d) = graph
                .keys()
                .map(|id| {
                    let (e2, n2) = frame.to_en(data.nodes[id]);
                    (*id, ((e - e2).powi(2) + (n - n2).powi(2)).sqrt())
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .expect("graph is not empty");
            anyhow::ensure!(
                d <= max_snap_m,
                "no road within {max_snap_m} m of {:.6},{:.6} (nearest is {d:.0} m away)",
                p.lat,
                p.lon
            );
            Ok(id)
        })
        .collect::<Result<_>>()?;

    let mut nodes = vec![snapped[0]];
    let mut ways = Vec::new();
    for pair in snapped.windows(2) {
        let (path, path_ways) = shortest(&graph, pair[0], pair[1])
            .ok_or_else(|| anyhow::anyhow!("no road connects node {} to node {} inside the area", pair[0], pair[1]))?;
        nodes.extend_from_slice(&path[1..]);
        ways.extend(path_ways);
    }
    anyhow::ensure!(nodes.len() >= 2, "the waypoints snap to the same road node");
    Ok(Route {
        points: nodes.iter().map(|n| data.nodes[n]).collect(),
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

    #[test]
    fn says_when_a_point_is_far_from_any_road() {
        let d = square();
        let err = plan(&d, &[LatLon::new(28.01, -16.0), LatLon::new(28.0, -16.0)], 50.0).unwrap_err();
        assert!(err.to_string().contains("no road within"), "{err}");
    }
}
