//! Geographic input for Groundtruth: the local metric frame, OpenStreetMap roads, routing between
//! points, and elevation (Copernicus GLO-30).

pub mod catastro;
pub mod cog;
pub mod dem;
pub mod geocode;
pub mod http;
pub mod landcover;
pub mod local;
pub mod mdt;
pub mod ortho;
pub mod osm;
pub mod rgealti;
pub mod route;

pub use local::{LatLon, LocalFrame};
