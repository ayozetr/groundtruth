//! Geometry for a road track: the centreline profile, the road and its verges, the terrain around
//! it, and the invisible walls that close it. Everything here is in the local frame in metres
//! (east, north, height); `to_ac` turns that into Assetto Corsa's axes.

pub mod mesh;
pub mod profile;
pub mod road;
pub mod terrain;

pub use mesh::Mesh;
pub use profile::Profile;

/// AC's axes: x = east, y = up, z = -north. A rotation, not a mirror, so triangle winding holds.
pub fn to_ac(east: f64, north: f64, height: f64) -> [f32; 3] {
    [east as f32, height as f32, -north as f32]
}
