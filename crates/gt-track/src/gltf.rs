//! Binary glTF 2.0 (`.glb`) of a track's meshes: opens in Blender and other viewers, and imports
//! into Unreal for the engine-based games.
//!
//! glTF is y-up, right-handed, metres: (east, north, up) becomes (east, up, -north), a rotation, so
//! winding holds. Each node's `extras.kind` says what the mesh is (road, verge, terrain...).
//! Invisible meshes (walls, colliders) are left out.
//! Materials are flat colours for now.

use crate::Track;
use gt_mesh::{Kind, Mesh, Surface};
use serde_json::{Value, json};

fn axes(p: [f32; 3]) -> [f32; 3] {
    [p[0], p[2], -p[1]]
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Road => "road",
        Kind::SideRoad => "side_road",
        Kind::Verge => "verge",
        Kind::Terrain => "terrain",
        Kind::Wall => "wall",
        Kind::Tree => "tree",
        Kind::Building => "building",
        Kind::Roof => "roof",
        Kind::Barrier => "barrier",
        Kind::Sign => "sign",
        Kind::Marking => "marking",
        Kind::Structure => "structure",
        Kind::Prop => "prop",
    }
}

/// Flat-colour materials: one per kind, per surface for roads, per style for building walls.
const KINDS: [(Kind, Surface, u8, &str, [f32; 4]); 21] = [
    (Kind::Road, Surface::Asphalt, 0, "road", [0.28, 0.28, 0.29, 1.0]),
    (Kind::Verge, Surface::Asphalt, 0, "verge", [0.29, 0.41, 0.18, 1.0]),
    (Kind::Terrain, Surface::Asphalt, 0, "terrain", [0.38, 0.40, 0.24, 1.0]),
    (Kind::Wall, Surface::Asphalt, 0, "wall", [0.8, 0.2, 0.2, 0.3]),
    (Kind::Road, Surface::Gravel, 0, "gravel_road", [0.50, 0.46, 0.40, 1.0]),
    (Kind::Road, Surface::Dirt, 0, "dirt_road", [0.42, 0.34, 0.24, 1.0]),
    (Kind::Building, Surface::Asphalt, 0, "building", [0.86, 0.83, 0.77, 1.0]),
    (Kind::Roof, Surface::Asphalt, 0, "roof", [0.50, 0.48, 0.45, 1.0]),
    (Kind::Barrier, Surface::Asphalt, 0, "guardrail", [0.72, 0.74, 0.75, 1.0]),
    (Kind::Sign, Surface::Asphalt, 0, "sign", [0.80, 0.80, 0.78, 1.0]),
    (Kind::Marking, Surface::Asphalt, 0, "marking", [0.90, 0.90, 0.87, 1.0]),
    (
        Kind::Structure,
        Surface::Asphalt,
        0,
        "concrete",
        [0.62, 0.61, 0.58, 1.0],
    ),
    (
        Kind::Barrier,
        Surface::Asphalt,
        2,
        "wire_fence",
        [0.62, 0.64, 0.64, 1.0],
    ),
    (
        Kind::Barrier,
        Surface::Asphalt,
        3,
        "wood_fence",
        [0.50, 0.38, 0.26, 1.0],
    ),
    (Kind::Barrier, Surface::Asphalt, 4, "hedge", [0.24, 0.38, 0.17, 1.0]),
    (Kind::Prop, Surface::Asphalt, 0, "marker_post", [0.92, 0.92, 0.90, 1.0]),
    (Kind::Prop, Surface::Asphalt, 1, "rock", [0.50, 0.48, 0.45, 1.0]),
    (Kind::Prop, Surface::Asphalt, 2, "shrub", [0.27, 0.38, 0.19, 1.0]),
    (
        Kind::Barrier,
        Surface::Asphalt,
        1,
        "stone_wall",
        [0.48, 0.45, 0.41, 1.0],
    ),
    (
        Kind::Building,
        Surface::Asphalt,
        1,
        "building_cream",
        [0.84, 0.77, 0.63, 1.0],
    ),
    (
        Kind::Building,
        Surface::Asphalt,
        2,
        "building_ochre",
        [0.78, 0.63, 0.43, 1.0],
    ),
];

fn material_of(m: &Mesh) -> usize {
    // Side roads look like the road of their surface.
    let kind = if m.kind == Kind::SideRoad { Kind::Road } else { m.kind };
    let surface = if kind == Kind::Road {
        m.surface
    } else {
        Surface::Asphalt
    };
    let style = if matches!(m.kind, Kind::Building | Kind::Barrier | Kind::Prop) {
        m.style
    } else {
        0
    };
    KINDS
        .iter()
        .position(|(k, s, st, _, _)| *k == kind && *s == surface && *st == style)
        .expect("every kind has a material")
}

struct Bin {
    /// The materials of tree sprites and guardrails (after the per-kind and per-image ones).
    tree_material: usize,
    rail_material: usize,
    data: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Bin {
    /// Appends bytes as a buffer view (4-byte aligned) and returns its index.
    fn view(&mut self, bytes: &[u8], target: u32) -> usize {
        while !self.data.len().is_multiple_of(4) {
            self.data.push(0);
        }
        self.views
            .push(json!({"buffer": 0, "byteOffset": self.data.len(), "byteLength": bytes.len(), "target": target}));
        self.data.extend_from_slice(bytes);
        self.views.len() - 1
    }

    fn vec_accessor(&mut self, v: &[[f32; 3]], with_bounds: bool) -> usize {
        let bytes: Vec<u8> = v.iter().flatten().flat_map(|f| f.to_le_bytes()).collect();
        let view = self.view(&bytes, 34962);
        let mut a = json!({"bufferView": view, "componentType": 5126, "count": v.len(), "type": "VEC3"});
        if with_bounds {
            let mut lo = [f32::MAX; 3];
            let mut hi = [f32::MIN; 3];
            for p in v {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            a["min"] = json!(lo);
            a["max"] = json!(hi);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    fn mesh(&mut self, m: &Mesh) -> Value {
        let pos: Vec<[f32; 3]> = m.positions.iter().map(|p| axes(*p)).collect();
        let nrm: Vec<[f32; 3]> = m.normals.iter().map(|p| axes(*p)).collect();
        let position = self.vec_accessor(&pos, true);
        let normal = self.vec_accessor(&nrm, false);
        let uv_bytes: Vec<u8> = m.uvs.iter().flatten().flat_map(|f| f.to_le_bytes()).collect();
        let uv_view = self.view(&uv_bytes, 34962);
        self.accessors
            .push(json!({"bufferView": uv_view, "componentType": 5126, "count": m.uvs.len(), "type": "VEC2"}));
        let uv = self.accessors.len() - 1;
        let idx_bytes: Vec<u8> = m.triangles.iter().flatten().flat_map(|i| i.to_le_bytes()).collect();
        let idx_view = self.view(&idx_bytes, 34963);
        self.accessors.push(
            json!({"bufferView": idx_view, "componentType": 5125, "count": m.triangles.len() * 3, "type": "SCALAR"}),
        );
        let indices = self.accessors.len() - 1;
        // Meshes with their own image use that image's material, after the per-kind ones.
        let material = match m.image {
            Some(i) => KINDS.len() + i,
            None if m.kind == Kind::Tree => self.tree_material,
            None if m.kind == Kind::Barrier && m.style == 0 => self.rail_material,
            None => material_of(m),
        };
        json!({
            "name": m.name,
            "primitives": [{
                "attributes": {"POSITION": position, "NORMAL": normal, "TEXCOORD_0": uv},
                "indices": indices,
                "material": material,
            }],
        })
    }
}

fn png_bytes(img: &gt_mesh::Image) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    // Writing to memory can't fail; the image's size matches its buffer by construction.
    let mut w = enc.write_header().expect("PNG header to memory");
    w.write_image_data(&img.rgba).expect("PNG data to memory");
    drop(w);
    out
}

/// The whole track as a `.glb`.
pub fn glb(track: &Track) -> Vec<u8> {
    let has_trees = track.meshes.iter().any(|m| m.kind == Kind::Tree);
    let has_rails = track.meshes.iter().any(|m| m.kind == Kind::Barrier && m.style == 0);
    let mut bin = Bin {
        tree_material: KINDS.len() + track.images.len(),
        rail_material: KINDS.len() + track.images.len() + has_trees as usize,
        data: Vec::new(),
        views: Vec::new(),
        accessors: Vec::new(),
    };
    let mut meshes = Vec::new();
    let mut nodes = Vec::new();
    // Invisible meshes (walls, trunk colliders) are physics for the games; glTF has no hidden
    // flag, so viewers would draw them. They stay out of the .glb.
    for m in track.meshes.iter().filter(|m| m.renderable) {
        let i = meshes.len();
        meshes.push(bin.mesh(m));
        nodes.push(json!({"name": m.name, "mesh": i, "extras": {"kind": kind_name(m.kind), "surface": m.surface}}));
    }
    let mut materials: Vec<Value> = KINDS
        .iter()
        .map(|(_, _, _, name, c)| {
            let mut m = json!({"name": name, "pbrMetallicRoughness": {"baseColorFactor": c, "metallicFactor": 0.0, "roughnessFactor": 0.9}});
            if c[3] < 1.0 {
                m["alphaMode"] = json!("BLEND");
            }
            m
        })
        .collect();
    // Images go in as PNG, each with its own texture and an unlit-looking material.
    let (mut images, mut textures) = (Vec::new(), Vec::new());
    for (i, img) in track.images.iter().enumerate() {
        while !bin.data.len().is_multiple_of(4) {
            bin.data.push(0);
        }
        let png = png_bytes(img);
        bin.views
            .push(json!({"buffer": 0, "byteOffset": bin.data.len(), "byteLength": png.len()}));
        bin.data.extend_from_slice(&png);
        images.push(json!({"bufferView": bin.views.len() - 1, "mimeType": "image/png"}));
        textures.push(json!({"source": i}));
        materials.push(json!({
            "name": format!("image_{i:03}"),
            "pbrMetallicRoughness": {"baseColorTexture": {"index": i}, "metallicFactor": 0.0, "roughnessFactor": 1.0},
        }));
    }
    // Trees and guardrails: sprites cut out where they're transparent, seen from both sides.
    for (used, name, sprite) in [
        (has_trees, "tree", crate::sprites::pine as fn() -> gt_mesh::Image),
        (has_rails, "guardrail_sprite", crate::sprites::guardrail),
    ] {
        if !used {
            continue;
        }
        while !bin.data.len().is_multiple_of(4) {
            bin.data.push(0);
        }
        let png = png_bytes(&sprite());
        bin.views
            .push(json!({"buffer": 0, "byteOffset": bin.data.len(), "byteLength": png.len()}));
        bin.data.extend_from_slice(&png);
        images.push(json!({"bufferView": bin.views.len() - 1, "mimeType": "image/png"}));
        textures.push(json!({"source": images.len() - 1}));
        materials.push(json!({
            "name": name,
            "alphaMode": "MASK",
            "alphaCutoff": 0.5,
            "doubleSided": true,
            "pbrMetallicRoughness": {"baseColorTexture": {"index": textures.len() - 1}, "metallicFactor": 0.0, "roughnessFactor": 1.0},
        }));
    }
    while !bin.data.len().is_multiple_of(4) {
        bin.data.push(0);
    }
    let mut doc = json!({
        "asset": {"version": "2.0", "generator": concat!("Groundtruth ", env!("CARGO_PKG_VERSION"))},
        "scene": 0,
        "scenes": [{"name": track.id, "nodes": (0..nodes.len()).collect::<Vec<_>>()}],
        "nodes": nodes,
        "meshes": meshes,
        "materials": materials,
        "accessors": bin.accessors,
        "bufferViews": bin.views,
        "buffers": [{"byteLength": bin.data.len()}],
        "extras": {"attribution": track.attribution},
    });
    if !images.is_empty() {
        doc["images"] = json!(images);
        doc["textures"] = json!(textures);
    }
    let mut text = serde_json::to_vec(&doc).expect("a JSON value always serialises");
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let total = 12 + 8 + text.len() + 8 + bin.data.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&text);
    out.extend_from_slice(&(bin.data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin.data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::sample;

    #[test]
    fn glb_is_well_formed() {
        let t = sample();
        let b = glb(&t);
        assert_eq!(&b[0..4], b"glTF");
        let total = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
        assert_eq!(total, b.len());
        let jlen = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&b[20..20 + jlen]).unwrap();
        let blen = u32::from_le_bytes(b[20 + jlen..24 + jlen].try_into().unwrap()) as usize;
        assert_eq!(doc["buffers"][0]["byteLength"], blen);
        let visible = t.meshes.iter().filter(|m| m.renderable).count();
        assert!(visible < t.meshes.len(), "the sample has hidden end walls");
        assert_eq!(doc["nodes"].as_array().unwrap().len(), visible);
        // Every buffer view lies inside the binary chunk.
        for v in doc["bufferViews"].as_array().unwrap() {
            let end = v["byteOffset"].as_u64().unwrap() + v["byteLength"].as_u64().unwrap();
            assert!(end as usize <= blen);
        }
        // Road normals point up in glTF's y-up frame.
        let first = &t.meshes[0];
        assert!(first.normals.iter().all(|n| axes(*n)[1] > 0.9));
    }
}
