//! Geometry for a road track: the centreline profile, the road and its verges, the terrain around
//! it, and the invisible walls that close it.
//!
//! Game-neutral: positions are local east, north, up in metres (z up, right-handed), triangles are
//! counter-clockwise seen from their front, and meshes say what they are (`Kind`), not how a game
//! names them. Each game's exporter converts axes and names.

pub mod barriers;
pub mod bridges;
pub mod buildings;
pub mod dressing;
pub mod flora;
pub mod image;
pub mod markings;
pub mod mesh;
pub mod preview;
pub mod profile;
pub mod props;
pub mod road;
pub mod side_roads;
pub mod sidewalks;
pub mod signs;
pub mod surface;
pub mod terrain;
pub mod trees;

pub use image::Image;
pub use mesh::{Kind, Mesh};
pub use profile::Profile;
pub use surface::Surface;

/// A position in the neutral frame: east, north, up.
pub fn local(east: f64, north: f64, up: f64) -> [f32; 3] {
    [east as f32, north as f32, up as f32]
}
