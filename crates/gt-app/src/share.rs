//! Stage codes: a stage's name, place, points and options as one line of text, to paste in a chat
//! and open on another computer. `groundtruth:1:` and the stage as JSON in URL-safe base64.
//!
//! A code comes from someone else, so reading one checks everything: the points must be places on
//! Earth, there must be a sensible number of them, names are trimmed of control characters and
//! cut short, and the distances are held to the ranges the editor allows.

use crate::library::{Settings, Stage};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

const PREFIX: &str = "groundtruth:1:";
/// A code longer than this isn't one of ours (a stage with many points is a few kB).
const MAX_CODE: usize = 64 * 1024;
const MAX_POINTS: usize = 200;
const MAX_NAME: usize = 120;

#[derive(Serialize, Deserialize)]
struct Shared {
    name: String,
    #[serde(default)]
    city: String,
    #[serde(default)]
    country: String,
    waypoints: Vec<[f64; 2]>,
    #[serde(default)]
    settings: Settings,
}

/// The code for `stage`.
pub fn encode(stage: &Stage) -> String {
    let shared = Shared {
        name: stage.name.clone(),
        city: stage.city.clone(),
        country: stage.country.clone(),
        // Six decimals: 11 cm, plenty for a point on a road.
        waypoints: stage
            .waypoints
            .iter()
            .map(|p| p.map(|v| (v * 1e6).round() / 1e6))
            .collect(),
        settings: stage.settings.clone(),
    };
    let json = serde_json::to_vec(&shared).expect("a stage always serialises");
    format!("{PREFIX}{}", base64(&json))
}

/// The stage a code describes, new (no id: it gets one when its route is found). `text` may be a
/// whole message with the code somewhere in it.
pub fn decode(text: &str) -> Result<Stage> {
    let Some(at) = text.find(PREFIX) else {
        bail!("there is no stage code here (they start with {PREFIX})");
    };
    let code: String = text[at + PREFIX.len()..]
        .chars()
        .take_while(|c| !c.is_whitespace())
        .collect();
    ensure!(code.len() <= MAX_CODE, "this code is too long to be a stage");
    let json = unbase64(&code).context("this code is damaged (was it cut short?)")?;
    let s: Shared = serde_json::from_slice(&json).context("this code is damaged (was it cut short?)")?;
    ensure!(
        (2..=MAX_POINTS).contains(&s.waypoints.len()),
        "a stage needs between 2 and {MAX_POINTS} points"
    );
    for [lat, lon] in &s.waypoints {
        ensure!(
            lat.is_finite() && lon.is_finite() && lat.abs() <= 85.0 && lon.abs() <= 180.0,
            "a point of this code isn't a place on Earth"
        );
    }
    let mut stage = Stage::new();
    stage.name = clean(&s.name);
    stage.city = clean(&s.city);
    stage.country = clean(&s.country);
    stage.waypoints = s.waypoints;
    let mut o = s.settings;
    o.building_reach = o.building_reach.clamp(20.0, 240.0);
    o.tree_reach = o.tree_reach.clamp(20.0, 240.0);
    o.reach = o.reach.clamp(100.0, 500.0);
    // NaN slips through clamp; the defaults stand in.
    let d = Settings::default();
    for (v, dv) in [
        (&mut o.building_reach, d.building_reach),
        (&mut o.tree_reach, d.tree_reach),
        (&mut o.reach, d.reach),
    ] {
        if !v.is_finite() {
            *v = dv;
        }
    }
    stage.settings = o;
    Ok(stage)
}

fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME)
        .collect::<String>()
        .trim()
        .to_string()
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// URL-safe base64 without padding: it survives chats and links.
fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        for k in 0..chunk.len() + 1 {
            out.push(ALPHABET[(n >> (18 - 6 * k) & 63) as usize] as char);
        }
    }
    out
}

fn unbase64(text: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            // The standard alphabet's two too, and padding, in case something rewrote it.
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => break,
            _ => bail!("not base64"),
        };
        acc = acc << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits & 0xff) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage() -> Stage {
        let mut s = Stage::new();
        s.id = "cuesta".into();
        s.name = "Cuesta Las Tablas".into();
        s.city = "Candelaria".into();
        s.country = "España".into();
        s.waypoints = vec![[28.374_94, -16.368_1], [28.379_51, -16.367_06], [28.408_31, -16.335_67]];
        s.settings.evo = true;
        s.settings.reach = 300.0;
        s
    }

    #[test]
    fn a_code_opens_as_the_stage_it_came_from() {
        let code = encode(&stage());
        assert!(code.starts_with(PREFIX) && !code.contains(char::is_whitespace));
        let back = decode(&format!("Prueba este: {code}\n¡Saludos!")).unwrap();
        assert_eq!(back.id, "", "a new stage, its id given when its route is found");
        assert_eq!(
            (back.name.as_str(), back.city.as_str(), back.country.as_str()),
            ("Cuesta Las Tablas", "Candelaria", "España")
        );
        assert_eq!(back.waypoints, stage().waypoints);
        assert_eq!(back.settings, stage().settings);
        assert!(back.summary.is_none() && back.built.is_none());
    }

    #[test]
    fn base64_round_trips_every_length() {
        for n in 0..40u8 {
            let data: Vec<u8> = (0..n).map(|k| k.wrapping_mul(37).wrapping_add(n)).collect();
            assert_eq!(unbase64(&base64(&data)).unwrap(), data);
        }
    }

    #[test]
    fn bad_codes_are_refused_with_a_reason() {
        assert!(decode("hello").unwrap_err().to_string().contains("no stage code"));
        let code = encode(&stage());
        assert!(decode(&code[..code.len() - 20]).is_err(), "cut short");
        let mut far = stage();
        far.waypoints[1] = [95.0, 0.0];
        assert!(decode(&encode(&far)).unwrap_err().to_string().contains("on Earth"));
        let mut one = stage();
        one.waypoints.truncate(1);
        assert!(decode(&encode(&one)).is_err());
    }

    #[test]
    fn what_a_code_asks_is_held_to_what_the_editor_allows() {
        let mut s = stage();
        s.settings.reach = 1e9;
        s.settings.tree_reach = -5.0;
        s.name = format!("{}\u{7}{}", "x".repeat(10), "y".repeat(500));
        let back = decode(&encode(&s)).unwrap();
        assert_eq!(back.settings.reach, 500.0);
        assert_eq!(back.settings.tree_reach, 20.0);
        assert_eq!(back.name.chars().count(), MAX_NAME);
        assert!(!back.name.contains('\u{7}'));
    }
}
