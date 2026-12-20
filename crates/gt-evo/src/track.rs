//! A neutral track as an EVO track package: meshes, a main scene, layouts (splines, spawn points,
//! timing and A-to-B lines, AI line) and the rows that list it in the game's menus.
//!
//! Every file is a Protobuf message built from JSON against the schemas of the user's own SDK, so
//! a misspelt field is an error here, not a silent hole in the game. Looks come from the game's own
//! shared materials (world-projected, so our UVs don't matter); nothing of the game is copied.
//! See `docs/research/ac-evo.md`.

use crate::schema::Schemas;
use anyhow::{Context, Result};
use gt_mesh::{Kind, Mesh, Surface};
use gt_track::{Pose, Track, Variant};
use serde_json::{Value, json};

/// EVO's axes, as AC's: x = east, y = up, z = -north (a rotation, so winding holds).
pub fn axes(p: [f32; 3]) -> [f32; 3] {
    [p[0], p[2], -p[1]]
}

/// A stable 64-bit id for an actor, from what it is.
pub fn guid(seed: &str) -> String {
    fnv(seed).to_string()
}

fn fnv(seed: &str) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for b in seed.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01B3);
    }
    h
}

/// The game's shared materials our materials stand on, with their material type.
const ASPHALT: (&str, &str) = ("asphalt_old", "UberBiplanarMaterial");
const GRASS: (&str, &str) = ("grass", "UberBiplanarMaterial");
const SAND: (&str, &str) = ("sand", "UberBiplanarMaterial");
/// Concrete (bridges, tunnels, footways): the game's sand, as the banks have it, in this grey. A
/// thin material of ours on the game's `concrete_base` (a `DynamicTrack` one) hung the game while
/// it loaded, before its first frame.
const CONCRETE_TINT: [u8; 3] = [168, 166, 158];

/// Our surfaces: id, then the fields of the game's surface definition, modelled on its own tracks'.
fn surfaces() -> Value {
    json!([
        { "surfaceId": "wall", "collisionCategory": "ColliderCategoryWall" },
        { "surfaceId": "tarmac", "collisionCategory": "ColliderCategorySurface", "gripMod": 0.98,
          "isValidTrack": true, "frictionRain": -1.0, "wearMult": 1.0 },
        { "surfaceId": "gravel", "collisionCategory": "ColliderCategorySurface", "gripMod": 0.86,
          "isValidTrack": true, "surface_type": "SurfaceType_Sand", "dirtAdditiveK": 1.0, "damping": 0.05,
          "sinHeight": 0.02, "sinLength": 0.4, "vibrationGain": 0.1, "vibrationLength": 0.6,
          "frictionRain": -1.0, "frictionRainGamma": 1.0, "wearMult": 1.3 },
        { "surfaceId": "dirt", "collisionCategory": "ColliderCategorySurface", "gripMod": 0.8,
          "isValidTrack": true, "surface_type": "SurfaceType_Sand", "dirtAdditiveK": 1.0, "damping": 0.1,
          "sinHeight": 0.03, "sinLength": 0.4, "vibrationGain": 0.1, "vibrationLength": 0.6,
          "frictionRain": -1.0, "frictionRainGamma": 1.0, "wearMult": 1.5 },
        { "surfaceId": "side", "collisionCategory": "ColliderCategorySurface", "gripMod": 0.96,
          "isValidTrack": false, "frictionRain": -1.0, "wearMult": 1.0 },
        { "surfaceId": "side_unsealed", "collisionCategory": "ColliderCategorySurface", "gripMod": 0.84,
          "isValidTrack": false, "surface_type": "SurfaceType_Sand", "dirtAdditiveK": 1.0,
          "sinHeight": 0.02, "sinLength": 0.4, "vibrationGain": 0.1, "vibrationLength": 0.6,
          "frictionRain": -1.0, "frictionRainGamma": 1.0, "wearMult": 1.3 },
        { "surfaceId": "grass", "collisionCategory": "ColliderCategorySurface", "gripMod": 0.55,
          "isValidTrack": true, "surface_type": "SurfaceType_Grass", "dirtAdditiveK": 1.0,
          "sinHeight": 0.03, "sinLength": 0.5, "vibrationGain": 0.1, "vibrationLength": 0.6,
          "frictionRain": 0.55, "frictionRainGamma": 1.0, "wearMult": 0.8 },
    ])
}

/// How a mesh kind goes into the game: material, surface (none: not solid), and whether it shows.
fn look(m: &Mesh) -> Option<(&'static (&'static str, &'static str), Option<&'static str>, bool)> {
    Some(match m.kind {
        Kind::Road => match m.surface {
            Surface::Asphalt => (&ASPHALT, Some("tarmac"), true),
            Surface::Gravel => (&SAND, Some("gravel"), true),
            Surface::Dirt => (&SAND, Some("dirt"), true),
        },
        Kind::SideRoad => match m.surface {
            Surface::Asphalt => (&ASPHALT, Some("side"), true),
            Surface::Gravel | Surface::Dirt => (&SAND, Some("side_unsealed"), true),
        },
        // The far ground: seen, not solid.
        Kind::Terrain if m.style == 2 => (&GRASS, None, true),
        // Banks too steep for the photo: bare earth.
        Kind::Terrain if m.style == 1 && m.image.is_none() => (&SAND, Some("grass"), true),
        Kind::Verge | Kind::Terrain => (&GRASS, Some("grass"), true),
        Kind::Wall => (&SAND, Some("wall"), false),
        // Solid and unseen: the game's own guardrails and walls stand in for the looks (props).
        Kind::Barrier => (&SAND, Some("wall"), false),
        Kind::Building => (&SAND, Some("wall"), true),
        Kind::Roof => (&SAND, None, true),
        // Painted lines: seen, not solid, so the paint never lifts a wheel.
        Kind::Marking => (&SAND, None, true),
        // Bridges, tunnels and footways: grey concrete (`CONCRETE_TINT`), solid.
        Kind::Structure => (&SAND, Some("wall"), true),
        // Stops and give-ways: the game's own signs stand in (props). Milestones: ours, with the
        // sign atlas.
        Kind::Sign if m.style == 0 => return None,
        Kind::Sign => (&SAND, None, true),
        // Our tree sprites need a texture of their own: the game's trees stand in (props).
        Kind::Tree => return None,
        // Our posts, rocks and shrubs: the game's own stand in (props).
        Kind::Prop => return None,
    })
}

/// The game's own models our props stand for: mesh, its length along its local x (0 for trees),
/// its height, and the height we want.
struct Model {
    mesh: &'static str,
    length: f32,
    height: f32,
}

const PROPS: &str = "content\\tracks\\common_assets\\meshes";
const GUARDRAIL: Model = Model {
    mesh: "props\\guard_rails\\guard_rail_metal\\guard_rail_metal_00_lod0.mesh",
    length: 4.29,
    height: 0.69,
};
const GUARDRAIL_POST: Model = Model {
    mesh: "props\\guard_rails\\poles\\eifel\\grail_pole_lod_0.mesh",
    length: 0.0,
    height: 1.02,
};
const STOP_SIGN: Model = Model {
    mesh: "props\\road_signs\\type_7\\206.mesh",
    length: 0.0,
    height: 4.19,
};
const GIVE_WAY_SIGN: Model = Model {
    mesh: "props\\road_signs\\type_11\\205.mesh",
    length: 0.0,
    height: 3.19,
};
// German warnings, as the game ships them: 103-10 a bend to the left, 103-20 to the right.
const BEND_LEFT_SIGN: Model = Model {
    mesh: "props\\road_signs\\type_5\\103-10\\301.mesh",
    length: 0.0,
    height: 2.93,
};
const BEND_RIGHT_SIGN: Model = Model {
    mesh: "props\\road_signs\\type_5\\103-20\\301.mesh",
    length: 0.0,
    height: 2.93,
};
const STONE_WALL: Model = Model {
    mesh: "props\\barriers\\stone_wall_2\\stone_wall_2_lod0.mesh",
    length: 4.42,
    height: 2.11,
};
// The game's trees, by kind; heights are the top of each model above its foot.
/// Palms.
const PALMS: [Model; 1] = [Model {
    mesh: "vegetation\\big\\trees\\palm_2\\palm_2_lod0.mesh",
    length: 0.0,
    height: 15.6,
}];
/// Aleppo pines, standing in for Canary and Scots pines too.
const PINES: [Model; 3] = [
    Model {
        mesh: "vegetation\\big\\trees\\pine_aleppo_custom_1\\lod0.mesh",
        length: 0.0,
        height: 15.6,
    },
    Model {
        mesh: "vegetation\\big\\trees\\pine_aleppo_custom_2\\lod0.mesh",
        length: 0.0,
        height: 18.6,
    },
    Model {
        mesh: "vegetation\\big\\trees\\pine_aleppo_nords\\pine_aleppo_nords_lod0.mesh",
        length: 0.0,
        height: 15.5,
    },
];
/// Stone pines.
const STONE_PINES: [Model; 2] = [
    Model {
        mesh: "vegetation\\big\\trees\\stonepine\\stonepine_1_lod0.mesh",
        length: 0.0,
        height: 17.5,
    },
    Model {
        mesh: "vegetation\\big\\trees\\stonepine\\stonepine_02_lod0.mesh",
        length: 0.0,
        height: 20.2,
    },
];
/// Cypresses.
const CYPRESSES: [Model; 1] = [Model {
    mesh: "vegetation\\big\\trees\\laguna_cypress\\lagunacypress_01_lod0.mesh",
    length: 0.0,
    height: 9.6,
}];
/// Beeches, a plane, a birch, a poplar and a maple.
const BROADLEAVES: [Model; 6] = [
    Model {
        mesh: "vegetation\\big\\trees\\beech_10\\var1\\beech_10_1_lod0.mesh",
        length: 0.0,
        height: 10.8,
    },
    Model {
        mesh: "vegetation\\big\\trees\\beech_10\\var2\\beech_10_2_lod0.mesh",
        length: 0.0,
        height: 11.0,
    },
    Model {
        mesh: "vegetation\\big\\trees\\plane_london_custom_1\\lod0.mesh",
        length: 0.0,
        height: 14.4,
    },
    Model {
        mesh: "vegetation\\big\\trees\\birch_custom_2\\lod0.mesh",
        length: 0.0,
        height: 8.8,
    },
    Model {
        mesh: "vegetation\\big\\trees\\poplar_custom_1\\lod0.mesh",
        length: 0.0,
        height: 16.5,
    },
    Model {
        mesh: "vegetation\\big\\trees\\maple_red_custom_1\\lod0.mesh",
        length: 0.0,
        height: 10.4,
    },
];
/// Spruces.
const FIRS: [Model; 2] = [
    Model {
        mesh: "vegetation\\big\\trees\\spruce_norway_custom_1\\lod0.mesh",
        length: 0.0,
        height: 21.4,
    },
    Model {
        mesh: "vegetation\\big\\trees\\spruce_norway_custom_2\\lod0.mesh",
        length: 0.0,
        height: 20.6,
    },
];
/// The game's inflatable start arch: its mesh and the width between its feet (along its x).
/// Fences and hedges. The wooden fence and the post-and-wire fence run along their local z, centred;
/// the hedge along its local x, from 4.86 m behind its origin to 0.28 m in front.
const WOOD_FENCE: Model = Model {
    mesh: "props\\barriers\\modular_wood_fence\\fence013_lod0.mesh",
    length: 5.8,
    height: 1.55,
};
const WIRE_FENCE: Model = Model {
    mesh: "props\\poles_fences\\eifel\\pole_evenly_0.mesh",
    length: 5.43,
    height: 2.79,
};
const HEDGE: Model = Model {
    mesh: "vegetation\\mid\\garden\\hedge\\hedge_mid_lod0.mesh",
    length: 5.14,
    height: 1.33,
};
const HEDGE_BEHIND_M: f32 = 4.86;

const MARKER_POST: Model = Model {
    mesh: "props\\markerpost\\markerpost_lod0.mesh",
    length: 0.0,
    height: 1.01,
};
const MIRROR: Model = Model {
    mesh: "props\\general_roads_props\\mirror_pole\\mirror_pole_lod_0.mesh",
    length: 0.0,
    height: 2.41,
};
/// Its arm reaches 1.3 m along its local -x.
const LAMP: Model = Model {
    mesh: "props\\general_roads_props\\street_lamps\\eifel\\common_1\\lamp_post_a_lod0.mesh",
    length: 0.0,
    height: 6.39,
};
const ROCKS: [Model; 5] = [
    Model {
        mesh: "props\\rocks-stones\\boulder_1\\boulder_1_lod0.mesh",
        length: 0.0,
        height: 1.39,
    },
    Model {
        mesh: "props\\rocks-stones\\boulder_3\\boulder_3_lod0.mesh",
        length: 0.0,
        height: 1.05,
    },
    Model {
        mesh: "props\\rocks-stones\\boulder_5\\boulder_5_lod0.mesh",
        length: 0.0,
        height: 0.40,
    },
    Model {
        mesh: "props\\rocks-stones\\rock_medium_04\\rock_medium_04_lod0.mesh",
        length: 0.0,
        height: 0.48,
    },
    Model {
        mesh: "props\\rocks-stones\\nature_rock_boulder\\nature_rock_boulder_lod0.mesh",
        length: 0.0,
        height: 1.06,
    },
];
const SHRUB_FOREST: Model = Model {
    mesh: "vegetation\\mid\\shrub_forest_1\\var1.mesh",
    length: 0.0,
    height: 0.96,
};
const SHRUB_SMALL: Model = Model {
    mesh: "vegetation\\mid\\shrub_forest_2\\var10.mesh",
    length: 0.0,
    height: 0.70,
};
const SHRUB_TALL: Model = Model {
    mesh: "vegetation\\mid\\shrub\\shrub_04_lod0.mesh",
    length: 0.0,
    height: 2.81,
};
const DRY_SHRUB: Model = Model {
    mesh: "vegetation\\mid\\desert_cotton\\desert_shrub_1.mesh",
    length: 0.0,
    height: 1.15,
};
const SALTBUSH: Model = Model {
    mesh: "vegetation\\low\\plants\\saltbush\\var1\\export\\var1_lod0.mesh",
    length: 0.0,
    height: 2.43,
};
const YUCCA: Model = Model {
    mesh: "vegetation\\mid\\yucca\\yucca_lod0.mesh",
    length: 0.0,
    height: 1.54,
};
const DWARF_PALM: Model = Model {
    mesh: "vegetation\\mid\\palm_1\\var1\\var1_lod0.mesh",
    length: 0.0,
    height: 1.61,
};
/// Shrubs by region: dry scrub, succulents and dwarf palms on the Canaries' coasts; scrub and
/// bushes around the Mediterranean; forest shrubs elsewhere. The tall ones are drawn at their own
/// height rather than the size asked.
fn shrub_models(flora: gt_mesh::flora::Flora) -> &'static [&'static Model] {
    use gt_mesh::flora::Flora;
    match flora {
        Flora::Canary => &[&DRY_SHRUB, &SALTBUSH, &YUCCA, &DWARF_PALM, &SHRUB_SMALL],
        Flora::Mediterranean => &[&SHRUB_FOREST, &SHRUB_SMALL, &DRY_SHRUB, &SHRUB_TALL],
        Flora::Temperate => &[&SHRUB_FOREST, &SHRUB_SMALL, &SHRUB_TALL],
    }
}

const ARCH: &str = "content\\tracks\\common_assets\\meshes\\props\\inflatable_arc\\inflatable_arc_free.mesh";
const ARCH_WIDTH_M: f32 = 10.5;
/// Props are grouped into instance sets by squares of this side, so the game can cull them.
const PROP_CELL_M: f32 = 250.0;
/// Our walls are 1.2 m tall; the game's stone wall is cut down to that.
const WALL_HEIGHT_M: f32 = 1.2;

/// One instance: position (game axes), rotation (degrees about x, y, z), scale.
type Instance = ([f32; 3], [f32; 3], [f32; 3]);

/// The models a kind of tree is drawn with.
fn tree_models(t: gt_mesh::flora::TreeType) -> &'static [Model] {
    use gt_mesh::flora::TreeType;
    match t {
        TreeType::Palm => &PALMS,
        TreeType::Pine => &PINES,
        TreeType::StonePine => &STONE_PINES,
        TreeType::Cypress => &CYPRESSES,
        TreeType::Broadleaf => &BROADLEAVES,
        TreeType::Fir => &FIRS,
    }
}

/// The game's models for our props, as instance sets keyed by model and square. Trees are chosen
/// for region `flora` by the height above the sea they stand at (their height plus `h_ref`).
fn instances(
    props: &[gt_mesh::props::Prop],
    flora: gt_mesh::flora::Flora,
    h_ref: f64,
) -> std::collections::BTreeMap<(&'static str, i64, i64), Vec<Instance>> {
    use gt_mesh::props::PropKind;
    let mut sets: std::collections::BTreeMap<(&'static str, i64, i64), Vec<Instance>> = Default::default();
    for (k, p) in props.iter().enumerate() {
        let pos = axes(p.pos);
        let cell = (
            (p.pos[0] / PROP_CELL_M).floor() as i64,
            (p.pos[1] / PROP_CELL_M).floor() as i64,
        );
        // A model laid along its local x turns by atan2(-dz, dx) about y to run along (dx, dz).
        let dir = axes([p.heading.cos(), p.heading.sin(), 0.0]);
        let along = (-dir[2]).atan2(dir[0]).to_degrees();
        let mut put = |m: &Model, at: [f32; 3], rot: f32, scale: [f32; 3]| {
            sets.entry((m.mesh, cell.0, cell.1))
                .or_default()
                .push((at, [0.0, rot, 0.0], scale));
        };
        match p.kind {
            PropKind::Guardrail => {
                put(&GUARDRAIL, pos, along, [p.length / GUARDRAIL.length, 1.0, 1.0]);
                put(&GUARDRAIL_POST, pos, along, [1.0; 3]);
            }
            PropKind::StoneWall => {
                let h = WALL_HEIGHT_M / STONE_WALL.height;
                // Centred on the section (the model's origin is its middle), its foot a little sunk.
                let mid = [
                    pos[0] + dir[0] * p.length / 2.0,
                    pos[1] - 0.2,
                    pos[2] + dir[2] * p.length / 2.0,
                ];
                put(&STONE_WALL, mid, along, [p.length / STONE_WALL.length * 1.02, h, 0.6]);
            }
            PropKind::WoodFence | PropKind::WireFence => {
                // Centred on the section, its local z along it.
                let (m, height) = if p.kind == PropKind::WoodFence {
                    (&WOOD_FENCE, gt_mesh::barriers::WOOD_FENCE_HEIGHT as f32)
                } else {
                    (&WIRE_FENCE, gt_mesh::barriers::WIRE_FENCE_HEIGHT as f32)
                };
                let mid = [
                    pos[0] + dir[0] * p.length / 2.0,
                    pos[1],
                    pos[2] + dir[2] * p.length / 2.0,
                ];
                let face = dir[0].atan2(dir[2]).to_degrees();
                put(m, mid, face, [1.0, height / m.height, p.length / m.length * 1.02]);
            }
            PropKind::Hedge => {
                // Its origin near one end: put where the section's far end lies, so it reaches back
                // to the near one.
                let s = p.length / HEDGE.length * 1.02;
                let reach = HEDGE_BEHIND_M * s;
                let at = [pos[0] + dir[0] * reach, pos[1] - 0.1, pos[2] + dir[2] * reach];
                let h = gt_mesh::barriers::HEDGE_HEIGHT as f32 / HEDGE.height;
                put(&HEDGE, at, along, [s, h, 1.0]);
            }
            PropKind::Stop | PropKind::GiveWay | PropKind::BendLeft | PropKind::BendRight => {
                // The game's sign faces its local +z: turned so that looks along `heading`.
                let face = dir[0].atan2(dir[2]).to_degrees();
                let m = match p.kind {
                    PropKind::Stop => &STOP_SIGN,
                    PropKind::GiveWay => &GIVE_WAY_SIGN,
                    PropKind::BendLeft => &BEND_LEFT_SIGN,
                    _ => &BEND_RIGHT_SIGN,
                };
                put(m, pos, face, [1.0; 3]);
            }
            PropKind::Tree => {
                let models = tree_models(gt_mesh::flora::tree_at(flora, p.pos[2] as f64 + h_ref, k));
                let m = &models[(k / 7) % models.len()];
                let s = p.length / m.height;
                put(m, [pos[0], pos[1] - 0.2, pos[2]], p.heading.to_degrees(), [s; 3]);
            }
            PropKind::MarkerPost | PropKind::Mirror => {
                let face = dir[0].atan2(dir[2]).to_degrees();
                let m = if p.kind == PropKind::Mirror {
                    &MIRROR
                } else {
                    &MARKER_POST
                };
                put(m, pos, face, [1.0; 3]);
            }
            PropKind::Lamp => put(&LAMP, pos, along, [1.0; 3]),
            PropKind::Rock => {
                // The model nearest the size asked, scaled to it; half its foot in the ground.
                let m = ROCKS
                    .iter()
                    .min_by(|a, b| (a.height - p.length).abs().total_cmp(&(b.height - p.length).abs()))
                    .unwrap_or(&ROCKS[0]);
                let s = p.length / m.height;
                put(
                    m,
                    [pos[0], pos[1] - 0.1 * p.length, pos[2]],
                    p.heading.to_degrees(),
                    [s; 3],
                );
            }
            PropKind::Shrub => {
                let models = shrub_models(flora);
                let m = models[k % models.len()];
                let s = if m.height > 2.0 { 1.0 } else { p.length / m.height };
                put(m, [pos[0], pos[1] - 0.05, pos[2]], p.heading.to_degrees(), [s; 3]);
            }
        }
    }
    sets
}

/// Plain colours, as the other exporters draw them: three facades, the roofs and the road paint.
const COLOURS: [(&str, [u8; 3]); 5] = [
    ("facade_0", [219, 212, 196]),
    ("facade_1", [214, 196, 161]),
    ("facade_2", [199, 161, 110]),
    ("roof", [128, 122, 115]),
    ("paint", [226, 226, 219]),
];

fn colour_material(root: &str, name: &str) -> String {
    format!("{root}\\materials\\{name}.material")
}

/// A bank's material, by its tint rounded to 16 levels a channel (so banks share them).
fn bank_material(root: &str, tint: [u8; 3]) -> String {
    let q = tint.map(|c| c >> 4);
    format!("{root}\\materials\\bank_{:x}{:x}{:x}.material", q[0], q[1], q[2])
}

/// A bank's material data: the game's sand, whole, projected from the world on every side instead
/// of through the UVs (draped from above, they streak down a slope), in the photo's colour there.
fn bank_material_data(tint: [u8; 3], base: &Value) -> Value {
    let mut m = base.clone();
    if let Some(o) = m.as_object_mut() {
        o.remove("baseMaterialPath");
    }
    // The rounded colour, from sRGB to linear, brightened for the sand's own pale texture under it.
    let lin = |c: u8| {
        let v = ((c >> 4) as f32 * 16.0 + 8.0) / 255.0;
        let l = if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        };
        (l * 1.3).min(1.0)
    };
    let f = |v: f32| json!({ "asFloat": v });
    for (k, v) in [
        (
            "Base_Basecolor",
            json!({ "asVector4": { "x": lin(tint[0]), "y": lin(tint[1]), "z": lin(tint[2]), "w": 1.0 } }),
        ),
        ("Base_Triplanar", f(1.0)),
        ("Base_WorldAlign", f(1.0)),
        (
            "Base_TriplanarScale",
            json!({ "asVector3": { "x": 0.5, "y": 0.5, "z": 0.5 } }),
        ),
    ] {
        m["variables"][k] = v;
    }
    m
}

fn ortho_material(root: &str, i: usize) -> String {
    format!("{root}\\materials\\ortho_{i:03}.material")
}

/// The game's own plain textured material our photos and colours stand on.
pub const PHOTO_BASE: &str = "content\\tracks\\common_assets\\materials\\tyrebarriers.material";

/// An orthophoto's (or a colour's) material: the game's tyre-barrier material (a plain
/// `UberMaterial`) with our image for colour, no normal, roughness or occlusion maps, matt, UVs as
/// given. With `base`, that material as the game has it (JSON), the result is a whole material of
/// its own, as the game's track materials are; the game streams the textures of those in full,
/// while those a derived material only swaps in stayed at their smallest mips. Without, a thin one
/// standing on the game's.
fn ortho_material_data(texture: &str, base: Option<&Value>) -> Value {
    let f = |v: f32| json!({ "asFloat": v });
    let vars = json!({
        "Base_HasBaseColorMap": f(1.0), "Base_HasNormalMap": f(0.0), "Base_HasRoughnessMap": f(0.0),
        "Base_HasAmbientOcclusionMap": f(0.0), "Base_Roughness": f(0.92), "Base_Metalness": f(0.0),
        "Base_Reflectance": f(0.35), "Base_MicroShadows": f(0.0),
        "Base_UVscale": { "asVector2": { "x": 1.0, "y": 1.0 } },
        // White, as the game's ground material has it: the image's colour as it is.
        "Base_Basecolor": { "asVector4": { "x": 1.0, "y": 1.0, "z": 1.0, "w": 1.0 } },
    });
    if let Some(base) = base {
        let mut m = base.clone();
        let res = m["resources"].as_object_mut().map(std::mem::take).unwrap_or_default();
        let res: serde_json::Map<String, Value> = res
            .into_iter()
            .map(|(k, v)| if k.starts_with("Base_") { (k, json!({})) } else { (k, v) })
            .collect();
        m["resources"] = Value::Object(res);
        m["resources"]["Base_BaseColorMap"] = json!({ "texture": texture });
        for (k, v) in vars.as_object().expect("an object") {
            m["variables"][k] = v.clone();
        }
        if let Some(o) = m.as_object_mut() {
            o.remove("baseMaterialPath");
        }
        return m;
    }
    let overrides: serde_json::Map<String, Value> = vars
        .as_object()
        .expect("an object")
        .keys()
        .map(|k| (k.clone(), json!(true)))
        .collect();
    json!({
        "materialType": "UberMaterial",
        "baseMaterialPath": PHOTO_BASE,
        "resources": { "Base_BaseColorMap": { "texture": texture } },
        "overrideResources": { "Base_BaseColorMap": true },
        "variables": vars,
        "overrideVariables": overrides,
    })
}

/// The game's sand: a neutral ground with world-projected gravel for detail up close.
pub const GROUND_BASE: &str = "content\\tracks\\common_assets\\materials\\sand.material";

/// A ground photo's material: the game's [`GROUND_BASE`], whole, with the photo as its base
/// colour (UVs as given; the sand's own base maps off) and the game's world-projected gravel layer
/// over it, modulated by the base, so the detail that stays sharp up close takes the photo's
/// colours. A photo alone, seen nearly edge-on from a driver's seat, blurs however it's loaded.
/// (The arrangement, a UV base under world-projected detail layers with `Modulation_*BaseColor`
/// on, is how converted tracks build their ground.)
fn ground_photo_material_data(texture: &str, base: &Value) -> Value {
    let mut m = base.clone();
    if let Some(o) = m.as_object_mut() {
        o.remove("baseMaterialPath");
    }
    m["resources"]["Base_BaseColorMap"] = json!({ "texture": texture });
    for k in ["Base_NormalMap", "Base_AmbientOcclusionMap", "Base_RoughnessMap"] {
        m["resources"][k] = json!({});
    }
    let f = |v: f32| json!({ "asFloat": v });
    let white = json!({ "asVector4": { "x": 1.0, "y": 1.0, "z": 1.0, "w": 1.0 } });
    for (k, v) in [
        ("Base_Basecolor", white.clone()),
        ("Base_HasBaseColorMap", f(1.0)),
        ("Base_HasNormalMap", f(0.0)),
        ("Base_HasAmbientOcclusionMap", f(0.0)),
        ("Base_HasRoughnessMap", f(0.0)),
        ("Base_UVscale", json!({ "asVector2": { "x": 1.0, "y": 1.0 } })),
        ("Base_UVchannel", f(0.0)),
        ("Red_Basecolor", white),
        ("Modulation_BaseBaseColor", f(1.0)),
        ("Modulation_RedBaseColor", f(1.0)),
    ] {
        m["variables"][k] = v;
    }
    m
}

/// The game's road material, [`ASPHALT_BASE`].
pub const ASPHALT_BASE: &str = "content\\tracks\\common_assets\\materials\\asphalt_old.material";

/// The game's materials ours are copied from: [`PHOTO_BASE`] for photos and colours,
/// [`GROUND_BASE`] for the ground and [`ASPHALT_BASE`] for the road. Any of them missing, ours
/// fall back to thin materials standing on the game's.
#[derive(Debug, Clone, Default)]
pub struct Bases {
    pub photo: Option<Value>,
    pub ground: Option<Value>,
    pub asphalt: Option<Value>,
}

/// Our asphalt: the game's [`ASPHALT_BASE`], whole, without its green layer: old tyre marks and
/// dirt, read along a second set of UVs our roads don't have. Our vertex colours are all white, so
/// every layer shows at full strength, and that one is the likely source of the reddish-brown
/// patches seen on our roads.
fn asphalt_material_data(base: &Value) -> Value {
    let mut m = base.clone();
    if let Some(o) = m.as_object_mut() {
        o.remove("baseMaterialPath");
    }
    m["variables"]["Green_Enable"] = json!({ "asFloat": 0.0 });
    m
}

/// A package's files and what lists it in the game.
pub struct Package {
    pub id: String,
    pub files: Vec<(String, Vec<u8>)>,
    pub registration: Registration,
}

/// What the registry needs of one track, kept beside its package so the registry can be rebuilt
/// from every installed track.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Registration {
    pub id: String,
    pub name: String,
    pub nation: String,
    pub lat: f64,
    pub lon: f64,
    pub layouts: Vec<LayoutRegistration>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LayoutRegistration {
    /// As shown in menus: Forward, Reverse.
    pub name: String,
    /// The file stem: forward, reverse.
    pub stem: String,
    pub length_m: i32,
    pub grid: i32,
    /// Places cars on the minimap (registrations from before it had one lack it).
    #[serde(default)]
    pub image: Option<crate::menu::LayoutImage>,
}

fn root(id: &str) -> String {
    format!("content\\tracks\\{id}")
}

/// Three-letter country code the game shows; the country as named in OSM, in a few languages.
pub fn nation(country: &str) -> String {
    let c = country.to_lowercase();
    let known = [
        (["spain", "españa", "espanya"].as_slice(), "ESP"),
        (&["portugal"], "PRT"),
        (&["france"], "FRA"),
        (&["italy", "italia"], "ITA"),
        (&["germany", "deutschland"], "DEU"),
        (&["united kingdom", "uk"], "GBR"),
        (&["united states", "usa"], "USA"),
        (&["austria", "österreich"], "AUT"),
        (&["switzerland", "schweiz", "suisse"], "CHE"),
        (&["andorra"], "AND"),
    ];
    for (names, code) in known {
        if names.contains(&c.as_str()) {
            return code.into();
        }
    }
    let code: String = country.chars().filter(|c| c.is_ascii_alphabetic()).take(3).collect();
    if code.len() == 3 {
        code.to_uppercase()
    } else {
        String::new()
    }
}

/// The country code from the name, else from where the track is (rough boxes, for the countries
/// the data sources serve best), else the game's own default for its internal scenes.
pub fn nation_of(country: &str, lat: f64, lon: f64) -> String {
    let named = nation(country);
    if !named.is_empty() {
        return named;
    }
    let boxes = [
        ("ESP", 27.5, 29.5, -18.3, -13.3), // Canary Islands
        ("ESP", 38.6, 40.1, 1.1, 4.4),     // Balearic Islands
        ("PRT", 36.9, 42.2, -9.6, -7.4),
        ("ESP", 36.0, 43.8, -9.4, 3.4),
        ("FRA", 42.3, 51.1, -4.8, 8.2),
        ("ITA", 36.6, 47.1, 6.6, 18.6),
        ("GBR", 49.9, 58.7, -8.2, 1.8),
        ("DEU", 47.3, 55.1, 5.9, 15.0),
    ];
    boxes
        .iter()
        .find(|(_, la0, la1, lo0, lo1)| (*la0..=*la1).contains(&lat) && (*lo0..=*lo1).contains(&lon))
        .map_or("ITA", |b| b.0)
        .into()
}

fn v3(p: [f32; 3]) -> Value {
    json!({ "x": p[0], "y": p[1], "z": p[2] })
}

/// Heading in degrees about y, as the game stores it: atan2(x, z) of the forward vector.
fn yaw(forward_neutral: [f32; 3]) -> f32 {
    let f = axes(forward_neutral);
    f[0].atan2(f[2]).to_degrees()
}

fn transform(pos: [f32; 3], yaw_deg: f32) -> Value {
    json!({ "position": v3(pos), "rotation": { "x": 0.0, "y": yaw_deg, "z": 0.0 },
            "scale": { "x": 1.0, "y": 1.0, "z": 1.0 } })
}

fn identity() -> Value {
    transform([0.0; 3], 0.0)
}

/// Per-vertex tangents from the UVs (w: handedness), for normal-mapped materials.
fn tangents(m: &Mesh, pos: &[[f32; 3]], nrm: &[[f32; 3]]) -> Vec<[f32; 4]> {
    let n = pos.len();
    let (mut t, mut b) = (vec![[0f32; 3]; n], vec![[0f32; 3]; n]);
    let sub = |a: [f32; 3], c: [f32; 3]| [a[0] - c[0], a[1] - c[1], a[2] - c[2]];
    for tri in &m.triangles {
        let [i, j, k] = tri.map(|v| v as usize);
        let (e1, e2) = (sub(pos[j], pos[i]), sub(pos[k], pos[i]));
        let (du1, dv1) = (m.uvs[j][0] - m.uvs[i][0], m.uvs[j][1] - m.uvs[i][1]);
        let (du2, dv2) = (m.uvs[k][0] - m.uvs[i][0], m.uvs[k][1] - m.uvs[i][1]);
        let det = du1 * dv2 - du2 * dv1;
        if det.abs() < 1e-12 {
            continue;
        }
        let r = 1.0 / det;
        let tt = [0, 1, 2].map(|a| (e1[a] * dv2 - e2[a] * dv1) * r);
        let bb = [0, 1, 2].map(|a| (e2[a] * du1 - e1[a] * du2) * r);
        for v in [i, j, k] {
            for a in 0..3 {
                t[v][a] += tt[a];
                b[v][a] += bb[a];
            }
        }
    }
    (0..n)
        .map(|v| {
            let nn = nrm[v];
            let dot = |a: [f32; 3], c: [f32; 3]| a[0] * c[0] + a[1] * c[1] + a[2] * c[2];
            // Gram-Schmidt against the normal; any perpendicular if the UVs gave nothing.
            let mut tv = t[v];
            let d = dot(tv, nn);
            tv = [tv[0] - nn[0] * d, tv[1] - nn[1] * d, tv[2] - nn[2] * d];
            let mut len = dot(tv, tv).sqrt();
            if len < 1e-6 {
                tv = if nn[0].abs() < 0.9 {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 0.0, 1.0]
                };
                let d = dot(tv, nn);
                tv = [tv[0] - nn[0] * d, tv[1] - nn[1] * d, tv[2] - nn[2] * d];
                len = dot(tv, tv).sqrt().max(1e-6);
            }
            let tv = tv.map(|c| c / len);
            let cross = [
                nn[1] * tv[2] - nn[2] * tv[1],
                nn[2] * tv[0] - nn[0] * tv[2],
                nn[0] * tv[1] - nn[1] * tv[0],
            ];
            let w = if dot(cross, b[v]) < 0.0 { -1.0 } else { 1.0 };
            [tv[0], tv[1], tv[2], w]
        })
        .collect()
}

/// A neutral mesh as a `MeshData`, in the game's axes, and its bounds.
fn mesh_data(m: &Mesh, material: &str, visible: bool) -> (Value, [f32; 3], [f32; 3]) {
    let pos: Vec<[f32; 3]> = m.positions.iter().map(|p| axes(*p)).collect();
    let nrm: Vec<[f32; 3]> = m.normals.iter().map(|p| axes(*p)).collect();
    let tan = tangents(m, &pos, &nrm);
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &pos {
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    let flat = |v: &[[f32; 3]]| v.iter().flatten().copied().collect::<Vec<f32>>();
    let uv: Vec<f32> = m.uvs.iter().flatten().copied().collect();
    let indices: Vec<u32> = m.triangles.iter().flatten().copied().collect();
    let lod = json!({
        "castShadows": m.cast_shadows && visible,
        "batches": [{ "name": m.name, "startIndex": 0, "indexCount": indices.len(), "material": material }],
        "positions": flat(&pos),
        "normals": flat(&nrm),
        "tangents": tan.iter().flatten().copied().collect::<Vec<f32>>(),
        // White: no baked occlusion.
        "colors": vec![1.0f32; pos.len() * 4],
        "texcoords": uv,
        "texcoords1": uv,
        "indices": indices,
        "boundsMin": v3(lo),
        "boundsMax": v3(hi),
    });
    let mut data = json!({
        "isVisible": visible,
        "isRenderable": visible,
        "lods": [lod],
        "boundsMin": v3(lo),
        "boundsMax": v3(hi),
        "useFullPrecisionUvs": true,
    });
    if let Some(d) = m.view_distance {
        data["lodOut"] = json!(d);
    }
    if m.kind == Kind::Road {
        data["type"] = json!("MeshType_Road");
    }
    (data, lo, hi)
}

fn actor(name: &str, seed: &str, tags: &[&str], transform: Value, actor: Value) -> Value {
    json!({
        "name": name, "enabled": true, "tags": tags, "transform": transform,
        "guid": guid(seed), "bounds": { "activeDistance": 250.0 }, "actor": actor,
    })
}

/// A spline actor through `points` (game axes).
fn spline(id: &str, name: &str, tags: &[&str], points: &[[f32; 3]]) -> Value {
    let nodes: Vec<Value> = points
        .iter()
        .map(|p| json!({ "transform": transform(*p, 0.0), "nextAnchor": {}, "previousAnchor": {} }))
        .collect();
    let mut a = actor(
        name,
        &format!("{id}:spline:{name}"),
        tags,
        identity(),
        json!({ "spline": { "data": { "isClosed": false, "nodes": nodes }, "color": { "x": 1.0, "w": 1.0 } } }),
    );
    a["activeDistanceOverride"] = json!(100000.0);
    a
}

/// The pose `off` metres left of the road at `s`, on the road surface, in game axes.
fn side_point(v: &Variant, t: &Track, s: f64, off: f64) -> [f32; 3] {
    axes(gt_track::layout::pose(&v.profile, t.h_ref, s, off, 0.0).pos)
}

/// A line across the road at a gate: a thin quad from the left post to the right one, `depth`
/// metres deep along the road.
fn gate_quad(gate: &[Pose; 2], depth: f32) -> Value {
    let (l, r) = (axes(gate[0].pos), axes(gate[1].pos));
    let f = axes(gate[0].forward);
    let ahead = |p: [f32; 3]| [p[0] + f[0] * depth, p[1] + f[1] * depth, p[2] + f[2] * depth];
    let pt = |p: [f32; 3]| json!({ "position": v3(p), "rotation": {}, "scale": { "x": 1.0, "y": 1.0, "z": 1.0 } });
    json!({ "points": [pt(l), pt(r), pt(ahead(r)), pt(ahead(l))], "renderHeight": 1.0, "color": { "x": 1.0, "w": 1.0 } })
}

impl Package {
    /// `bases`: the game's own materials ours are copied from, where they could be read.
    pub fn build(t: &Track, schemas: &Schemas, bases: &Bases) -> Result<Self> {
        let (photo_base, ground_base) = (bases.photo.as_ref(), bases.ground.as_ref());
        let id = &t.id;
        let root = root(id);
        let enc = |name: &str, v: Value| -> Result<Vec<u8>> { schemas.encode(name, v) };
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();

        // Materials: thin ones of our own, each standing on one of the game's.
        for (base, kind) in [ASPHALT, GRASS, SAND] {
            let path = format!("{root}\\materials\\{base}.material");
            let data = match &bases.asphalt {
                Some(a) if base == ASPHALT.0 => asphalt_material_data(a),
                _ => json!({
                    "materialType": kind,
                    "baseMaterialPath": format!("content\\tracks\\common_assets\\materials\\{base}.material"),
                }),
            };
            files.push((path, enc("MaterialData", data)?));
        }

        // Orthophotos: a texture each, and a material standing on one of the game's plain textured
        // ones with our image as its colour and its other maps turned off.
        // Photos on the ground: the game's ground detail, tinted by them (when the game's material
        // could be read); other images (the sign atlas) plain.
        let on_ground: std::collections::HashSet<usize> = t
            .meshes
            .iter()
            .filter(|m| m.kind == Kind::Terrain)
            .filter_map(|m| m.image)
            .collect();
        for (i, img) in t.images.iter().enumerate() {
            let tex = format!("{root}\\textures\\ortho_{i:03}.texture");
            let (meta, mips) = crate::texture::bc1_whole(img);
            files.push((tex.clone(), enc("TextureMetadata", meta)?));
            files.push((format!("{tex}mips"), mips));
            files.push((
                ortho_material(&root, i),
                enc(
                    "MaterialData",
                    match ground_base.filter(|_| on_ground.contains(&i)) {
                        Some(g) => ground_photo_material_data(&tex, g),
                        None => ortho_material_data(&tex, photo_base),
                    },
                )?,
            ));
        }

        // Plain colours for buildings and paint: a small texture each, on the same material as the photos.
        for (name, rgb) in COLOURS {
            let tex = format!("{root}\\textures\\{name}.texture");
            let mut img = gt_mesh::image::Image::new(16, 16);
            for y in 0..16 {
                for x in 0..16 {
                    img.put(x, y, [rgb[0], rgb[1], rgb[2], 255]);
                }
            }
            let (meta, mips) = crate::texture::bc1(&img);
            files.push((tex.clone(), enc("TextureMetadata", meta)?));
            files.push((format!("{tex}mips"), mips));
            files.push((
                colour_material(&root, name),
                enc("MaterialData", ortho_material_data(&tex, photo_base))?,
            ));
        }

        // Banks: one material for each colour they come in.
        let mut tints: std::collections::BTreeSet<[u8; 3]> = t
            .meshes
            .iter()
            .filter(|m| m.kind == Kind::Terrain && m.image.is_none())
            .filter_map(|m| m.tint.map(|c| c.map(|v| v & 0xf0)))
            .collect();
        // Concrete is a bank's material too, in grey.
        if t.meshes.iter().any(|m| m.kind == Kind::Structure) {
            tints.insert(CONCRETE_TINT.map(|v| v & 0xf0));
        }
        if let Some(g) = ground_base {
            for c in &tints {
                files.push((
                    bank_material(&root, *c),
                    enc("MaterialData", bank_material_data(*c, g))?,
                ));
            }
        }

        // Meshes and their actors.
        let mut actors = Vec::new();
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for m in &t.meshes {
            let Some((base, surface, visible)) = look(m) else {
                continue;
            };
            if m.triangles.is_empty() {
                continue;
            }
            let material = match (m.kind, m.image) {
                (_, Some(i)) => ortho_material(&root, i),
                // Facades in their colours, roofs in theirs (the game's sand made them all alike).
                (Kind::Building, None) => colour_material(&root, &format!("facade_{}", m.style.min(2))),
                (Kind::Roof, None) => colour_material(&root, "roof"),
                (Kind::Marking, None) => colour_material(&root, "paint"),
                (Kind::Terrain, None) if ground_base.is_some() && m.tint.is_some() => {
                    bank_material(&root, m.tint.unwrap_or_default())
                }
                (Kind::Structure, None) if ground_base.is_some() => bank_material(&root, CONCRETE_TINT),
                _ => format!("{root}\\materials\\{}.material", base.0),
            };
            let (data, mlo, mhi) = mesh_data(m, &material, visible);
            for a in 0..3 {
                lo[a] = lo[a].min(mlo[a]);
                hi[a] = hi[a].max(mhi[a]);
            }
            let path = format!("{root}\\static_mesh\\{}.mesh", m.name);
            files.push((path.clone(), enc("MeshData", data)?));
            let mut sm = json!({ "mesh_path": path });
            if let Some(s) = surface {
                sm["surface_id"] = json!(s);
                sm["collider"] = json!({});
                if !visible {
                    sm["physics_only"] = json!(true);
                }
            }
            let mut a = actor(
                &m.name,
                &format!("{id}:mesh:{}", m.name),
                &["SMesh"],
                identity(),
                json!({ "static_mesh": sm }),
            );
            a["bounds"] = json!({ "activeDistance": 250.0, "boundsMin": { "x": mlo[0], "y": mlo[2] },
                                  "boundsMax": { "x": mhi[0], "y": mhi[2] } });
            a["activeDistanceOverride"] = json!(100000.0);
            actors.push(a);
        }
        // The game's own guardrails, walls and pines where ours stand (ours stay, unseen, for
        // collision).
        for ((mesh, cx, cz), set) in instances(&t.props, gt_mesh::flora::flora(t.meta.lat, t.meta.lon), t.h_ref) {
            let flat = |f: fn(&Instance) -> [f32; 3]| set.iter().flat_map(f).collect::<Vec<f32>>();
            let name = format!(
                "{}_{cx}_{cz}",
                mesh.rsplit('\\').next().unwrap_or(mesh).trim_end_matches(".mesh")
            );
            let (mut plo, mut phi) = ([f32::MAX; 2], [f32::MIN; 2]);
            for (p, _, _) in &set {
                plo = [plo[0].min(p[0]), plo[1].min(p[2])];
                phi = [phi[0].max(p[0]), phi[1].max(p[2])];
            }
            let mut a = actor(
                &name,
                &format!("{id}:props:{name}"),
                &["ISMesh"],
                identity(),
                json!({ "instanced_static_mesh": {
                    "mesh_path": format!("{PROPS}\\{mesh}"),
                    "instance_set": { "positions": flat(|i| i.0), "rotations": flat(|i| i.1), "scales": flat(|i| i.2) },
                } }),
            );
            a["bounds"] = json!({ "activeDistance": 250.0, "boundsMin": { "x": plo[0] - 20.0, "y": plo[1] - 20.0 },
                                  "boundsMax": { "x": phi[0] + 20.0, "y": phi[1] + 20.0 } });
            a["activeDistanceOverride"] = json!(100000.0);
            actors.push(a);
        }
        let center = [0, 1, 2].map(|a| (lo[a] + hi[a]) / 2.0);
        let span = [0, 1, 2].map(|a| (hi[a] - lo[a]).max(200.0));

        let mut info = actor(
            "Track Info",
            &format!("{id}:info"),
            &["Track Info"],
            identity(),
            json!({ "track_info": { "sceneInfo": {
                "displayName": t.meta.name, "trackType": "SceneTrackTypeEnum_Circuit",
                "coordinates": { "latitude": t.meta.lat, "longitude": t.meta.lon } } } }),
        );
        info["activeDistanceOverride"] = json!(100000.0);
        actors.push(info);
        let mut surf = actor(
            "Track Surfaces",
            &format!("{id}:surfaces"),
            &["Surface Def"],
            identity(),
            json!({ "surfaces": { "SurfaceDefinitionData": surfaces() } }),
        );
        surf["activeDistanceOverride"] = json!(100000.0);
        actors.push(surf);
        let gi_scale = [span[0] * 0.6, span[1] * 1.5, span[2] * 0.6];
        let mut gi = actor(
            "Global Illumination Bounds",
            &format!("{id}:macro_gi"),
            &["Macro Irradiance Volume"],
            json!({ "position": v3(center), "rotation": {}, "scale": v3(gi_scale) }),
            json!({ "macro_irradiance_volume": {} }),
        );
        gi["activeDistanceOverride"] = json!(100000.0);
        actors.push(gi);

        // Each variant: layout splines, spawn points, timing lines, A-to-B lines, AI line.
        let mut layouts = Vec::new();
        // The cards' picture: the whole stage, the same for every layout.
        let card = {
            let trees: Vec<[f32; 4]> = t
                .props
                .iter()
                .filter(|q| q.kind == gt_mesh::props::PropKind::Tree)
                .map(|q| [q.pos[0], q.pos[1], q.pos[2], q.length])
                .collect();
            let near = gt_mesh::preview::Preview::build(&t.meshes, &t.images, &trees);
            // The sea is at 0 m, the meshes' frame `h_ref` lower; the far ground lies 1 m under.
            let sea = (-t.h_ref - 0.5) as f32;
            let full = gt_mesh::preview::Preview::build_with_far(&t.meshes, &t.images, &trees, sea);
            crate::menu::card(&near, &full)
        };
        for v in &t.variants {
            let stem = v.name.clone();
            let shown = if stem == "reverse" { "Reverse" } else { "Forward" };
            let containers = format!("{root}\\containers");
            let len = v.profile.length();
            let stations: Vec<f64> = (0..)
                .map(|k| k as f64 * 5.0)
                .take_while(|s| *s < len)
                .chain(std::iter::once(len))
                .collect();
            let edge = |sign: f64| -> Vec<[f32; 3]> {
                stations
                    .iter()
                    .map(|&s| side_point(v, t, s, sign * v.profile.width[v.profile.index_at(s)] / 2.0))
                    .collect()
            };
            let ideal: Vec<[f32; 3]> = v.ai.points.iter().map(|p| axes(p.pos)).collect();
            let layout_scene = json!({
                "tags": ["Spline"],
                "scene_actors": [
                    spline(id, "track_limits_left", &["Spline"], &edge(1.0)),
                    spline(id, "track_limits_right", &["Spline"], &edge(-1.0)),
                    spline(id, "track_center_spline", &["Spline", "center_spline"], &edge(0.0)),
                    spline(id, "ideal_line", &["Spline", "center_spline"], &ideal),
                ],
            });
            files.push((
                format!("{containers}\\layout_{stem}.scene"),
                enc("SceneData", layout_scene)?,
            ));

            // Spawn points: the grid (also the pit and box spots: a stage has no pit lane), and a
            // flying start for hot laps.
            let mut spawns = Vec::new();
            for (k, p) in v.layout.grid.iter().enumerate() {
                let types: Vec<&str> = if k == 0 {
                    vec![
                        "StartingPositionType_Grid",
                        "StartingPositionType_Pit",
                        "StartingPositionType_Box",
                    ]
                } else {
                    vec!["StartingPositionType_Grid", "StartingPositionType_Pit"]
                };
                spawns.push(actor(
                    &format!("grid{k}"),
                    &format!("{id}:{stem}:grid:{k}"),
                    &["Start Pos"],
                    transform(axes(p.pos), yaw(p.forward)),
                    json!({ "starting_position": { "slot_number": k as i32 + 1, "types": types } }),
                ));
            }
            let h = &v.layout.hotlap_start;
            spawns.push(actor(
                "hotlap_start_0",
                &format!("{id}:{stem}:hotlap"),
                &["Start Pos"],
                transform(axes(h.pos), yaw(h.forward)),
                json!({ "starting_position": { "types": ["StartingPositionType_OnTrack"] } }),
            ));
            files.push((
                format!("{containers}\\spawnpoints_{stem}.scene"),
                enc(
                    "SceneData",
                    json!({ "tags": ["Start Pos", "hotlap", "hotstint"], "scene_actors": spawns }),
                )?,
            ));

            // Timing: the start and finish lines; and the same as A-to-B start and finish zones.
            let timelines = actor(
                &format!("timelines_{stem}"),
                &format!("{id}:{stem}:timelines"),
                &["Zone", "timelines"],
                identity(),
                json!({ "zones": { "data": {
                    "geometrics": [gate_quad(&v.layout.start_gate, 0.8), gate_quad(&v.layout.finish_gate, 0.8)],
                    "instances": [{ "timelines": {} }] } } }),
            );
            files.push((
                format!("{containers}\\timelines_{stem}.scene"),
                enc("SceneData", json!({ "tags": ["Zone"], "scene_actors": [timelines] }))?,
            ));
            let zone = |name: &str, gate: &[Pose; 2], kind: Option<&str>| {
                let ab = match kind {
                    Some(k) => json!({ "a_to_b": { "a_to_b_zone_type": k } }),
                    None => json!({ "a_to_b": {} }),
                };
                actor(
                    name,
                    &format!("{id}:{stem}:{name}"),
                    &["Zone", "a_to_b", "timelines"],
                    identity(),
                    json!({ "zones": { "data": { "geometrics": [gate_quad(gate, 1.0)],
                                                 "instances": [ab, { "timelines": {} }] } } }),
                )
            };
            let atob = json!({ "tags": ["Zone", "a_to_b", "timelines"], "scene_actors": [
                zone("event_timeline_start", &v.layout.start_gate, None),
                zone("event_timeline_finish", &v.layout.finish_gate, Some("Finish_B")),
            ] });
            files.push((format!("{containers}\\atob_{stem}.scene"), enc("SceneData", atob)?));

            // The game's inflatable arch over the start and finish lines, as at its rally events:
            // seen only (its feet stand off the road), stretched to the road's width.
            for (what, gate) in [("start", &v.layout.start_gate), ("finish", &v.layout.finish_gate)] {
                let (l, r) = (axes(gate[0].pos), axes(gate[1].pos));
                let mid = [(l[0] + r[0]) / 2.0, (l[1] + r[1]) / 2.0, (l[2] + r[2]) / 2.0];
                let width = ((l[0] - r[0]).powi(2) + (l[2] - r[2]).powi(2)).sqrt();
                let sx = ((width + 3.0) / ARCH_WIDTH_M).max(1.0);
                let name = format!("arch_{stem}_{what}");
                let mut a = actor(
                    &name,
                    &format!("{id}:{name}"),
                    &["SMesh"],
                    json!({ "position": v3(mid), "rotation": { "x": 0.0, "y": yaw(gate[0].forward), "z": 0.0 },
                            "scale": { "x": sx, "y": 1.0, "z": 1.0 } }),
                    json!({ "static_mesh": { "mesh_path": ARCH } }),
                );
                a["activeDistanceOverride"] = json!(100000.0);
                actors.push(a);
            }

            // The AI line.
            let layout_path = format!("{containers}\\layout_{stem}");
            let points: Vec<Value> =
                v.ai.points
                    .iter()
                    .map(|p| json!({ "point": v3(axes(p.pos)), "point_length": p.length }))
                    .collect();
            let lengths: Vec<f32> = v.ai.points.iter().map(|p| p.length).collect();
            let payloads: Vec<Value> =
                v.ai.points
                    .iter()
                    .enumerate()
                    .map(|(k, p)| {
                        let gap = v.ai.points.get(k + 1).map_or(0.0, |n| n.length - p.length);
                        json!({
                            "speedMS": p.speed, "radius": p.radius, "sides_0": p.side_left, "sides_1": p.side_right,
                            "sides_with_curbs_0": p.side_left, "sides_with_curbs_1": p.side_right,
                            "effective_track_limits_0": p.side_left, "effective_track_limits_1": p.side_right,
                            "boundaries_0": -1.0, "boundaries_1": -1.0,
                            "walls_0": p.side_left + 4.0, "walls_1": p.side_right + 4.0,
                            "direction": p.turn, "normal": { "y": 1.0 }, "forwardVector": v3(axes(p.forward)),
                            "length": gap, "gas": p.gas, "brake": p.brake, "grade": p.grade, "grip": 1.0,
                        })
                    })
                    .collect();
            let ai = json!({
                "spline_data": { "points": points, "length": lengths.last().copied().unwrap_or(0.0), "is_closed": false },
                "payloads": payloads,
                "layout_path": layout_path,
                "recorded_half_car_width": 1.0,
                "camber_signs_repaired": true,
                "track_info": { "displayName": t.meta.name, "trackType": "SceneTrackTypeEnum_Circuit",
                                "coordinates": { "latitude": t.meta.lat, "longitude": t.meta.lon } },
            });
            let ai = enc("AISplineData", ai)?;
            files.push((
                format!("{root}\\layouts\\layout_{stem}.ideal_line.aisplinedata"),
                ai.clone(),
            ));
            // No pit lane on a stage; the game is given the racing line there too.
            files.push((format!("{root}\\layouts\\layout_{stem}.pitlane.aisplinedata"), ai));

            // The game finds spawn points only in containers the main scene lists with the
            // "Start Pos" tag (as its own tracks do); listed in an event alone, they're never seen.
            for (scene, tags) in [
                (format!("layout_{stem}"), vec!["Container", "Spline"]),
                (format!("timelines_{stem}"), vec!["Container", "Zone", "timelines"]),
                (format!("spawnpoints_{stem}"), vec!["Container", "Start Pos"]),
                (format!("atob_{stem}"), vec!["Container", "Zone"]),
            ] {
                let mut c = actor(
                    &scene,
                    &format!("{id}:container:{scene}"),
                    &tags,
                    identity(),
                    json!({ "container": { "scene_path": format!("{containers}\\{scene}.scene"), "loaded_on_demand": true } }),
                );
                c["activeDistanceOverride"] = json!(100000.0);
                actors.push(c);
            }
            // The minimap, the menus' outline and the card, by the names the game looks for.
            let xz: Vec<(f64, f64)> = edge(0.0).iter().map(|p| (p[0] as f64, p[2] as f64)).collect();
            let at = |s: f64| stations.partition_point(|&x| x < s).min(xz.len() - 1);
            let (start, finish) = (at(gt_track::layout::START_GATE_M), at(v.layout.finish_s()));
            let half = v.profile.width.iter().cloned().fold(0.0, f64::max) / 2.0;
            let image = crate::menu::LayoutImage::fit(&xz, half + 3.0);
            let ui = crate::menu::ui_name(&t.meta.name, shown);
            for (path, img) in [
                (
                    format!("uiresources\\images\\trackmaps\\{ui}.texture"),
                    crate::menu::minimap(&xz, &image, start, finish),
                ),
                (format!("uiresources\\images\\tracks\\{ui}.texture"), card.clone()),
            ] {
                let (meta, mips) = crate::texture::bc1(&img);
                files.push((path.clone(), enc("TextureMetadata", meta)?));
                files.push((format!("{path}mips"), mips));
            }
            files.push((
                format!("uiresources\\images\\trackmaps\\{ui}.svg"),
                crate::menu::outline_svg(&xz, start).into_bytes(),
            ));
            layouts.push(LayoutRegistration {
                name: shown.into(),
                stem,
                length_m: v.layout.finish_s().round() as i32 - gt_track::layout::START_GATE_M as i32,
                grid: v.layout.grid.len() as i32,
                image: Some(image),
            });
        }

        let scene = json!({
            "tags": ["Container", "ISMesh", "Macro Irradiance Volume", "SMesh", "Surface Def", "Track Info", "Spline", "Zone"],
            "scene_actors": actors,
        });
        files.push((format!("{root}\\{id}.scene"), enc("SceneData", scene)?));
        let track = json!({
            "dynamicTrack": { "enabled": true, "baseGrip": 0.98,
                              "track_center": v3(center), "track_extension_m": (span[0].max(span[2]) * 1.35).max(1500.0) },
            "track_altitude_m": (t.h_ref as f32).max(0.0),
        });
        files.push((format!("{root}\\{id}.track"), enc("TrackData", track)?));

        Ok(Self {
            id: id.clone(),
            files,
            registration: Registration {
                id: id.clone(),
                name: t.meta.name.clone(),
                nation: nation_of(&t.meta.country, t.meta.lat, t.meta.lon),
                lat: t.meta.lat,
                lon: t.meta.lon,
                layouts,
            },
        })
    }
}

/// The game's camera sequence that circles the car wherever it is.
const CAR_CAMERAS: &str =
    "content\\tracks\\common_assets\\containers\\common_camera_sequences\\common_car_cam_sequence_left.scene";

/// The rows that list `r` in the game's three track tables.
pub fn registry_rows(r: &Registration) -> (Value, Vec<Value>, Vec<Value>) {
    let root = root(&r.id);
    let track = json!({ "track_content": {
        "name": r.name, "folder_path": root, "file_path": format!("{root}\\{}.scene", r.id),
        "track_data_path": format!("{root}\\{}.track", r.id), "nation": r.nation, "continent": "Europe",
        "coordinates": { "latitude": r.lat, "longitude": r.lon }, "is_release": true } });
    let mut containers = Vec::new();
    let mut layouts = Vec::new();
    // Backend ids of our own, well clear of the game's (tens) and of other tools' (thousands).
    let base = 1_000_000 + (fnv(&r.id) % 90_000) as i32 * 10;
    for (k, l) in r.layouts.iter().enumerate() {
        let c = |s: &str| format!("{root}\\containers\\{s}_{}.scene", l.stem);
        let events = [
            (
                "No Game Mode",
                vec!["is_base_layout", "is_default"],
                vec![c("layout"), c("timelines")],
                l.grid,
            ),
            (
                "A to B",
                vec!["is_a_to_b", "is_default"],
                vec![c("spawnpoints"), c("atob")],
                1,
            ),
            (
                "Time Attack",
                vec!["is_time_attack", "is_default"],
                vec![c("spawnpoints")],
                l.grid,
            ),
            ("Hotlap", vec!["is_hotlap", "is_default"], vec![c("spawnpoints")], 1),
            // The modes the game's own tracks all have: single-player track lists ask for them.
            (
                "Race",
                vec!["is_instant_race", "is_default"],
                vec![c("spawnpoints")],
                l.grid,
            ),
            (
                "Hot Stint",
                vec!["is_hot_stint", "is_default"],
                vec![c("spawnpoints")],
                1,
            ),
        ];
        for (j, (event, flags, mut paths, drivers)) in events.into_iter().enumerate() {
            // The menus' camera: the game's own sequence around the car, as its base layouts use.
            // Without one it sits at the world's origin, under our ground.
            paths.push(CAR_CAMERAS.to_string());
            let mut row = json!({
                "track_name": r.name, "layout_name": l.name, "event_name": format!("{} {event}", l.name),
                "track_length": l.length_m, "max_drivers": drivers.max(1), "container_paths_to_add": paths,
                "test_stage": "Content_TestStage_LiveContent", "backend_id": base + (k * 10 + j) as i32,
            });
            for f in flags {
                row[f] = json!(true);
            }
            // The game's base layouts leave it empty; every event that's played has one.
            if j > 0
                && let Some(li) = &l.image
            {
                row["layout_image"] = json!({
                    "margin": li.margin, "min_x": li.min_x, "min_y": li.min_y,
                    "k_multiplier": li.k_multiplier, "offset_x": li.offset_x, "offset_y": li.offset_y,
                });
            }
            containers.push(json!({ "track_containers_content": row }));
        }
        layouts.push(json!({ "track_layout_content": {
            "track_name": r.name, "layout_name": l.name, "is_polesitter_on_left": true } }));
    }
    (track, containers, layouts)
}

/// Writes the registry package: the game's three track tables with every registration added.
/// `tables` are the game's own (from `content.kspkg`), as read.
pub fn registry(schemas: &Schemas, tables: [&[u8]; 3], regs: &[Registration]) -> Result<Vec<(String, Vec<u8>)>> {
    let names = [
        "system\\tracks.table",
        "system\\track_containers.table",
        "system\\track_layouts.table",
    ];
    let mut out = Vec::new();
    let mut parsed: Vec<Value> = tables
        .iter()
        .map(|b| schemas.to_json("TableData", b))
        .collect::<Result<_>>()
        .context("reading the game's track tables")?;
    for r in regs {
        let (track, containers, layouts) = registry_rows(r);
        let mut push = |i: usize, rows: Vec<Value>| {
            if let Some(lines) = parsed[i]["preset"]["lines"].as_array_mut() {
                lines.extend(rows);
            }
        };
        push(0, vec![track]);
        push(1, containers);
        push(2, layouts);
    }
    for (name, json) in names.iter().zip(parsed) {
        out.push((name.to_string(), schemas.encode("TableData", json)?));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_mesh_stands_on_a_dynamic_track_material() {
        // A thin material on one of those hung the game while loading: every look is one of the
        // world-projected ones (or our colours and photos on top of them).
        use gt_mesh::Kind::*;
        for kind in [
            Road, SideRoad, Verge, Terrain, Wall, Tree, Sign, Building, Roof, Barrier, Marking, Structure, Prop,
        ] {
            for style in 0..5 {
                let mut m = gt_mesh::Mesh::new("m", kind);
                m.style = style;
                if let Some((base, _, _)) = look(&m) {
                    assert_eq!(base.1, "UberBiplanarMaterial", "{kind:?} style {style}");
                }
            }
        }
    }

    #[test]
    fn our_asphalt_is_the_games_whole_without_the_marks_layer() {
        let base = json!({
            "materialType": "UberBiplanarMaterial",
            "baseMaterialPath": "x.material",
            "variables": { "Green_Enable": { "asFloat": 1.0 }, "Red_Enable": { "asFloat": 1.0 } },
        });
        let m = asphalt_material_data(&base);
        assert!(m.get("baseMaterialPath").is_none());
        assert_eq!(m["variables"]["Green_Enable"]["asFloat"], 0.0);
        assert_eq!(m["variables"]["Red_Enable"]["asFloat"], 1.0);
    }

    #[test]
    fn a_bank_is_the_sand_projected_from_the_world_in_the_photos_colour() {
        let base = json!({ "materialType": "UberBiplanarMaterial", "baseMaterialPath": "x",
                           "variables": { "Base_Triplanar": { "asFloat": 0.0 } } });
        let m = bank_material_data([200, 40, 40], &base);
        assert!(m.get("baseMaterialPath").is_none());
        assert_eq!(m["variables"]["Base_Triplanar"]["asFloat"], 1.0);
        let c = &m["variables"]["Base_Basecolor"]["asVector4"];
        assert!(
            c["x"].as_f64().unwrap() > 4.0 * c["y"].as_f64().unwrap(),
            "red stays red: {c}"
        );
        // Near colours share a material.
        assert_eq!(bank_material("r", [200, 40, 40]), bank_material("r", [207, 47, 33]));
    }

    #[test]
    fn countries_by_name_then_by_place() {
        assert_eq!(nation("España"), "ESP");
        assert_eq!(nation_of("", 28.39, -16.35), "ESP");
        assert_eq!(nation_of("", 38.7, -9.1), "PRT");
        assert_eq!(nation_of("Portugal", 28.39, -16.35), "PRT");
    }

    #[test]
    fn headings_follow_the_game_convention() {
        // Neutral east is game +x: atan2(x, z) = 90 degrees; north is game -z: 180.
        assert!((yaw([1.0, 0.0, 0.0]) - 90.0).abs() < 1e-4);
        assert!((yaw([0.0, 1.0, 0.0]).abs() - 180.0).abs() < 1e-4);
    }

    #[test]
    fn registry_rows_list_each_layout_with_its_events() {
        let r = Registration {
            id: "gt_x".into(),
            name: "X".into(),
            nation: "ESP".into(),
            lat: 28.0,
            lon: -16.0,
            layouts: vec![LayoutRegistration {
                name: "Forward".into(),
                stem: "forward".into(),
                length_m: 6000,
                grid: 5,
                image: Some(crate::menu::LayoutImage::fit(&[(0.0, 0.0), (500.0, 900.0)], 5.0)),
            }],
        };
        let (track, containers, layouts) = registry_rows(&r);
        assert_eq!(track["track_content"]["file_path"], "content\\tracks\\gt_x\\gt_x.scene");
        assert_eq!(containers.len(), 6);
        let race = containers
            .iter()
            .find(|c| c["track_containers_content"]["is_instant_race"] == true)
            .expect("a race event");
        assert_eq!(race["track_containers_content"]["max_drivers"], 5);
        assert!(containers.iter().all(|c| {
            c["track_containers_content"]["container_paths_to_add"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p == CAR_CAMERAS)
        }));
        assert_eq!(layouts.len(), 1);
        let ids: std::collections::HashSet<_> = containers
            .iter()
            .map(|c| c["track_containers_content"]["backend_id"].as_i64().unwrap())
            .collect();
        assert_eq!(ids.len(), 6, "each event its own backend id");
        assert!(
            containers
                .iter()
                .any(|c| c["track_containers_content"]["is_a_to_b"] == true)
        );
    }
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use gt_mesh::props::{Prop, PropKind};

    #[test]
    fn a_rail_running_north_turns_the_model_to_game_minus_z() {
        // North is game -z; the model runs along +x, so it turns +90 degrees (x -> -z).
        let p = Prop {
            kind: PropKind::Guardrail,
            pos: [10.0, 20.0, 1.0],
            heading: std::f32::consts::FRAC_PI_2,
            length: 4.0,
        };
        let sets = instances(&[p], gt_mesh::flora::Flora::Temperate, 0.0);
        let rail = &sets[&(GUARDRAIL.mesh, 0, 0)][0];
        assert_eq!(rail.0, [10.0, 1.0, -20.0]);
        assert!((rail.1[1] - 90.0).abs() < 1e-3, "{:?}", rail.1);
        assert!((rail.2[0] - 4.0 / GUARDRAIL.length).abs() < 1e-5);
        assert_eq!(sets.len(), 2, "a rail and its post");
    }

    #[test]
    fn a_stop_facing_north_turns_the_game_sign_to_face_minus_z() {
        // The game's sign faces its local +z; north is game -z: half a turn.
        let p = Prop {
            kind: PropKind::Stop,
            pos: [0.0, 0.0, 0.0],
            heading: std::f32::consts::FRAC_PI_2,
            length: 0.0,
        };
        let sets = instances(&[p], gt_mesh::flora::Flora::Temperate, 0.0);
        let sign = &sets[&(STOP_SIGN.mesh, 0, 0)][0];
        assert!((sign.1[1].abs() - 180.0).abs() < 1e-3, "{:?}", sign.1);
    }

    #[test]
    fn trees_by_the_coast_of_the_canaries_are_mostly_palms_and_pines_above() {
        use gt_mesh::flora::Flora;
        let tree = |z: f32| Prop {
            kind: PropKind::Tree,
            pos: [0.0, 0.0, z],
            heading: 0.0,
            length: 10.0,
        };
        let count = |z: f32, m: &Model| {
            let props: Vec<Prop> = (0..200).map(|_| tree(z)).collect();
            instances(&props, Flora::Canary, 50.0)
                .get(&(m.mesh, 0, 0))
                .map_or(0, |v| v.len())
        };
        assert!(count(0.0, &PALMS[0]) > 100);
        assert_eq!(count(1000.0, &PALMS[0]), 0);
        // Scaled to the height asked for.
        let props = [tree(1000.0)];
        let sets = instances(&props, Flora::Canary, 0.0);
        let (key, set) = sets.iter().next().unwrap();
        let m = PINES.iter().find(|m| m.mesh == key.0).unwrap();
        assert!((set[0].2[1] - 10.0 / m.height).abs() < 1e-4);
    }
}
