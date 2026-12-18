//! `track.json`: everything about a track except its triangles, for other tools and exporters:
//! metadata, the frame, the centreline with heights and widths, the layout and the AI path.

use crate::Track;
use serde_json::json;

/// Centreline samples are written this far apart.
const CENTRELINE_STEP: usize = 2;

pub fn track_json(t: &Track) -> String {
    let p = &t.profile;
    let centreline: Vec<[f64; 5]> = (0..p.len())
        .step_by(CENTRELINE_STEP)
        .map(|i| {
            let r = |v: f64| (v * 1000.0).round() / 1000.0;
            [
                r(p.s[i]),
                r(p.east[i]),
                r(p.north[i]),
                r(p.height[i] - t.h_ref),
                r(p.width[i]),
            ]
        })
        .collect();
    let meshes: Vec<_> = t
        .meshes
        .iter()
        .map(|m| json!({"name": m.name, "kind": format!("{:?}", m.kind).to_lowercase(), "vertices": m.positions.len(), "triangles": m.triangles.len(), "visible": m.renderable}))
        .collect();
    serde_json::to_string_pretty(&json!({
        "format": "groundtruth-track",
        "version": 1,
        "generator": concat!("Groundtruth ", env!("CARGO_PKG_VERSION")),
        "id": t.id,
        "meta": t.meta,
        "frame": {
            "axes": "x east, y north, z up; metres; right-handed",
            "origin": {"lat": t.meta.lat, "lon": t.meta.lon},
            "height_offset_m": t.h_ref,
            "note": "z is height above sea level minus height_offset_m",
        },
        "centreline": {"columns": ["s", "x", "y", "z", "width"], "rows": centreline},
        "variants": t.variants.iter().map(|v| json!({
            "name": v.name,
            "layout": v.layout,
            "ai": v.ai,
            "cameras": v.cameras,
        })).collect::<Vec<_>>(),
        "meshes": meshes,
        "attribution": t.attribution,
    }))
    .expect("a JSON value always serialises")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::sample;

    #[test]
    fn json_has_the_layout_and_centreline() {
        let t = sample();
        let v: serde_json::Value = serde_json::from_str(&track_json(&t)).unwrap();
        assert_eq!(v["variants"][0]["layout"]["grid"].as_array().unwrap().len(), 5);
        assert!(v["centreline"]["rows"].as_array().unwrap().len() > 100);
        assert_eq!(v["meshes"][0]["kind"], "road");
    }
}
