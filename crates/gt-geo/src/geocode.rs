//! Finding a place by name with OpenStreetMap's Nominatim. Its usage policy asks for an identifying
//! user agent, at most one request a second and caching: searches are made only when the user asks,
//! and each answer is cached.

use crate::http::{Client, Fetched};
use crate::local::LatLon;
use anyhow::Result;
use serde::Deserialize;

const URL: &str = "https://nominatim.openstreetmap.org/search";

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub name: String,
    pub at: LatLon,
}

#[derive(Deserialize)]
struct Hit {
    display_name: String,
    lat: String,
    lon: String,
}

/// `text` with everything but unreserved characters percent-encoded, for a query string.
pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn parse(body: &[u8]) -> Result<Vec<Place>> {
    let hits: Vec<Hit> = serde_json::from_slice(body)?;
    Ok(hits
        .into_iter()
        .filter_map(|h| {
            Some(Place {
                at: LatLon::new(h.lat.parse().ok()?, h.lon.parse().ok()?),
                name: h.display_name,
            })
        })
        .collect())
}

/// Up to six places matching `query`, named in `language` (an ISO 639-1 code) where they can be.
pub fn search(client: &Client, query: &str, language: &str) -> Result<Vec<Place>> {
    let url = format!(
        "{URL}?format=jsonv2&limit=6&accept-language={}&q={}",
        encode(language),
        encode(query.trim())
    );
    match client.get("nominatim", &url, |_, _| false, |b| parse(b).is_ok())? {
        Fetched::Body(b) => parse(&b),
        Fetched::Missing => Ok(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_are_encoded() {
        assert_eq!(encode("Güímar, TF-28 & co"), "G%C3%BC%C3%ADmar%2C%20TF-28%20%26%20co");
    }

    /// The service's answer, trimmed to the fields read.
    #[test]
    fn reads_an_answer() {
        let body = r#"[{"place_id":1,"lat":"28.3480","lon":"-16.3700","display_name":"Candelaria, Santa Cruz de Tenerife, Canarias, Espa\u00f1a"},{"lat":"x","lon":"1","display_name":"bad"}]"#.as_bytes();
        let p = parse(body).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].at, LatLon::new(28.348, -16.37));
        assert!(p[0].name.starts_with("Candelaria"));
    }
}
