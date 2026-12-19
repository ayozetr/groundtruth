//! Road signs from the map: stop and give-way signs on the side roads where OSM marks them, facing
//! the drivers coming up to the stage, and milestones beside the stage with their kilometre.
//!
//! The signs' faces are their real shapes (an octagon, a triangle) cut in the geometry, so no alpha
//! is needed; one image of our own drawing (`atlas`) holds both faces, the digits, the milestone's
//! white and red and the post's grey.

use crate::image::Image;
use crate::local;
use crate::mesh::{Kind, Mesh};
use crate::profile::Profile;
use crate::road::VERGE;
use crate::side_roads::SideRoad;
use crate::terrain::StationIndex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignKind {
    Stop,
    GiveWay,
    Milestone,
    /// Warning of a dangerous bend ahead, to the left or the right.
    BendLeft,
    BendRight,
}

/// A sign placed: where its post stands (east, north, ground height with `h_ref` taken off), the
/// way its face looks (unit, east-north), and a milestone's number.
#[derive(Debug, Clone, PartialEq)]
pub struct Sign {
    pub kind: SignKind,
    pub pos: [f64; 3],
    pub face: (f64, f64),
    pub label: String,
}

/// A stop or give-way sign this far from where OSM marks it on its road would be another road's.
const ON_ROAD_M: f64 = 4.0;
/// Signs stand this far outside their road's edge.
const SIGN_OUT_M: f64 = 0.8;
/// Two signs of a kind this close are the same one mapped twice.
const SAME_M: f64 = 3.0;
const PLATE_CENTRE_M: f64 = 2.0;
const PLATE_M: f64 = 0.9;
const POST_HALF_M: f64 = 0.03;
const MILESTONE_W: f64 = 0.4;
const MILESTONE_H: f64 = 0.7;
const MILESTONE_T: f64 = 0.12;

/// Places the map's signs: `nodes` are (kind, east, north, label). Stops and give-ways go on the
/// side road OSM puts them on, on the right of drivers coming up to the stage, facing them; those
/// on no side road (the stage's own, or roads not built) are left out. Milestones go beside the
/// stage on the side they're mapped, facing along it. `ground(e, n)` is the ground as built
/// (absolute).
pub fn place(
    p: &Profile,
    side: &[SideRoad],
    nodes: &[(SignKind, f64, f64, String)],
    h_ref: f64,
    ground: impl Fn(f64, f64) -> f64,
) -> Vec<Sign> {
    let idx = StationIndex::new(p);
    let mut out: Vec<Sign> = Vec::new();
    for (kind, e, n, label) in nodes {
        let placed = match kind {
            SignKind::Stop | SignKind::GiveWay => side
                .iter()
                .filter_map(|r| nearest_on(&r.line, *e, *n).map(|(q, dir, d)| (r, q, dir, d)))
                .filter(|(_, _, _, d)| *d < ON_ROAD_M)
                .min_by(|a, b| a.3.total_cmp(&b.3))
                .map(|(r, q, dir, _)| {
                    // The line runs from the junction outwards; drivers come the other way, so the
                    // face looks outwards and the sign stands on their right (the line's left).
                    let left = (-dir.1, dir.0);
                    let off = r.width / 2.0 + SIGN_OUT_M;
                    ((q.0 + left.0 * off, q.1 + left.1 * off), dir)
                }),
            SignKind::BendLeft | SignKind::BendRight => None,
            SignKind::Milestone => idx.nearest(*e, *n, 30.0).map(|(i, _)| {
                let (le, ln) = p.left(i);
                let lateral = (e - p.east[i]) * le + (n - p.north[i]) * ln;
                let off = lateral.signum() * (p.width[i] / 2.0 + VERGE + 0.6);
                ((p.east[i] + le * off, p.north[i] + ln * off), p.tangent[i])
            }),
        };
        let Some(((x, y), face)) = placed else { continue };
        // (Bends come from the road's shape, not the map: `bends`.)
        // Never on the stage itself.
        if idx.nearest(x, y, 10.0).is_some_and(|(i, d)| d < p.width[i] / 2.0 + 0.5) {
            continue;
        }
        if out
            .iter()
            .any(|s| s.kind == *kind && (s.pos[0] - x).hypot(s.pos[1] - y) < SAME_M)
        {
            continue;
        }
        out.push(Sign {
            kind: *kind,
            pos: [x, y, ground(x, y) - h_ref],
            face,
            label: label.clone(),
        });
    }
    out
}

/// A bend warning stands this far before the bend.
pub const BEND_WARN_M: f64 = 90.0;
/// After one warning, the next is at least this far on (a run of hairpins gets one, not a forest).
const BEND_GAP_M: f64 = 150.0;

/// Bend warnings for one way of driving the road: `p` in that way's order, `bends` the dangerous
/// bends' starts along it and whether each turns left. Each stands `BEND_WARN_M` before its bend
/// on the drivers' right beyond the verge, facing them; only within `range` (the timed stage, so
/// none on the grid), clear of side roads, and not closer than `BEND_GAP_M` to the previous one.
pub fn bends(
    p: &Profile,
    bends: &[(f64, bool)],
    range: (f64, f64),
    side: &[SideRoad],
    h_ref: f64,
    ground: impl Fn(f64, f64) -> f64,
) -> Vec<Sign> {
    let mut out: Vec<Sign> = Vec::new();
    let mut last = f64::MIN;
    for &(start, left) in bends {
        let s = start - BEND_WARN_M;
        if s < range.0 || s > range.1 || s - last < BEND_GAP_M {
            continue;
        }
        let i = p.index_at(s);
        let (le, ln) = p.left(i);
        let off = p.width[i] / 2.0 + VERGE + 0.8;
        let (x, y) = (p.east[i] - le * off, p.north[i] - ln * off);
        if crate::side_roads::on_any(side, x, y, 1.0) {
            continue;
        }
        let t = p.tangent[i];
        out.push(Sign {
            kind: if left { SignKind::BendLeft } else { SignKind::BendRight },
            pos: [x, y, ground(x, y) - h_ref],
            face: (-t.0, -t.1),
            label: String::new(),
        });
        last = s;
    }
    out
}

/// The nearest point of `line` to (e, n), the line's direction there and the distance.
/// A point on a line, the line's direction there and the distance to it.
type OnLine = ((f64, f64), (f64, f64), f64);

fn nearest_on(line: &[(f64, f64)], e: f64, n: f64) -> Option<OnLine> {
    let mut best: Option<OnLine> = None;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let l2 = (b.0 - a.0).powi(2) + (b.1 - a.1).powi(2);
        if l2 < 1e-9 {
            continue;
        }
        let t = (((e - a.0) * (b.0 - a.0) + (n - a.1) * (b.1 - a.1)) / l2).clamp(0.0, 1.0);
        let q = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
        let d = (e - q.0).hypot(n - q.1);
        let l = l2.sqrt();
        if best.is_none_or(|bb| d < bb.2) {
            best = Some((q, ((b.0 - a.0) / l, (b.1 - a.1) / l), d));
        }
    }
    best
}

// The atlas: 1280 x 256. The stop face fills [0, 256), the give-way face [256, 512); in [512, 768):
// the digits along the top (24 x 40 px each), then white, the post's grey and the milestone's red;
// the bend warnings, left [768, 1024) and right [1024, 1280).
const ATLAS_W: u32 = 1280;
const BEND_LEFT_X: f64 = 768.0;
const BEND_RIGHT_X: f64 = 1024.0;
const ATLAS_H: u32 = 256;
const DIGIT_W: u32 = 24;
const DIGIT_H: u32 = 40;
const RED: [u8; 4] = [196, 18, 36, 255];
const WHITE: [u8; 4] = [244, 244, 240, 255];
const BLACK: [u8; 4] = [24, 24, 24, 255];
const GREY: [u8; 4] = [128, 132, 136, 255];

/// UV of a point of the atlas, in pixels.
fn uv(x: f64, y: f64) -> [f32; 2] {
    [(x / ATLAS_W as f64) as f32, (y / ATLAS_H as f64) as f32]
}

/// A 5 x 7 pixel font for what the signs say.
fn glyph(c: char) -> [&'static str; 7] {
    match c {
        'S' => [".####", "#....", "#....", ".###.", "....#", "....#", "####."],
        'T' => ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#.."],
        'O' | '0' => [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
        'P' => ["####.", "#...#", "#...#", "####.", "#....", "#....", "#...."],
        '1' => ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."],
        '2' => [".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####"],
        '3' => ["####.", "....#", "....#", ".###.", "....#", "....#", "####."],
        '4' => ["...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#."],
        '5' => ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."],
        '6' => [".###.", "#....", "#....", "####.", "#...#", "#...#", ".###."],
        '7' => ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."],
        '8' => [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."],
        '9' => [".###.", "#...#", "#...#", ".####", "....#", "....#", ".###."],
        _ => [".....", ".....", ".....", ".....", ".....", ".....", "....."],
    }
}

fn text(img: &mut Image, s: &str, x0: u32, y0: u32, dot: u32, colour: [u8; 4]) {
    for (k, c) in s.chars().enumerate() {
        for (row, line) in glyph(c).iter().enumerate() {
            for (col, ch) in line.chars().enumerate() {
                if ch != '#' {
                    continue;
                }
                for dy in 0..dot {
                    for dx in 0..dot {
                        let x = x0 + (k as u32 * 6 + col as u32) * dot + dx;
                        let y = y0 + row as u32 * dot + dy;
                        if x < img.width && y < img.height {
                            img.put(x, y, colour);
                        }
                    }
                }
            }
        }
    }
}

/// The regular octagon's corners, unit "radius" to the flats' midpoints scaled to `r`, flat at top.
fn octagon(r: f64) -> [(f64, f64); 8] {
    let rc = r / (std::f64::consts::PI / 8.0).cos();
    std::array::from_fn(|k| {
        let a = std::f64::consts::PI / 8.0 + k as f64 * std::f64::consts::PI / 4.0;
        (rc * a.cos(), rc * a.sin())
    })
}

fn inside(poly: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut c = false;
    for k in 0..poly.len() {
        let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
        if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0) {
            c = !c;
        }
    }
    c
}

/// The give-way triangle in a unit square (y down): its top edge, and its point at the bottom.
fn triangle() -> [(f64, f64); 3] {
    let h = 3f64.sqrt() / 2.0;
    let top = (1.0 - h) / 2.0;
    [(0.0, top), (1.0, top), (0.5, top + h)]
}

/// The warning triangle in a unit square (y down): its point at the top.
fn warning() -> [(f64, f64); 3] {
    let h = 3f64.sqrt() / 2.0;
    let top = (1.0 - h) / 2.0;
    [(0.5, top), (1.0, top + h), (0.0, top + h)]
}

/// A thick polyline, `width` px, hard-edged (pixel coordinates).
fn stroke(img: &mut Image, pts: &[(f64, f64)], width: f64, colour: [u8; 4]) {
    let r = width / 2.0;
    for w in pts.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let l2 = (dx * dx + dy * dy).max(1e-12);
        for y in (y0.min(y1) - r).floor().max(0.0) as u32..=((y0.max(y1) + r).ceil() as u32).min(img.height - 1) {
            for x in (x0.min(x1) - r).floor().max(0.0) as u32..=((x0.max(x1) + r).ceil() as u32).min(img.width - 1) {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let t = (((px - x0) * dx + (py - y0) * dy) / l2).clamp(0.0, 1.0);
                if (px - x0 - t * dx).hypot(py - y0 - t * dy) <= r {
                    img.put(x, y, colour);
                }
            }
        }
    }
}

/// The bend arrow on a right-bend warning, in its 256 px cell: up, then curving off to the right.
const BEND_ARROW: [(f64, f64); 6] = [
    (116.0, 186.0),
    (116.0, 165.0),
    (118.0, 153.0),
    (124.0, 143.0),
    (134.0, 136.0),
    (148.0, 132.0),
];
const BEND_HEAD: [(f64, f64); 3] = [(142.0, 119.0), (160.0, 130.0), (144.0, 145.0)];

pub fn atlas() -> Image {
    let mut img = Image::new(ATLAS_W, ATLAS_H);
    let c = 128.0;
    let (outer, inner) = (octagon(127.0), octagon(115.0));
    let tri = triangle();
    let tri_px = |s: f64| tri.map(|(x, y)| (256.0 + 128.0 + (x - 0.5) * 256.0 * s, 128.0 + (y - 0.5) * 256.0 * s));
    let (t_out, t_in) = (tri_px(1.0), tri_px(0.62));
    let warn = warning();
    let warn_px = |s: f64| warn.map(|(x, y)| (128.0 + (x - 0.5) * 256.0 * s, 128.0 + (y - 0.5) * 256.0 * s));
    let (w_out, w_in) = (warn_px(1.0), warn_px(0.62));
    for y in 0..ATLAS_H {
        for x in 0..ATLAS_W {
            let (fx, fy) = (x as f64 + 0.5, y as f64 + 0.5);
            let colour = if x < 256 {
                // Stop: a white rim round a red octagon.
                let (dx, dy) = (fx - c, fy - c);
                if inside(&inner, dx, dy) {
                    RED
                } else if inside(&outer, dx, dy) {
                    WHITE
                } else {
                    GREY
                }
            } else if x < 512 {
                // Give way: a red band round a white triangle.
                if inside(&t_in, fx, fy) {
                    WHITE
                } else if inside(&t_out, fx, fy) {
                    RED
                } else {
                    GREY
                }
            } else if x < 768 {
                if y < 128 {
                    // The digits' cells (drawn below) and the milestone's face.
                    WHITE
                } else if y < 192 {
                    GREY
                } else {
                    RED
                }
            } else {
                // Bend warnings: a red band round a white triangle, point up.
                let lx = (x % 256) as f64 + 0.5;
                if inside(&w_in, lx, fy) {
                    WHITE
                } else if inside(&w_out, lx, fy) {
                    RED
                } else {
                    GREY
                }
            };
            img.put(x, y, colour);
        }
    }
    // The bend arrows: the right one as drawn, the left one mirrored.
    for (x0, mirror) in [(BEND_RIGHT_X, false), (BEND_LEFT_X, true)] {
        let at = |&(x, y): &(f64, f64)| (x0 + if mirror { 256.0 - x } else { x }, y);
        stroke(&mut img, &BEND_ARROW.iter().map(at).collect::<Vec<_>>(), 10.0, BLACK);
        stroke(&mut img, &BEND_HEAD.iter().map(at).collect::<Vec<_>>(), 10.0, BLACK);
    }
    // STOP across the octagon's middle: 4 letters of 5 dots and a gap, 8 px a dot.
    text(&mut img, "STOP", 128 - (4 * 6 - 1) * 8 / 2, 128 - 7 * 8 / 2, 8, WHITE);
    // The digits, each centred in its cell.
    for d in 0..10u32 {
        let ch = char::from_digit(d, 10).expect("a digit");
        text(
            &mut img,
            &ch.to_string(),
            512 + d * DIGIT_W + (DIGIT_W - 5 * 4) / 2,
            (DIGIT_H - 7 * 4) / 2,
            4,
            BLACK,
        );
    }
    img
}

/// `sign_###` meshes (kind `Sign`, with the atlas as image `image`): style 0 the stops and
/// give-ways, style 1 the milestones.
pub fn meshes(signs: &[Sign], image: usize) -> Vec<Mesh> {
    let mut regulatory = Mesh::new("sign_000", Kind::Sign);
    let mut miles = Mesh::new("sign_001", Kind::Sign);
    miles.style = 1;
    for s in signs {
        match s.kind {
            SignKind::Stop | SignKind::GiveWay | SignKind::BendLeft | SignKind::BendRight => {
                plate_sign(&mut regulatory, s)
            }
            SignKind::Milestone => milestone(&mut miles, s),
        }
    }
    let mut out = Vec::new();
    for mut m in [regulatory, miles] {
        if !m.triangles.is_empty() {
            m.image = Some(image);
            m.cast_shadows = true;
            m.view_distance = Some(400.0);
            out.push(m);
        }
    }
    out
}

/// A flat polygon facing `normal`: `corners` in the sign's own (across, up) coordinates around its
/// centre `c`, mapped to atlas pixels by `px`.
fn polygon(
    m: &mut Mesh,
    c: [f64; 3],
    across: (f64, f64),
    corners: &[(f64, f64)],
    px: impl Fn(f64, f64) -> (f64, f64),
    normal: [f32; 3],
) {
    let first = m.positions.len() as u32;
    for &(a, u) in corners {
        let (x, y) = px(a, u);
        m.push_vertex(local(c[0] + across.0 * a, c[1] + across.1 * a, c[2] + u), uv(x, y));
    }
    let n = corners.len();
    for _ in 0..n {
        m.normals.pop();
    }
    m.normals.extend(std::iter::repeat_n(normal, n));
    // A fan, wound so its front faces `normal`.
    for k in 1..n as u32 - 1 {
        let (a, b, d) = (first, first + k, first + k + 1);
        let p = |i: u32| m.positions[i as usize];
        let (e1, e2) = (
            [0, 1, 2].map(|j| p(b)[j] - p(a)[j]),
            [0, 1, 2].map(|j| p(d)[j] - p(a)[j]),
        );
        let cross = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        if cross[0] * normal[0] + cross[1] * normal[1] + cross[2] * normal[2] >= 0.0 {
            m.triangles.push([a, b, d]);
        } else {
            m.triangles.push([a, d, b]);
        }
    }
}

/// A square post from below the ground up to `top`, grey all round.
fn post(m: &mut Mesh, base: [f64; 3], top: f64) {
    let h = POST_HALF_M;
    let g = |x: f64, y: f64| (512.0 + 64.0 + x * 0.0, 160.0 + y * 0.0);
    for (dx, dy) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
        let c = [base[0] + dx * h, base[1] + dy * h, base[2]];
        let corners = [(-h, -0.3), (h, -0.3), (h, top), (-h, top)];
        polygon(m, c, (-dy, dx), &corners, g, [dx as f32, dy as f32, 0.0]);
    }
}

fn plate_sign(m: &mut Mesh, s: &Sign) {
    post(m, s.pos, PLATE_CENTRE_M + PLATE_M * 0.3);
    // Across the face: to the right of someone looking at it (who looks along -face).
    let across = (-s.face.1, s.face.0);
    let front = [
        s.pos[0] + s.face.0 * 0.05,
        s.pos[1] + s.face.1 * 0.05,
        s.pos[2] + PLATE_CENTRE_M,
    ];
    let back = [
        s.pos[0] + s.face.0 * 0.04,
        s.pos[1] + s.face.1 * 0.04,
        s.pos[2] + PLATE_CENTRE_M,
    ];
    let normal = [s.face.0 as f32, s.face.1 as f32, 0.0];
    let behind = [-normal[0], -normal[1], 0.0];
    let corners: Vec<(f64, f64)> = match s.kind {
        SignKind::Stop => octagon(PLATE_M / 2.0).to_vec(),
        SignKind::BendLeft | SignKind::BendRight => warning()
            .iter()
            .map(|&(x, y)| ((x - 0.5) * PLATE_M, (0.5 - y) * PLATE_M))
            .collect(),
        _ => triangle()
            .iter()
            .map(|&(x, y)| ((x - 0.5) * PLATE_M, (0.5 - y) * PLATE_M))
            .collect(),
    };
    let face_px = |a: f64, u: f64| match s.kind {
        // The atlas's octagon has a 127 px "radius" for the plate's half.
        SignKind::Stop => (128.0 + a / (PLATE_M / 2.0) * 127.0, 128.0 - u / (PLATE_M / 2.0) * 127.0),
        SignKind::BendLeft => (BEND_LEFT_X + 128.0 + a / PLATE_M * 256.0, 128.0 - u / PLATE_M * 256.0),
        SignKind::BendRight => (BEND_RIGHT_X + 128.0 + a / PLATE_M * 256.0, 128.0 - u / PLATE_M * 256.0),
        _ => (384.0 + a / PLATE_M * 256.0, 128.0 - u / PLATE_M * 256.0),
    };
    polygon(m, front, across, &corners, face_px, normal);
    polygon(m, back, across, &corners, |_, _| (576.0, 160.0), behind);
}

fn milestone(m: &mut Mesh, s: &Sign) {
    // A block standing with its faces along the road, white with a red cap, the kilometre on both
    // faces.
    let (f, across) = (s.face, (-s.face.1, s.face.0));
    let (w, hgt, t) = (MILESTONE_W / 2.0, MILESTONE_H, MILESTONE_T / 2.0);
    let white = |_: f64, _: f64| (640.0, 80.0);
    let red = |_: f64, _: f64| (640.0, 224.0);
    for side in [1.0, -1.0] {
        let normal = [(f.0 * side) as f32, (f.1 * side) as f32, 0.0];
        let c = [s.pos[0] + f.0 * t * side, s.pos[1] + f.1 * t * side, s.pos[2]];
        let ax = (across.0 * side, across.1 * side);
        polygon(
            m,
            c,
            ax,
            &[(-w, -0.3), (w, -0.3), (w, hgt - 0.15), (-w, hgt - 0.15)],
            white,
            normal,
        );
        polygon(
            m,
            c,
            ax,
            &[(-w, hgt - 0.15), (w, hgt - 0.15), (w, hgt), (-w, hgt)],
            red,
            normal,
        );
        // The digits, 9 cm wide, centred at two thirds of the height, 1 mm proud of the face.
        let n = s.label.chars().count() as f64;
        let cw = 0.09;
        for (k, ch) in s.label.chars().enumerate() {
            let d = ch.to_digit(10).unwrap_or(0) as f64;
            let a0 = -n * cw / 2.0 + k as f64 * cw;
            let cell = |a: f64, u: f64| {
                let fx = (a - a0) / cw;
                let fy = 1.0 - (u - (hgt * 0.55 - 0.075)) / 0.15;
                (512.0 + d * DIGIT_W as f64 + fx * DIGIT_W as f64, fy * DIGIT_H as f64)
            };
            let cd = [c[0] + f.0 * 0.001 * side, c[1] + f.1 * 0.001 * side, c[2]];
            let (u0, u1) = (hgt * 0.55 - 0.075, hgt * 0.55 + 0.075);
            polygon(
                m,
                cd,
                ax,
                &[(a0, u0), (a0 + cw, u0), (a0 + cw, u1), (a0, u1)],
                cell,
                normal,
            );
        }
    }
    // The sides and top, white.
    for side in [1.0, -1.0] {
        let normal = [(across.0 * side) as f32, (across.1 * side) as f32, 0.0];
        let c = [s.pos[0] + across.0 * w * side, s.pos[1] + across.1 * w * side, s.pos[2]];
        polygon(
            m,
            c,
            (f.0, f.1),
            &[(-t, -0.3), (t, -0.3), (t, hgt), (-t, hgt)],
            white,
            normal,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::Surface;

    /// A stage running east along y = 0, 400 m, 6 m wide; a side road leaving north at 200 m.
    fn setup() -> (Profile, Vec<SideRoad>) {
        let p = Profile::build(&[(0.0, 0.0), (400.0, 0.0)], &[6.0], |_, _| 100.0);
        let side = vec![SideRoad {
            line: vec![(200.0, 0.0), (200.0, 60.0)],
            width: 5.0,
            surface: Surface::Asphalt,
        }];
        (p, side)
    }

    #[test]
    fn a_stop_faces_the_drivers_coming_up_to_the_stage_on_their_right() {
        let (p, side) = setup();
        let nodes = vec![(SignKind::Stop, 200.5, 8.0, String::new())];
        let s = &place(&p, &side, &nodes, 100.0, |_, _| 100.0)[0];
        // Drivers come south; the sign looks north at them and stands west of the road (their right).
        assert_eq!(s.face, (0.0, 1.0));
        assert!((s.pos[0] - (200.0 - 2.5 - SIGN_OUT_M)).abs() < 1e-6, "{:?}", s.pos);
        assert!((s.pos[1] - 8.0).abs() < 1e-6);
    }

    #[test]
    fn signs_off_the_side_roads_or_twice_mapped_are_left_out() {
        let (p, side) = setup();
        let nodes = vec![
            (SignKind::GiveWay, 100.0, 1.0, String::new()),
            (SignKind::GiveWay, 200.0, 10.0, String::new()),
            (SignKind::GiveWay, 200.0, 11.0, String::new()),
        ];
        assert_eq!(place(&p, &side, &nodes, 100.0, |_, _| 100.0).len(), 1);
    }

    #[test]
    fn a_milestone_stands_beyond_the_verge_on_its_side() {
        let (p, side) = setup();
        let nodes = vec![(SignKind::Milestone, 300.0, -5.0, "12".to_string())];
        let s = &place(&p, &side, &nodes, 100.0, |_, _| 100.0)[0];
        assert!((s.pos[1] + (3.0 + VERGE + 0.6)).abs() < 0.1, "{:?}", s.pos);
        assert_eq!(s.label, "12");
    }

    #[test]
    fn bend_warnings_stand_before_the_bend_on_the_right_facing_the_drivers() {
        let (p, side) = setup();
        // Hairpins at 250 m (left) and 300 m (too close after the first) on a road running east.
        let s = bends(
            &p,
            &[(250.0, true), (300.0, false)],
            (60.0, 340.0),
            &side,
            100.0,
            |_, _| 100.0,
        );
        assert_eq!(s.len(), 1, "{s:?}");
        assert_eq!(s[0].kind, SignKind::BendLeft);
        assert!((s[0].pos[0] - (250.0 - BEND_WARN_M)).abs() < 2.5, "{:?}", s[0].pos);
        // Driving east, the right is south; the face looks west, back at the drivers.
        assert!(s[0].pos[1] < -3.0);
        assert!((s[0].face.0 + 1.0).abs() < 1e-6);
        // None before the start gate.
        assert!(bends(&p, &[(100.0, true)], (60.0, 340.0), &side, 100.0, |_, _| 100.0).is_empty());
    }

    #[test]
    fn the_atlas_draws_the_faces_and_digits() {
        let img = atlas();
        // The T's stem: second letter, middle column, a few rows down.
        let (x0, y0) = (128 - (4 * 6 - 1) * 8 / 2, 128 - 7 * 8 / 2);
        assert_eq!(img.get(x0 + (6 + 2) * 8 + 4, y0 + 3 * 8 + 4), WHITE, "a letter of STOP");
        assert_eq!(img.get(x0 + 5 * 8 + 4, y0 + 3 * 8 + 4), RED, "between two letters");
        assert_eq!(img.get(128, 20), RED, "the octagon's top");
        assert_eq!(img.get(2, 2), GREY, "outside the octagon");
        assert_eq!(img.get(384, 70), WHITE, "inside the triangle");
        // The bend arrows: black on the right one where drawn, mirrored on the left.
        let (ax, ay) = (BEND_ARROW[1].0 as u32, BEND_ARROW[1].1 as u32);
        assert_eq!(img.get(1024 + ax, ay), BLACK);
        assert_eq!(img.get(768 + 256 - ax, ay), BLACK);
        assert_eq!(
            img.get(1024 + 128, 100),
            WHITE,
            "the triangle's inside, above the arrow"
        );
        assert_eq!(img.get(1024 + 128, 40), RED, "the band near its point");
        // Digit 1's stem in its cell.
        let x = 512 + DIGIT_W + (DIGIT_W - 20) / 2 + 2 * 4 + 1;
        assert_eq!(img.get(x, (DIGIT_H - 28) / 2 + 12), BLACK);
    }

    #[test]
    fn the_stop_reads_left_to_right_from_the_front() {
        // Facing north: someone reading it looks south, so its right is west, and the S (left
        // of the plate, u small) must be east of the P.
        let s = Sign {
            kind: SignKind::Stop,
            pos: [0.0, 0.0, 0.0],
            face: (0.0, 1.0),
            label: String::new(),
        };
        let m = &meshes(&[s], 0)[0];
        let front: Vec<usize> = (0..m.positions.len())
            .filter(|&i| m.normals[i][1] > 0.9 && m.positions[i][2] > 1.5)
            .collect();
        let east = front
            .iter()
            .max_by(|a, b| m.positions[**a][0].total_cmp(&m.positions[**b][0]))
            .unwrap();
        let west = front
            .iter()
            .min_by(|a, b| m.positions[**a][0].total_cmp(&m.positions[**b][0]))
            .unwrap();
        assert!(
            m.uvs[*east][0] < m.uvs[*west][0],
            "the plate's left (S) is to the reader's left, east"
        );
    }

    #[test]
    fn a_milestone_reads_its_number_in_order_from_both_faces() {
        // Faces along the road, which runs east: one face looks east, the other west.
        let s = Sign {
            kind: SignKind::Milestone,
            pos: [0.0, 0.0, 0.0],
            face: (1.0, 0.0),
            label: "12".into(),
        };
        let m = &meshes(&[s], 0)[0];
        for look in [1.0f32, -1.0] {
            // The digit quads on this face: vertices whose u lies in the digit cells.
            let cell = |i: usize| ((m.uvs[i][0] * ATLAS_W as f32 - 512.0) / DIGIT_W as f32).floor() as i32;
            let digits: Vec<usize> = (0..m.positions.len())
                .filter(|&i| m.normals[i][0] * look > 0.9 && m.uvs[i][1] * (ATLAS_H as f32) < DIGIT_H as f32 + 1.0)
                .filter(|&i| (0..10).contains(&cell(i)))
                .collect();
            let centre = |d: i32| {
                let v: Vec<f32> = digits
                    .iter()
                    .filter(|&&i| cell(i) == d)
                    .map(|&i| m.positions[i][1])
                    .collect();
                v.iter().sum::<f32>() / v.len() as f32
            };
            // Reading a face that looks east you look west: your left is south (y smaller). So "1"
            // is south of "2"; on the west face, north of it.
            let (one, two) = (centre(1), centre(2));
            if look > 0.0 {
                assert!(one < two, "{one} {two}")
            } else {
                assert!(one > two, "{one} {two}")
            }
        }
    }

    #[test]
    fn sign_meshes_face_their_way() {
        let s = Sign {
            kind: SignKind::Stop,
            pos: [0.0, 0.0, 0.0],
            face: (0.0, 1.0),
            label: String::new(),
        };
        let m = &meshes(&[s], 3)[0];
        assert_eq!((m.kind, m.image), (Kind::Sign, Some(3)));
        // The face's triangles turn their front north.
        let north = m.triangles.iter().filter(|t| {
            let p = |i: u32| m.positions[i as usize];
            let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
            let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            (e1[2] * e2[0] - e1[0] * e2[2]) > 1e-4 && a[2] > 1.5
        });
        assert!(north.count() >= 6);
    }
}
