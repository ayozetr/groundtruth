//! A built track in 3D on its card: the light model the build wrote (`gt_mesh::preview`), seen
//! through an orbiting camera. Drawn with egui's own triangles, far to near (egui has no depth
//! buffer), the road and what stands on the ground pulled a little nearer so the ground under them
//! never covers them.

use gt_mesh::preview::{LAYER_OBJECT, LAYER_ROAD, Preview};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// Field of view, top to bottom.
const FOV_DEG: f32 = 50.0;
/// Nothing nearer than this is drawn.
const NEAR_M: f32 = 1.0;
/// How much nearer the road and the things standing up are sorted than they are.
const ROAD_BIAS_M: f32 = 9.0;
const OBJECT_BIAS_M: f32 = 5.0;

/// The camera: it looks at `target` from `distance` away, `yaw` round from the east and `pitch`
/// up from the ground.
#[derive(Clone, Copy, PartialEq)]
pub struct Camera {
    pub target: [f32; 3],
    pub distance: f32,
    pub yaw: f32,
    pub pitch: f32,
}

impl Camera {
    fn framing(p: &Preview) -> Self {
        let (mid, half) = p.bounds();
        Self {
            target: mid,
            distance: half * 1.4,
            yaw: -2.2,
            pitch: 0.65,
        }
    }

    /// The eye and its right, up and forward axes.
    fn axes(&self) -> ([f32; 3], [f32; 3], [f32; 3], [f32; 3]) {
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        let back = [cp * self.yaw.cos(), cp * self.yaw.sin(), sp];
        let eye = [0, 1, 2].map(|a| self.target[a] + back[a] * self.distance);
        let f = back.map(|v| -v);
        let r = norm([f[1], -f[0], 0.0]);
        let u = [
            r[1] * f[2] - r[2] * f[1],
            r[2] * f[0] - r[0] * f[2],
            r[0] * f[1] - r[1] * f[0],
        ];
        (eye, r, u, f)
    }
}

fn norm(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
    v.map(|x| x / l)
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A loaded preview and how it is being looked at.
pub struct State {
    path: PathBuf,
    modified: Option<SystemTime>,
    model: Arc<Preview>,
    home: Camera,
    pub camera: Camera,
    /// The last picture drawn, and for which camera and rectangle.
    drawn: Option<(Camera, egui::Rect, Arc<egui::Mesh>)>,
}

impl State {
    /// The preview at `path`, if one is there and reads.
    pub fn load(path: &Path) -> Option<Self> {
        let model = Preview::decode(&std::fs::read(path).ok()?)?;
        let home = Camera::framing(&model);
        Some(Self {
            path: path.to_path_buf(),
            modified: std::fs::metadata(path).and_then(|m| m.modified()).ok(),
            model: Arc::new(model),
            home,
            camera: home,
            drawn: None,
        })
    }

    /// Whether this is still the file at `path` as it is now (a rebuild writes a new one).
    pub fn is(&self, path: &Path) -> bool {
        self.path == path && self.modified == std::fs::metadata(path).and_then(|m| m.modified()).ok()
    }
}

/// The picture for `camera` in `rect`.
fn picture(model: &Preview, camera: &Camera, rect: egui::Rect) -> egui::Mesh {
    let (eye, r, u, f) = camera.axes();
    let focal = rect.height() / 2.0 / (FOV_DEG.to_radians() / 2.0).tan();
    let c = rect.center();
    // Every vertex in view space: across, up, depth.
    let view: Vec<[f32; 3]> = model
        .positions
        .iter()
        .map(|p| {
            let d = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
            [dot(d, r), dot(d, u), dot(d, f)]
        })
        .collect();
    let margin = rect.width().max(rect.height());
    let mut order: Vec<(f32, u32)> = Vec::with_capacity(model.triangles.len());
    for (k, t) in model.triangles.iter().enumerate() {
        let v = t.map(|i| view[i as usize]);
        if v.iter().any(|q| q[2] < NEAR_M) {
            continue;
        }
        // Wholly off one side of the picture: left out.
        let sx = v.map(|q| q[0] / q[2] * focal);
        let sy = v.map(|q| q[1] / q[2] * focal);
        if sx.iter().all(|x| *x < -margin) || sx.iter().all(|x| *x > margin) || sy.iter().all(|y| y.abs() > margin) {
            continue;
        }
        let bias = match model.layers.get(k).copied().unwrap_or(0) {
            LAYER_ROAD => ROAD_BIAS_M,
            LAYER_OBJECT => OBJECT_BIAS_M,
            _ => 0.0,
        };
        order.push(((v[0][2] + v[1][2] + v[2][2]) / 3.0 - bias, k as u32));
    }
    // Far to near.
    order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve(order.len() * 3);
    mesh.indices.reserve(order.len() * 3);
    for (_, k) in order {
        for i in model.triangles[k as usize] {
            let q = view[i as usize];
            let col = model.colours[i as usize];
            mesh.indices.push(mesh.vertices.len() as u32);
            mesh.vertices.push(egui::epaint::Vertex {
                pos: egui::pos2(c.x + q[0] / q[2] * focal, c.y - q[1] / q[2] * focal),
                uv: egui::epaint::WHITE_UV,
                color: egui::Color32::from_rgb(col[0], col[1], col[2]),
            });
        }
    }
    mesh
}

/// Draws the preview in `rect` and turns the camera with the pointer: drag to orbit, the right
/// button (or shift) to move across the ground, the wheel to come closer, a double click to go
/// back to the first view.
pub fn show(ui: &mut egui::Ui, rect: egui::Rect, state: &mut State) {
    let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
    let cam = &mut state.camera;
    let half = state.home.distance / 1.4;
    if response.dragged() {
        let d = response.drag_delta();
        let pan = response.dragged_by(egui::PointerButton::Secondary) || ui.input(|i| i.modifiers.shift);
        if pan {
            let k = cam.distance / rect.height().max(1.0);
            let (s, c) = cam.yaw.sin_cos();
            // Across the screen and into it, on the ground.
            cam.target[0] += (s * d.x - c * d.y) * k;
            cam.target[1] += (-c * d.x - s * d.y) * k;
        } else {
            cam.yaw -= d.x * 0.008;
            cam.pitch = (cam.pitch + d.y * 0.006).clamp(0.08, 1.5);
        }
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            cam.distance = (cam.distance * (-scroll * 0.002).exp()).clamp(half * 0.03, half * 4.0);
        }
    }
    if response.double_clicked() {
        *cam = state.home;
    }
    let fresh = match &state.drawn {
        Some((c, r, m)) if c == cam && *r == rect => m.clone(),
        _ => {
            let m = Arc::new(picture(&state.model, cam, rect));
            state.drawn = Some((*cam, rect, m.clone()));
            m
        }
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(178, 200, 222));
    painter.add(egui::Shape::Mesh(fresh));
    painter.text(
        rect.left_bottom() + egui::vec2(12.0, -10.0),
        egui::Align2::LEFT_BOTTOM,
        crate::text::t(
            "Arrastra para girar, rueda para acercar, botón derecho para desplazar",
            "Drag to turn, wheel to zoom, right button to move",
        ),
        egui::FontId::proportional(13.0),
        egui::Color32::from_rgb(40, 48, 58),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_road_is_drawn_after_the_ground_it_lies_on() {
        // A ground triangle whose middle (60 m north) is nearer than the road on it (62 m): sorted
        // by depth alone, the ground would cover the road.
        let mut p = Preview::default();
        for q in [[0.0, 40.0, 0.0], [100.0, 40.0, 0.0], [50.0, 100.0, 0.0]] {
            p.positions.push(q);
            p.colours.push([0, 200, 0]);
        }
        for q in [
            [40.0, 60.0, 0.3],
            [60.0, 60.0, 0.3],
            [60.0, 64.0, 0.3],
            [40.0, 64.0, 0.3],
        ] {
            p.positions.push(q);
            p.colours.push([80, 80, 80]);
        }
        p.triangles = vec![[0, 1, 2], [3, 4, 5], [3, 5, 6]];
        p.layers = vec![0, LAYER_ROAD, LAYER_ROAD];
        let cam = Camera {
            target: [50.0, 50.0, 0.0],
            distance: 120.0,
            yaw: -std::f32::consts::FRAC_PI_2,
            pitch: 0.3,
        };
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let m = picture(&p, &cam, rect);
        assert_eq!(m.indices.len(), 9);
        assert!(
            m.vertices[..3]
                .iter()
                .all(|v| v.color == egui::Color32::from_rgb(0, 200, 0))
        );
        assert!(
            m.vertices[3..]
                .iter()
                .all(|v| v.color == egui::Color32::from_rgb(80, 80, 80))
        );
        // Seen from the south, the far corner is higher up the picture than the near edge.
        let near = m.vertices[..2].iter().map(|v| v.pos.y).fold(f32::MIN, f32::max);
        assert!(m.vertices[2].pos.y < near);
    }

    #[test]
    fn nothing_behind_the_camera_is_drawn() {
        let p = Preview {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            colours: vec![[0; 3]; 3],
            triangles: vec![[0, 1, 2]],
            layers: vec![0],
        };
        let cam = Camera {
            target: [0.0, -100.0, 0.0],
            distance: 10.0,
            yaw: std::f32::consts::FRAC_PI_2,
            pitch: 0.1,
        };
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        assert!(picture(&p, &cam, rect).indices.is_empty());
    }
}
