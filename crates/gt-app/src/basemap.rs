//! The map under the route: the IGN's topographic map in Spain (with the roads' kilometre posts),
//! OpenTopoMap anywhere else.

use walkers::sources::{Attribution, TileUrls};
use walkers::{HttpOptions, HttpTiles, TileId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basemap {
    Ign,
    OpenTopo,
}

impl Basemap {
    pub fn label(self) -> &'static str {
        match self {
            Basemap::Ign => "IGN",
            Basemap::OpenTopo => "OpenTopoMap",
        }
    }

    /// The IGN's map where it has one, OpenTopoMap elsewhere.
    pub fn for_place(lat: f64, lon: f64) -> Self {
        if gt_geo::mdt::in_spain(gt_geo::LatLon::new(lat, lon)) {
            Basemap::Ign
        } else {
            Basemap::OpenTopo
        }
    }
}

/// The IGN's raster map (MTN) from its WMTS, in web Mercator tiles. CC BY 4.0, scne.es.
pub struct IgnMap;

impl TileUrls for IgnMap {
    fn tile_url(&self, t: TileId) -> String {
        format!(
            "https://www.ign.es/wmts/mapa-raster?layer=MTN&style=default&tilematrixset=GoogleMapsCompatible\
             &Service=WMTS&Request=GetTile&Version=1.0.0&Format=image/jpeg&TileMatrix={}&TileCol={}&TileRow={}",
            t.zoom, t.x, t.y
        )
    }

    fn attribution(&self) -> Attribution {
        Attribution {
            text: "Mapa: © Instituto Geográfico Nacional de España (CC BY 4.0, scne.es)",
            url: "https://www.ign.es",
            logo_light: None,
            logo_dark: None,
        }
    }

    fn max_zoom(&self) -> u8 {
        18
    }
}

fn options(name: &str) -> HttpOptions {
    HttpOptions {
        cache: Some(gt_geo::http::Client::default_cache_dir().join("map-tiles").join(name)),
        user_agent: Some(walkers::HeaderValue::from_static(gt_geo::http::USER_AGENT)),
        ..Default::default()
    }
}

/// Both maps' tile layers, each with its own disk cache.
pub fn layers(ctx: &egui::Context) -> (HttpTiles, HttpTiles) {
    (
        HttpTiles::with_options(IgnMap, options("ign"), ctx.clone()),
        HttpTiles::with_options(
            walkers::sources::OpenTopoMap(walkers::sources::OpenTopoServer::A),
            options("opentopomap"),
            ctx.clone(),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spain_gets_the_ign_map() {
        assert_eq!(Basemap::for_place(28.39, -16.35), Basemap::Ign);
        assert_eq!(Basemap::for_place(38.79, -9.38), Basemap::OpenTopo);
        let url = IgnMap.tile_url(TileId {
            x: 7446,
            y: 6844,
            zoom: 14,
        });
        assert!(url.ends_with("TileMatrix=14&TileCol=7446&TileRow=6844"), "{url}");
    }
}
