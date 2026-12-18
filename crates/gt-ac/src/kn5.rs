//! Assetto Corsa's KN5 model format, for static tracks.
//!
//! There is no official specification. This follows the community's description of the format, as
//! documented by mapcreator (Apache-2.0, `docs/ac-format.md` and `THIRD_PARTY_NOTICES.md`):
//!
//! ```text
//! "sc6969"  i32 version (6)  i32 0
//! textures:  i32 count; { i32 active, str name, u32 len, bytes }
//! materials: i32 count; { str name, str shader, u8 blend, u8 alphaTested, i32 depthMode,
//!                         i32 nProps { str name, f32 A, f32 B[2], f32 C[3], f32 D[4] },
//!                         i32 nMaps  { str sampler, i32 slot, str texture } }
//! nodes, depth first: i32 class, str name, i32 childCount, u8 active, then
//!   class 1 (dummy): f32 matrix[16], rows = X, Y, Z axes, translation
//!   class 2 (mesh):  u8 castShadows, u8 visible, u8 transparent,
//!                    u32 nVerts { f32 pos[3], normal[3], uv[2], tangent[3] },
//!                    u32 nIdx { u16 }, u32 material, u32 layer, f32 lodIn, f32 lodOut,
//!                    f32 sphereCentre[3], f32 radius, u8 renderable
//! ```
//!
//! Little-endian, strings are an i32 byte length then ASCII. One identity root dummy holds every mesh
//! and dummy as a flat, childless child: a mesh with children crashes the game.

use anyhow::{Context, Result, bail, ensure};
use gt_mesh::Mesh;
use gt_mesh::mesh::MAX_VERTICES;

pub const MAGIC: &[u8; 6] = b"sc6969";
pub const VERSION: i32 = 6;

#[derive(Debug, Clone)]
pub struct Material {
    pub name: String,
    pub shader: String,
    /// Scalar properties (`ksAmbient`, `ksDiffuse`...), written in the property's first float.
    pub properties: Vec<(String, f32)>,
    /// (sampler, texture name), e.g. ("txDiffuse", "asphalt.dds").
    pub textures: Vec<(String, String)>,
    /// Pixels whose alpha is under `ksAlphaRef` are discarded (sprites).
    pub alpha_tested: bool,
}

impl Material {
    /// AC's standard per-pixel shader with one diffuse texture.
    pub fn per_pixel(name: &str, texture: &str, ambient: f32, diffuse: f32, specular: f32, specular_exp: f32) -> Self {
        Self {
            name: name.into(),
            shader: "ksPerPixel".into(),
            properties: vec![
                ("ksAmbient".into(), ambient),
                ("ksDiffuse".into(), diffuse),
                ("ksSpecular".into(), specular),
                ("ksSpecularEXP".into(), specular_exp),
                ("ksEmissive".into(), 0.0),
                ("ksAlphaRef".into(), 0.0),
            ],
            textures: vec![("txDiffuse".into(), texture.into())],
            alpha_tested: false,
        }
    }

    /// `ksPerPixel` with alpha test (`ksPerPixelAT`, same properties plus `ksAlphaRef`, per the
    /// SDK's shader page): pixels below half alpha aren't drawn.
    pub fn per_pixel_cutout(
        name: &str,
        texture: &str,
        ambient: f32,
        diffuse: f32,
        specular: f32,
        specular_exp: f32,
    ) -> Self {
        let mut m = Self::per_pixel(name, texture, ambient, diffuse, specular, specular_exp);
        m.shader = "ksPerPixelAT".into();
        m.alpha_tested = true;
        for (k, v) in &mut m.properties {
            if k == "ksAlphaRef" {
                *v = 0.5;
            }
        }
        m
    }

    /// AC's tree shader (`ksTree`, alpha-tested, same properties as `ksPerPixel` per the SDK's
    /// shader pages) with one sprite texture.
    pub fn tree(name: &str, texture: &str) -> Self {
        let mut m = Self::per_pixel(name, texture, 0.4, 0.5, 0.0, 1.0);
        m.shader = "ksTree".into();
        m.alpha_tested = true;
        for (k, v) in &mut m.properties {
            if k == "ksAlphaRef" {
                *v = 0.5;
            }
        }
        m
    }
}

#[derive(Debug, Clone)]
pub struct Dummy {
    pub name: String,
    /// Row-major 4x4: the X, Y and Z axes, then the translation.
    pub matrix: [f32; 16],
}

impl Dummy {
    /// A dummy at `pos` facing `forward` (AC axes). Y is up, Z forward, X = Y x Z.
    pub fn facing(name: impl Into<String>, pos: [f32; 3], forward: [f32; 3]) -> Self {
        let y = glam::Vec3::Y;
        let f = glam::Vec3::from(forward);
        let z = (f - y * f.dot(y)).normalize_or(glam::Vec3::Z);
        let x = y.cross(z);
        let mut m = [0.0; 16];
        m[0..3].copy_from_slice(&x.to_array());
        m[4..7].copy_from_slice(&y.to_array());
        m[8..11].copy_from_slice(&z.to_array());
        m[12..15].copy_from_slice(&pos);
        m[15] = 1.0;
        Self {
            name: name.into(),
            matrix: m,
        }
    }
}

/// AC's axes: x = east, y = up, z = -north. A rotation of the neutral frame, so winding holds.
pub fn ac_axes(p: [f32; 3]) -> [f32; 3] {
    [p[0], p[2], -p[1]]
}

/// A mesh node: geometry in AC's axes, with its AC node name and material.
#[derive(Debug, Clone)]
pub struct Kn5Mesh {
    /// A leading digit makes it a physics mesh whose surface is the `surfaces.ini` KEY that follows
    /// (`1ROAD_003` drives as ROAD); a name with WALL in it is a solid barrier.
    pub name: String,
    pub material: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub triangles: Vec<[u32; 3]>,
    pub renderable: bool,
    pub cast_shadows: bool,
    /// lodOut: not drawn beyond this distance; 0 always draws it.
    pub lod_out: f32,
}

impl Kn5Mesh {
    /// Converts a neutral mesh (east, north, up) into AC's axes.
    pub fn from_neutral(name: impl Into<String>, material: impl Into<String>, m: &Mesh) -> Self {
        Self {
            name: name.into(),
            material: material.into(),
            positions: m.positions.iter().map(|p| ac_axes(*p)).collect(),
            normals: m.normals.iter().map(|p| ac_axes(*p)).collect(),
            uvs: m.uvs.clone(),
            triangles: m.triangles.clone(),
            renderable: m.renderable,
            cast_shadows: m.cast_shadows,
            lod_out: m.view_distance.unwrap_or(0.0),
        }
    }
}

pub struct Kn5 {
    pub root: String,
    pub textures: Vec<(String, Vec<u8>)>,
    pub materials: Vec<Material>,
    pub meshes: Vec<Kn5Mesh>,
    pub dummies: Vec<Dummy>,
}

struct W(Vec<u8>);

impl W {
    fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn f32s(&mut self, v: &[f32]) {
        for x in v {
            self.0.extend_from_slice(&x.to_le_bytes());
        }
    }
    fn str(&mut self, s: &str) {
        self.i32(s.len() as i32);
        self.0.extend_from_slice(s.as_bytes());
    }
}

fn check_names<'a>(what: &str, names: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    for n in names {
        ensure!(
            !n.is_empty() && n.is_ascii(),
            "{what} name must be non-empty ASCII: {n:?}"
        );
        ensure!(seen.insert(n), "duplicate {what} name {n:?}");
    }
    Ok(())
}

/// Per-vertex tangents along +u (dP/du), made perpendicular to the normal; a fixed fallback where
/// the UVs are degenerate.
pub fn tangents(m: &Kn5Mesh) -> Vec<[f32; 3]> {
    let mut acc = vec![glam::Vec3::ZERO; m.positions.len()];
    for t in &m.triangles {
        let [a, b, c] = t.map(|i| i as usize);
        let (p0, p1, p2) = (
            glam::Vec3::from(m.positions[a]),
            glam::Vec3::from(m.positions[b]),
            glam::Vec3::from(m.positions[c]),
        );
        let (t0, t1, t2) = (
            glam::Vec2::from(m.uvs[a]),
            glam::Vec2::from(m.uvs[b]),
            glam::Vec2::from(m.uvs[c]),
        );
        let (e1, e2, d1, d2) = (p1 - p0, p2 - p0, t1 - t0, t2 - t0);
        let det = d1.x * d2.y - d2.x * d1.y;
        if det.abs() < 1e-12 {
            continue;
        }
        let ft = (e1 * d2.y - e2 * d1.y) / det;
        for i in [a, b, c] {
            acc[i] += ft;
        }
    }
    acc.iter()
        .zip(&m.normals)
        .map(|(t, n)| {
            let n = glam::Vec3::from(*n);
            let t = *t - n * t.dot(n);
            if t.length() > 1e-9 {
                t.normalize().to_array()
            } else {
                let f = n.cross(glam::Vec3::Y);
                if f.length() > 1e-6 {
                    f.normalize().to_array()
                } else {
                    [1.0, 0.0, 0.0]
                }
            }
        })
        .collect()
}

impl Kn5 {
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        check_names("texture", self.textures.iter().map(|t| t.0.as_str()))?;
        check_names("material", self.materials.iter().map(|m| m.name.as_str()))?;
        check_names(
            "node",
            self.meshes
                .iter()
                .map(|m| m.name.as_str())
                .chain(self.dummies.iter().map(|d| d.name.as_str()))
                .chain([self.root.as_str()]),
        )?;
        for mat in &self.materials {
            for (_, tex) in &mat.textures {
                ensure!(
                    self.textures.iter().any(|t| &t.0 == tex),
                    "material {} uses missing texture {tex}",
                    mat.name
                );
            }
        }

        let mut w = W(Vec::new());
        w.0.extend_from_slice(MAGIC);
        w.i32(VERSION);
        w.i32(0);

        w.i32(self.textures.len() as i32);
        for (name, data) in &self.textures {
            w.i32(1);
            w.str(name);
            w.u32(data.len() as u32);
            w.0.extend_from_slice(data);
        }

        w.i32(self.materials.len() as i32);
        for mat in &self.materials {
            w.str(&mat.name);
            w.str(&mat.shader);
            w.u8(0); // blend: opaque
            w.u8(mat.alpha_tested as u8);
            w.i32(0); // depth mode
            w.i32(mat.properties.len() as i32);
            for (name, v) in &mat.properties {
                w.str(name);
                // A scalar fills every slot (A, B[2], C[3], D[4]), as the known writers do.
                w.f32s(&[*v; 10]);
            }
            w.i32(mat.textures.len() as i32);
            for (slot, (sampler, tex)) in mat.textures.iter().enumerate() {
                w.str(sampler);
                w.i32(slot as i32);
                w.str(tex);
            }
        }

        w.i32(1);
        w.str(&self.root);
        w.i32((self.meshes.len() + self.dummies.len()) as i32);
        w.u8(1);
        w.f32s(&[
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ]);

        for m in &self.meshes {
            let n = m.positions.len();
            ensure!(
                n > 0 && n <= MAX_VERTICES,
                "{}: {n} vertices (1..={MAX_VERTICES})",
                m.name
            );
            ensure!(
                m.normals.len() == n && m.uvs.len() == n,
                "{}: attribute counts differ",
                m.name
            );
            ensure!(!m.triangles.is_empty(), "{}: no triangles", m.name);
            ensure!(
                m.triangles.iter().flatten().all(|&i| (i as usize) < n),
                "{}: index out of range",
                m.name
            );
            ensure!(
                m.positions.iter().flatten().all(|v| v.is_finite()),
                "{}: non-finite position",
                m.name
            );
            let material = self
                .materials
                .iter()
                .position(|x| x.name == m.material)
                .with_context(|| format!("{}: unknown material {}", m.name, m.material))?;
            let tan = tangents(m);
            let (mut lo, mut hi) = (glam::Vec3::splat(f32::MAX), glam::Vec3::splat(f32::MIN));
            for p in &m.positions {
                lo = lo.min(glam::Vec3::from(*p));
                hi = hi.max(glam::Vec3::from(*p));
            }
            let centre = (lo + hi) / 2.0;
            let radius = m
                .positions
                .iter()
                .map(|p| glam::Vec3::from(*p).distance(centre))
                .fold(0.0, f32::max);

            w.i32(2);
            w.str(&m.name);
            w.i32(0);
            w.u8(1);
            w.u8(m.cast_shadows as u8);
            w.u8(1); // visible
            w.u8(0); // transparent
            w.u32(n as u32);
            for i in 0..n {
                w.f32s(&m.positions[i]);
                w.f32s(&m.normals[i]);
                w.f32s(&m.uvs[i]);
                w.f32s(&tan[i]);
            }
            w.u32((m.triangles.len() * 3) as u32);
            for t in &m.triangles {
                for &i in t {
                    w.0.extend_from_slice(&(i as u16).to_le_bytes());
                }
            }
            w.u32(material as u32);
            w.u32(0); // layer
            w.f32s(&[0.0, m.lod_out]); // lodIn, lodOut (0: always drawn)
            w.f32s(&[centre.x, centre.y, centre.z, radius]);
            w.u8(m.renderable as u8);
        }

        for d in &self.dummies {
            w.i32(1);
            w.str(&d.name);
            w.i32(0);
            w.u8(1);
            w.f32s(&d.matrix);
        }
        Ok(w.0)
    }
}

// ---- Reader: for validation, tests and `groundtruth inspect`. ----

#[derive(Debug)]
pub struct ReadNode {
    pub class: i32,
    pub name: String,
    pub children: i32,
    pub depth: usize,
    pub matrix: Option<[f32; 16]>,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u16>,
    pub material: u32,
    pub renderable: bool,
}

#[derive(Debug)]
pub struct ReadKn5 {
    pub version: i32,
    pub textures: Vec<(String, usize)>,
    pub materials: Vec<(String, String, Vec<String>)>,
    pub nodes: Vec<ReadNode>,
}

struct R<'a> {
    d: &'a [u8],
    o: usize,
}

impl R<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        ensure!(self.o + n <= self.d.len(), "unexpected end of file at byte {}", self.o);
        let s = &self.d[self.o..self.o + n];
        self.o += n;
        Ok(s)
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn f32n<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut a = [0.0; N];
        for v in &mut a {
            *v = self.f32()?;
        }
        Ok(a)
    }
    fn str(&mut self) -> Result<String> {
        let n = self.i32()?;
        ensure!((0..1 << 20).contains(&n), "bad string length {n}");
        Ok(String::from_utf8_lossy(self.take(n as usize)?).into_owned())
    }
}

pub fn read(data: &[u8]) -> Result<ReadKn5> {
    let mut r = R { d: data, o: 0 };
    ensure!(r.take(6)? == MAGIC, "not a KN5 file");
    let version = r.i32()?;
    if version > 5 {
        r.i32()?;
    }
    let mut textures = Vec::new();
    for _ in 0..r.i32()? {
        r.i32()?;
        let name = r.str()?;
        let len = r.u32()? as usize;
        r.take(len)?;
        textures.push((name, len));
    }
    let mut materials = Vec::new();
    for _ in 0..r.i32()? {
        let (name, shader) = (r.str()?, r.str()?);
        r.u8()?;
        r.u8()?;
        r.i32()?;
        for _ in 0..r.i32()? {
            r.str()?;
            r.f32n::<10>()?;
        }
        let mut maps = Vec::new();
        for _ in 0..r.i32()? {
            r.str()?;
            r.i32()?;
            maps.push(r.str()?);
        }
        materials.push((name, shader, maps));
    }
    let mut nodes = Vec::new();
    fn node(r: &mut R, depth: usize, out: &mut Vec<ReadNode>) -> Result<()> {
        // Real tracks nest a handful of levels; a deep chain in a crafted file would overflow the stack.
        anyhow::ensure!(depth < 256, "KN5 nodes nested deeper than 256 levels");
        let (class, name, children) = (r.i32()?, r.str()?, r.i32()?);
        r.u8()?;
        let mut n = ReadNode {
            class,
            name,
            children,
            depth,
            matrix: None,
            positions: vec![],
            normals: vec![],
            indices: vec![],
            material: 0,
            renderable: true,
        };
        match class {
            1 => n.matrix = Some(r.f32n::<16>()?),
            2 => {
                r.take(3)?;
                for _ in 0..r.u32()? {
                    n.positions.push(r.f32n::<3>()?);
                    n.normals.push(r.f32n::<3>()?);
                    r.f32n::<5>()?;
                }
                for _ in 0..r.u32()? {
                    n.indices.push(u16::from_le_bytes(r.take(2)?.try_into()?));
                }
                n.material = r.u32()?;
                r.u32()?;
                r.f32n::<6>()?;
                n.renderable = r.u8()? != 0;
            }
            c => bail!("unknown node class {c}"),
        }
        out.push(n);
        for _ in 0..children {
            node(r, depth + 1, out)?;
        }
        Ok(())
    }
    node(&mut r, 0, &mut nodes)?;
    ensure!(
        r.o == data.len(),
        "{} trailing bytes after the node tree",
        data.len() - r.o
    );
    Ok(ReadKn5 {
        version,
        textures,
        materials,
        nodes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad() -> Kn5Mesh {
        // Neutral frame: east, north, up.
        let mut m = Mesh::new("road", gt_mesh::Kind::Road);
        let a = m.push_vertex([0.0, 0.0, 0.0], [0.0, 0.0]);
        let b = m.push_vertex([1.0, 0.0, 0.0], [1.0, 0.0]);
        let c = m.push_vertex([1.0, 1.0, 0.0], [1.0, 1.0]);
        let d = m.push_vertex([0.0, 1.0, 0.0], [0.0, 1.0]);
        m.push_quad(a, b, c, d);
        m.compute_normals();
        Kn5Mesh::from_neutral("1ROAD_000", "road", &m)
    }

    fn kn5() -> Kn5 {
        Kn5 {
            root: "track".into(),
            textures: vec![("asphalt.dds".into(), vec![1, 2, 3])],
            materials: vec![Material::per_pixel("road", "asphalt.dds", 0.35, 0.42, 0.06, 28.0)],
            meshes: vec![quad()],
            dummies: vec![Dummy::facing("AC_START_0", [0.5, 0.3, -0.5], [0.0, 0.0, -1.0])],
        }
    }

    #[test]
    fn round_trips_through_the_reader() {
        let bytes = kn5().to_bytes().unwrap();
        let r = read(&bytes).unwrap();
        assert_eq!(r.version, 6);
        assert_eq!(r.textures, vec![("asphalt.dds".into(), 3)]);
        assert_eq!(r.materials[0].1, "ksPerPixel");
        let names: Vec<_> = r.nodes.iter().map(|n| (n.name.as_str(), n.depth)).collect();
        assert_eq!(names, vec![("track", 0), ("1ROAD_000", 1), ("AC_START_0", 1)]);
        assert_eq!(r.nodes[1].indices, vec![0, 1, 2, 0, 2, 3]);
        assert!(r.nodes[1].normals.iter().all(|n| n[1] > 0.99));
        let m = r.nodes[2].matrix.unwrap();
        // Facing north (AC -Z): Z row is (0,0,-1), X = Y x Z = (-1,0,0), translation last.
        assert_eq!(&m[8..11], &[0.0, 0.0, -1.0]);
        assert_eq!(&m[0..3], &[-1.0, 0.0, 0.0]);
        assert_eq!(&m[12..15], &[0.5, 0.3, -0.5]);
    }

    #[test]
    fn vertex_is_44_bytes() {
        let one = kn5().to_bytes().unwrap();
        let mut k = kn5();
        let m = &mut k.meshes[0];
        m.positions.push([0.5, 0.0, -0.5]);
        m.normals.push([0.0, 1.0, 0.0]);
        m.uvs.push([0.5, 0.5]);
        m.triangles.push([0, 1, 4]);
        let two = k.to_bytes().unwrap();
        assert_eq!(two.len() - one.len(), 44 + 6);
    }

    #[test]
    fn refuses_duplicate_and_missing_names() {
        let mut k = kn5();
        k.dummies.push(Dummy::facing("1ROAD_000", [0.0; 3], [0.0, 0.0, 1.0]));
        assert!(k.to_bytes().is_err());
        let mut k = kn5();
        k.materials[0].textures[0].1 = "nope.dds".into();
        assert!(k.to_bytes().is_err());
    }
}
