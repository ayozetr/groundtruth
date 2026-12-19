//! A triangle mesh in the neutral frame, tagged with what it is.

/// Most game formats index vertices with u16 (AC's KN5 does), so meshes are kept under this.
pub const MAX_VERTICES: usize = 65_535;

/// What a mesh is: exporters choose names, materials and physics from this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The carriageway: drivable, sealed.
    Road,
    /// The first metres of a road meeting the stage: drivable, not part of the track. Has a surface,
    /// like `Road`.
    SideRoad,
    /// Mown grass beside the road: drivable, off track.
    Verge,
    /// The wider ground: drivable, off track.
    Terrain,
    /// An invisible solid barrier.
    Wall,
    /// Trees: visual only, alpha-tested sprites.
    Tree,
    /// Road signs: visual only, drawn from the track's sign atlas (`image`). Style 0 stops and
    /// give-ways, 1 milestones.
    Sign,
    /// Building walls: solid.
    Building,
    /// Building roofs: visual only.
    Roof,
    /// Guardrails and walls beside the road: visible and solid. Style 0 is a metal rail, 1 a
    /// stone wall.
    Barrier,
    /// Painted road lines: visual only, just above the road, no shadows.
    Marking,
    /// Bridge decks, parapets and piers: concrete, visible and solid.
    Structure,
    /// Small roadside things drawn by our own code, for a game without models of its own: visual
    /// only. Style 0 marker posts, 1 rocks, 2 shrubs (crossed alpha-tested sprites).
    Prop,
}

#[derive(Debug, Clone)]
pub struct Mesh {
    /// A neutral, unique name (`road_003`, `terrain_012`, `wall_start`).
    pub name: String,
    pub kind: Kind,
    /// For road meshes, what the road is made of.
    pub surface: crate::surface::Surface,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// Counter-clockwise seen from the side the normal points to.
    pub triangles: Vec<[u32; 3]>,
    pub renderable: bool,
    pub cast_shadows: bool,
    /// An image of its own (an orthophoto draped on a terrain tile), as an index into the track's
    /// images, with the UVs mapping it; `None` uses the kind's own tiled texture.
    pub image: Option<usize>,
    /// Beyond this distance from the camera the mesh isn't drawn; `None` always draws it.
    pub view_distance: Option<f32>,
    /// A look within the kind, for exporters that offer several (building facades: 0, 1, 2;
    /// terrain: 1 for banks too steep for a photo, 2 for the far ground, seen and not solid).
    pub style: u8,
    /// A colour for the whole mesh (sRGB), for exporters that can tint a material: a bank takes
    /// the mean colour of the photo it was cut from.
    pub tint: Option<[u8; 3]>,
}

impl Mesh {
    pub fn new(name: impl Into<String>, kind: Kind) -> Self {
        Self {
            name: name.into(),
            kind,
            surface: crate::surface::Surface::Asphalt,
            positions: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
            triangles: Vec::new(),
            renderable: true,
            cast_shadows: true,
            image: None,
            view_distance: None,
            style: 0,
            tint: None,
        }
    }

    pub fn push_vertex(&mut self, p: [f32; 3], uv: [f32; 2]) -> u32 {
        self.positions.push(p);
        self.uvs.push(uv);
        self.normals.push([0.0, 0.0, 1.0]);
        (self.positions.len() - 1) as u32
    }

    /// A quad a-b-c-d, counter-clockwise from the visible side.
    pub fn push_quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.triangles.push([a, b, c]);
        self.triangles.push([a, c, d]);
    }

    /// Smooth normals: each vertex gets the area-weighted mean of its triangles' face normals.
    pub fn compute_normals(&mut self) {
        let mut acc = vec![[0.0f64; 3]; self.positions.len()];
        for t in &self.triangles {
            let [a, b, c] = t.map(|i| self.positions[i as usize].map(f64::from));
            let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            for &i in t {
                for k in 0..3 {
                    acc[i as usize][k] += n[k];
                }
            }
        }
        self.normals = acc
            .into_iter()
            .map(|n| {
                let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                if l > 1e-12 {
                    [(n[0] / l) as f32, (n[1] / l) as f32, (n[2] / l) as f32]
                } else {
                    [0.0, 0.0, 1.0]
                }
            })
            .collect();
    }

    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quad_wound_counter_clockwise_from_above_faces_up() {
        let mut m = Mesh::new("t", Kind::Road);
        let a = m.push_vertex([0.0, 0.0, 0.0], [0.0, 0.0]);
        let b = m.push_vertex([1.0, 0.0, 0.0], [1.0, 0.0]);
        let c = m.push_vertex([1.0, 1.0, 0.0], [1.0, 1.0]);
        let d = m.push_vertex([0.0, 1.0, 0.0], [0.0, 1.0]);
        m.push_quad(a, b, c, d);
        m.compute_normals();
        assert!(m.normals.iter().all(|n| n[2] > 0.99), "{:?}", m.normals);
    }
}
