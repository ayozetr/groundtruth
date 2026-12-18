//! Drawing a stage without a map behind it: its route fitted in a box, its height profile, and the
//! roadbook's bend diagrams.

use crate::theme;
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use gt_track::pacenotes::{Note, Side};

/// `route` (lat, lon) fitted into `rect` with `pad`, north up, east right.
pub fn fit_route(route: &[[f64; 2]], rect: Rect, pad: f32) -> Vec<Pos2> {
    if route.is_empty() {
        return Vec::new();
    }
    let c = route[0][0].to_radians().cos();
    let xs = route.iter().map(|p| p[1] * c);
    let ys = route.iter().map(|p| p[0]);
    let (x0, x1) = xs.clone().fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
    let (y0, y1) = ys.fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(y), b.max(y)));
    let inner = rect.shrink(pad);
    let sc = ((inner.width() as f64) / (x1 - x0).max(1e-9)).min((inner.height() as f64) / (y1 - y0).max(1e-9));
    let ox = inner.center().x as f64 - (x0 + x1) / 2.0 * sc;
    let oy = inner.center().y as f64 + (y0 + y1) / 2.0 * sc;
    route
        .iter()
        .map(|p| pos2((ox + p[1] * c * sc) as f32, (oy - p[0] * sc) as f32))
        .collect()
}

/// A road as a map draws it: red on a paper-coloured casing, with start (open) and finish (filled).
pub fn road(painter: &Painter, pts: &[Pos2], width: f32, ends: bool) {
    if pts.len() < 2 {
        return;
    }
    painter.add(Shape::line(pts.to_vec(), Stroke::new(width + 4.0, theme::BOX)));
    painter.add(Shape::line(pts.to_vec(), Stroke::new(width, theme::ROAD)));
    if ends {
        let r = width + 2.5;
        painter.circle(pts[0], r, theme::BOX, Stroke::new(2.0, theme::INK));
        painter.circle_filled(pts[pts.len() - 1], r, theme::INK);
    }
}

/// A height profile filling `rect`: a brown line over a light wash.
pub fn profile(painter: &Painter, profile: &[[f64; 2]], rect: Rect, wash: bool) {
    if profile.len() < 2 {
        return;
    }
    let length = profile[profile.len() - 1][0].max(1.0);
    let (lo, hi) = profile
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    let span = (hi - lo).max(1.0);
    let pts: Vec<Pos2> = profile
        .iter()
        .map(|p| {
            pos2(
                rect.left() + (p[0] / length) as f32 * rect.width(),
                rect.bottom() - 2.0 - ((p[1] - lo) / span) as f32 * (rect.height() - 4.0),
            )
        })
        .collect();
    if wash {
        // One strip of triangles from the line down to the floor: no seams between columns.
        let fill = Color32::from_rgba_unmultiplied(0x9a, 0x6a, 0x44, 40);
        let mut mesh = egui::Mesh::default();
        for (k, q) in pts.iter().enumerate() {
            mesh.colored_vertex(*q, fill);
            mesh.colored_vertex(pos2(q.x, rect.bottom()), fill);
            if k > 0 {
                let a = 2 * k as u32;
                mesh.add_triangle(a - 2, a - 1, a);
                mesh.add_triangle(a - 1, a + 1, a);
            }
        }
        painter.add(Shape::mesh(mesh));
    }
    painter.add(Shape::line(pts, Stroke::new(1.6, theme::CONTOUR)));
}

/// A roadbook diagram for a bend: where you come in (a dot and a line up) and the way out, turned
/// further the tighter the bend.
pub fn tulip(painter: &Painter, rect: Rect, note: &Note, color: Color32) {
    let angle = match note.grade {
        1 => 165.0f32,
        2 => 120.0,
        3 => 90.0,
        4 => 60.0,
        5 => 40.0,
        _ => 22.0,
    }
    .to_radians()
        * if note.side == Side::Right { 1.0 } else { -1.0 };
    let s = rect.height().min(rect.width());
    let c = rect.center();
    let bottom = pos2(c.x, c.y + s * 0.42);
    let corner = pos2(c.x, c.y + s * 0.1);
    let out = corner + vec2(angle.sin(), -angle.cos()) * s * 0.36;
    let stroke = Stroke::new(3.0, color);
    painter.circle_filled(bottom, 3.0, color);
    painter.line_segment([bottom, corner], stroke);
    painter.line_segment([corner, out], stroke);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_fit_their_box_north_up() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0));
        // South-west to north-east.
        let pts = fit_route(&[[28.0, -16.0], [28.01, -15.99]], rect, 10.0);
        assert!(pts.iter().all(|p| rect.shrink(9.9).contains(*p)));
        assert!(pts[1].x > pts[0].x && pts[1].y < pts[0].y);
    }
}
