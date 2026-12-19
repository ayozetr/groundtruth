//! The small files around the KN5: ini files, the map, the UI images and `ui_track.json`.

use crate::dds::Image;
use anyhow::Result;

/// AC is a Windows game; its own ini files use CRLF.
const CRLF: &str = "\r\n";

pub fn ini(sections: &[(String, Vec<(&str, String)>)]) -> String {
    let mut out = String::new();
    for (name, values) in sections {
        out.push_str(&format!("[{name}]{CRLF}"));
        for (k, v) in values {
            out.push_str(&format!("{k}={v}{CRLF}"));
        }
        out.push_str(CRLF);
    }
    out
}

/// ROAD, GRASS, GRAVEL and DIRT. ROAD and GRASS are the values the open-source generators converged
/// on (mapcreator, ac-track-studio); GRAVEL and DIRT follow mapcreator's documented research (Kunos'
/// own loose surfaces run 0.7-0.8, CSP's SurfacesFX keys for loose ground). No KEY contains another,
/// and there's deliberately no WALL key: defining one is reported to make walls drivable.
pub fn surfaces_ini() -> String {
    let road = vec![
        ("KEY", "ROAD"),
        ("FRICTION", "0.98"),
        ("DAMPING", "0"),
        ("WAV", ""),
        ("WAV_PITCH", "0"),
        ("FF_EFFECT", "NULL"),
        ("DIRT_ADDITIVE", "0"),
        ("IS_VALID_TRACK", "1"),
        ("BLACK_FLAG_TIME", "0"),
        ("SIN_HEIGHT", "0"),
        ("SIN_LENGTH", "0"),
        ("IS_PITLANE", "0"),
        ("VIBRATION_GAIN", "0"),
        ("VIBRATION_LENGTH", "0"),
    ];
    let grass = vec![
        ("KEY", "GRASS"),
        ("FRICTION", "0.75"),
        ("DAMPING", "0"),
        ("WAV", "grass.wav"),
        ("WAV_PITCH", "0"),
        ("FF_EFFECT", "NULL"),
        ("DIRT_ADDITIVE", "1"),
        ("IS_VALID_TRACK", "0"),
        ("BLACK_FLAG_TIME", "0"),
        ("SIN_HEIGHT", "0.03"),
        ("SIN_LENGTH", "0.5"),
        ("IS_PITLANE", "0"),
        ("VIBRATION_GAIN", "0.2"),
        ("VIBRATION_LENGTH", "0.6"),
        // Custom Shaders Patch: tells SurfacesFX this is grass. Vanilla AC ignores it.
        ("_EXT_SURFACE_TYPE", "GRASS"),
    ];
    // Unsealed road: a valid track surface (it's the road), gravel.wav (never grass.wav on a road),
    // a 1 cm ripple drawn by CSP as noise.
    let gravel = vec![
        ("KEY", "GRAVEL"),
        ("FRICTION", "0.80"),
        ("DAMPING", "0.01"),
        ("WAV", "gravel.wav"),
        ("WAV_PITCH", "0"),
        ("FF_EFFECT", "NULL"),
        ("DIRT_ADDITIVE", "0.8"),
        ("IS_VALID_TRACK", "1"),
        ("BLACK_FLAG_TIME", "0"),
        ("SIN_HEIGHT", "0.01"),
        ("SIN_LENGTH", "0.5"),
        ("IS_PITLANE", "0"),
        ("VIBRATION_GAIN", "0.1"),
        ("VIBRATION_LENGTH", "0.35"),
        ("_EXT_SURFACE_TYPE", "GRAVEL"),
        ("_EXT_SURFACE_TYPE_MODIFIER", "REGULAR"),
        ("_EXT_PERLIN_NOISE", "1"),
        ("_EXT_PERLIN_OCTAVES", "3"),
        ("_EXT_PERLIN_PERSISTENCE", "0.5"),
    ];
    // Looser than gravel: less grip, more dirt on the tyres, a rougher ripple.
    let dirt = vec![
        ("KEY", "DIRT"),
        ("FRICTION", "0.72"),
        ("DAMPING", "0.03"),
        ("WAV", "gravel.wav"),
        ("WAV_PITCH", "0"),
        ("FF_EFFECT", "NULL"),
        ("DIRT_ADDITIVE", "1.0"),
        ("IS_VALID_TRACK", "1"),
        ("BLACK_FLAG_TIME", "0"),
        ("SIN_HEIGHT", "0.02"),
        ("SIN_LENGTH", "0.5"),
        ("IS_PITLANE", "0"),
        ("VIBRATION_GAIN", "0.1"),
        ("VIBRATION_LENGTH", "0.35"),
        ("_EXT_SURFACE_TYPE", "GRAVEL"),
        ("_EXT_SURFACE_TYPE_MODIFIER", "LOOSE"),
        ("_EXT_PERLIN_NOISE", "1"),
        ("_EXT_PERLIN_OCTAVES", "3"),
        ("_EXT_PERLIN_PERSISTENCE", "0.5"),
    ];
    // Side roads: as grippy as the road, but leaving the stage along one isn't driving the track.
    let side = vec![
        ("KEY", "SIDE"),
        ("FRICTION", "0.96"),
        ("DAMPING", "0"),
        ("WAV", ""),
        ("WAV_PITCH", "0"),
        ("FF_EFFECT", "NULL"),
        ("DIRT_ADDITIVE", "0"),
        ("IS_VALID_TRACK", "0"),
        ("BLACK_FLAG_TIME", "0"),
        ("SIN_HEIGHT", "0"),
        ("SIN_LENGTH", "0"),
        ("IS_PITLANE", "0"),
        ("VIBRATION_GAIN", "0"),
        ("VIBRATION_LENGTH", "0"),
    ];
    let own = |v: Vec<(&'static str, &str)>| v.into_iter().map(|(k, v)| (k, v.to_string())).collect();
    ini(&[
        ("SURFACE_0".into(), own(road)),
        ("SURFACE_1".into(), own(grass)),
        ("SURFACE_2".into(), own(gravel)),
        ("SURFACE_3".into(), own(dirt)),
        ("SURFACE_4".into(), own(side)),
    ])
}

/// `data/cameras.ini`: one TV camera set. Keys and their meaning as documented by the AC modding
/// community (OverTake.gg "Track Cameras - A tutorial" and "CamInfo" threads): positions and
/// directions in AC's axes, IN_POINT/OUT_POINT as fractions of the AI line chaining from 0 to 1,
/// FOVs in degrees, IS_FIXED 0 to follow the car.
/// One camera in AC's axes.
pub struct AcCamera {
    pub pos: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    /// IN_POINT and OUT_POINT, fractions of the AI line.
    pub span: (f64, f64),
    pub fov: (f32, f32),
}

pub fn cameras_ini(set_name: &str, cams: &[AcCamera]) -> String {
    let v3 = |v: [f32; 3]| format!("{:.4} ,{:.4} ,{:.4}", v[0], v[1], v[2]);
    let mut sections = vec![(
        "HEADER".to_string(),
        vec![
            ("VERSION", "3".to_string()),
            ("CAMERA_COUNT", cams.len().to_string()),
            ("SET_NAME", set_name.to_string()),
        ],
    )];
    for (k, c) in cams.iter().enumerate() {
        let (pos, fwd, up, (a, b), (min_fov, max_fov)) = (c.pos, c.forward, c.up, c.span, c.fov);
        sections.push((
            format!("CAMERA_{k}"),
            vec![
                ("NAME", format!("Camera {k}")),
                ("POSITION", v3(pos)),
                ("FORWARD", v3(fwd)),
                ("UP", v3(up)),
                ("MIN_FOV", format!("{min_fov:.0}")),
                ("MAX_FOV", format!("{max_fov:.0}")),
                ("FOV_GAMMA", "0.5".into()),
                ("IN_POINT", format!("{a:.6}")),
                ("OUT_POINT", format!("{b:.6}")),
                ("SHADOW_SPLIT0", "50".into()),
                ("SHADOW_SPLIT1", "250".into()),
                ("SHADOW_SPLIT2", "1350".into()),
                ("NEAR_PLANE", "0.5".into()),
                ("FAR_PLANE", "5000".into()),
                ("MIN_EXPOSURE", "0.35".into()),
                ("MAX_EXPOSURE", "0.55".into()),
                ("DOF_FACTOR", "0".into()),
                ("DOF_RANGE", "100".into()),
                ("DOF_FOCUS", "0".into()),
                ("DOF_MANUAL", "0".into()),
                ("SPLINE", String::new()),
                ("SPLINE_ROTATION", "0".into()),
                ("SPLINE_ANIMATION_LENGTH", "15".into()),
                ("IS_FIXED", "0".into()),
            ],
        ));
    }
    ini(&sections)
}

pub fn lighting_ini() -> String {
    ini(&[(
        "LIGHTING".into(),
        vec![("SUN_PITCH_ANGLE", "50".into()), ("SUN_HEADING_ANGLE", "16".into())],
    )])
}

pub fn groove_ini() -> String {
    ini(&[("HEADER".into(), vec![("GROOVES_NUMBER", "0".into())])])
}

pub fn ai_hints_ini(hints: &[(f64, f64, f64)]) -> String {
    let sections: Vec<_> = hints
        .iter()
        .enumerate()
        .map(|(i, (a, b, v))| {
            (
                format!("HINT_{i}"),
                vec![
                    ("START", format!("{a:.4}")),
                    ("END", format!("{b:.4}")),
                    ("VALUE", format!("{v}")),
                ],
            )
        })
        .collect();
    ini(&sections)
}

/// Draws a polyline (pixel coordinates) with round joints: `width` px of `colour`, blended by coverage.
pub fn draw_line(img: &mut Image, pts: &[(f64, f64)], width: f64, colour: [u8; 4]) {
    let r = width / 2.0;
    for w in pts.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        let (lo_x, hi_x) = (
            (x0.min(x1) - r - 1.0).max(0.0) as u32,
            ((x0.max(x1) + r + 1.0) as u32).min(img.width - 1),
        );
        let (lo_y, hi_y) = (
            (y0.min(y1) - r - 1.0).max(0.0) as u32,
            ((y0.max(y1) + r + 1.0) as u32).min(img.height - 1),
        );
        let (dx, dy) = (x1 - x0, y1 - y0);
        let l2 = (dx * dx + dy * dy).max(1e-12);
        for y in lo_y..=hi_y {
            for x in lo_x..=hi_x {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let t = (((px - x0) * dx + (py - y0) * dy) / l2).clamp(0.0, 1.0);
                let d = ((px - x0 - t * dx).powi(2) + (py - y0 - t * dy).powi(2)).sqrt();
                let cover = (r + 0.5 - d).clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                let i = ((y * img.width + x) * 4) as usize;
                let a = cover * colour[3] as f64 / 255.0;
                for k in 0..3 {
                    img.rgba[i + k] = (img.rgba[i + k] as f64 * (1.0 - a) + colour[k] as f64 * a).round() as u8;
                }
                img.rgba[i + 3] = (img.rgba[i + 3] as f64 + (255.0 - img.rgba[i + 3] as f64) * a).round() as u8;
            }
        }
    }
}

pub fn png(img: &Image) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width, img.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header()?;
        w.write_image_data(&img.rgba)?;
    }
    Ok(out)
}

const MAP_MARGIN: f64 = 20.0;
const MAP_MAX: f64 = 1600.0;

/// `map.png` and `data/map.ini` from the centreline in AC's (x, z), north up as the game draws it.
pub fn map(xz: &[(f64, f64)]) -> Result<(Vec<u8>, String)> {
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for &(x, z) in xz {
        lo = (lo.0.min(x), lo.1.min(z));
        hi = (hi.0.max(x), hi.1.max(z));
    }
    let span = (hi.0 - lo.0).max(hi.1 - lo.1);
    let scale = (span / (MAP_MAX - 2.0 * MAP_MARGIN)).max(1.0); // metres per pixel
    let w = ((hi.0 - lo.0) / scale).ceil() + 2.0 * MAP_MARGIN;
    let h = ((hi.1 - lo.1) / scale).ceil() + 2.0 * MAP_MARGIN;
    let (x_off, z_off) = (-lo.0 + MAP_MARGIN * scale, -lo.1 + MAP_MARGIN * scale);
    let px: Vec<(f64, f64)> = xz
        .iter()
        .map(|&(x, z)| ((x + x_off) / scale, (z + z_off) / scale))
        .collect();
    let mut img = Image::new(w as u32, h as u32);
    draw_line(&mut img, &px, 9.0, [0, 0, 0, 255]);
    draw_line(&mut img, &px, 5.0, [255, 255, 255, 255]);
    let text = ini(&[(
        "PARAMETERS".into(),
        vec![
            ("WIDTH", format!("{}", w as u32)),
            ("HEIGHT", format!("{}", h as u32)),
            ("MARGIN", format!("{MAP_MARGIN}")),
            ("SCALE_FACTOR", format!("{scale:.6}")),
            ("MAX_SIZE", format!("{MAP_MAX}")),
            ("X_OFFSET", format!("{x_off:.4}")),
            ("Z_OFFSET", format!("{z_off:.4}")),
            ("DRAWING_SIZE", "5".into()),
        ],
    )]);
    Ok((png(&img)?, text))
}

/// The route fitted into `size` px with `pad` px of margin, north up.
fn fit(xz: &[(f64, f64)], size: (u32, u32), pad: f64) -> Vec<(f64, f64)> {
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for &(x, z) in xz {
        lo = (lo.0.min(x), lo.1.min(z));
        hi = (hi.0.max(x), hi.1.max(z));
    }
    let s = ((size.0 as f64 - 2.0 * pad) / (hi.0 - lo.0).max(1e-6))
        .min((size.1 as f64 - 2.0 * pad) / (hi.1 - lo.1).max(1e-6));
    let (ox, oz) = (
        (size.0 as f64 - (hi.0 - lo.0) * s) / 2.0,
        (size.1 as f64 - (hi.1 - lo.1) * s) / 2.0,
    );
    xz.iter()
        .map(|&(x, z)| (ox + (x - lo.0) * s, oz + (z - lo.1) * s))
        .collect()
}

/// `ui/outline.png` (the route in white on transparent) and `ui/preview.png` (the route on a dark
/// ground, with the start marked). Placeholders until the app can render the track.
pub fn ui_images(xz: &[(f64, f64)]) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut outline = Image::new(365, 365);
    draw_line(&mut outline, &fit(xz, (365, 365), 12.0), 6.0, [255, 255, 255, 255]);
    let mut preview = Image::new(355, 200);
    for px in preview.rgba.as_chunks_mut::<4>().0.iter_mut() {
        px.copy_from_slice(&[38, 44, 40, 255]);
    }
    let pts = fit(xz, (355, 200), 14.0);
    draw_line(&mut preview, &pts, 5.0, [230, 230, 230, 255]);
    if let Some(&p) = pts.first() {
        draw_line(&mut preview, &[p, p], 12.0, [40, 200, 80, 255]);
    }
    Ok((png(&outline)?, png(&preview)?))
}

pub struct UiInfo<'a> {
    pub name: &'a str,
    pub description: &'a str,
    pub country: &'a str,
    pub city: &'a str,
    pub lat: f64,
    pub lon: f64,
    pub length_m: f64,
    pub width_m: (f64, f64),
    pub pitboxes: usize,
    pub version: &'a str,
    pub year: i32,
    /// Share of the road that is unsealed, 0..1: `gravel` with any, `rally` too past half.
    pub unsealed: f64,
}

pub fn ui_track_json(u: &UiInfo) -> String {
    let (w0, w1) = u.width_m;
    let width = if (w1 - w0).abs() < 0.05 {
        format!("{w0:.1}")
    } else {
        format!("{w0:.1}-{w1:.1}")
    };
    let mut tags = vec!["point to point", "real road", "groundtruth"];
    if u.unsealed > 0.0 {
        tags.push("gravel");
    }
    if u.unsealed > 0.5 {
        tags.push("rally");
    }
    let v = serde_json::json!({
        "name": u.name,
        "description": u.description,
        "tags": tags,
        "geotags": [format!("{:.5}", u.lat), format!("{:.5}", u.lon)],
        "country": u.country,
        "city": u.city,
        // Content Manager reads the length with its unit; a bare number isn't read.
        "length": format!("{:.2} km", u.length_m / 1000.0),
        "width": width,
        // One per AC_PIT_n dummy. Content Manager offers this many cars, less the player, as opponents.
        "pitboxes": u.pitboxes.to_string(),
        "author": "Groundtruth",
        "version": u.version,
        "year": u.year,
    });
    serde_json::to_string_pretty(&v).expect("a JSON value always serialises")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_uses_crlf_and_blank_lines() {
        let s = groove_ini();
        assert_eq!(s, "[HEADER]\r\nGROOVES_NUMBER=0\r\n\r\n");
        assert!(surfaces_ini().contains("[SURFACE_1]\r\nKEY=GRASS\r\n"));
    }

    #[test]
    fn map_ini_maps_the_route_into_the_image() {
        let xz = vec![(-500.0, 200.0), (300.0, -100.0), (900.0, 50.0)];
        let (png_bytes, text) = map(&xz).unwrap();
        assert!(png_bytes.starts_with(b"\x89PNG"));
        let get = |k: &str| -> f64 {
            text.lines()
                .find_map(|l| l.strip_prefix(&format!("{k}=")))
                .unwrap()
                .parse()
                .unwrap()
        };
        let (w, h, s, xo, zo) = (
            get("WIDTH"),
            get("HEIGHT"),
            get("SCALE_FACTOR"),
            get("X_OFFSET"),
            get("Z_OFFSET"),
        );
        for (x, z) in xz {
            let (px, py) = ((x + xo) / s, (z + zo) / s);
            assert!(
                px >= 19.9 && px <= w - 19.9 && py >= 19.9 && py <= h - 19.9,
                "{px},{py} in {w}x{h}"
            );
        }
    }

    #[test]
    fn ui_json_has_length_with_unit() {
        let j = ui_track_json(&UiInfo {
            name: "Test",
            description: "d",
            country: "Spain",
            city: "",
            lat: 28.0,
            lon: -16.0,
            length_m: 5234.0,
            width_m: (6.0, 6.0),
            pitboxes: 5,
            version: "0.1",
            year: 2026,
            unsealed: 0.6,
        });
        let v: serde_json::Value = serde_json::from_str(&j).unwrap();
        assert_eq!(v["length"], "5.23 km");
        assert_eq!(v["pitboxes"], "5");
        assert_eq!(v["tags"].as_array().unwrap().len(), 5); // gravel and rally added
    }
}
