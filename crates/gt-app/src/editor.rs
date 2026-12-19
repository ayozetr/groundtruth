//! Marking and reviewing a stage: the map with its start, vias and finish; a side panel with the
//! points or the roadbook; and the sheet's legend with what the track will have.

use crate::app::{App, Screen, SideTab};
use crate::library::Ways;
use crate::text::{self, km, num, t};
use crate::{draw, theme};
use egui::{Align2, Color32, DragPanButtons, FontId, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};
use walkers::{Map, Projector, lat_lon};

/// The legend's width, in points.
pub const LEGEND_W: f32 = 300.0;
/// How close the pointer must be to a waypoint to pick it up, in pixels.
const PICK_PX: f32 = 12.0;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    // Ctrl+Z undoes a change to the points, unless a text field is taking the keys.
    let typing = ui.ctx().memory(|m| m.focused().is_some());
    if !typing && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
        app.undo(ui.ctx());
    }
    side_panel(app, ui);
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(theme::PAPER))
        .show(ui, |ui| {
            map(app, ui);
        });
    legend(app, ui);
}

fn point_label(k: usize, n: usize) -> String {
    if k == 0 {
        t("Salida", "Start").into()
    } else if k + 1 == n {
        t("Llegada", "Finish").into()
    } else {
        format!("{} {k}", t("Paso", "Via"))
    }
}

fn side_panel(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    egui::Panel::left("side")
        .exact_size(320.0)
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(theme::BOX)
                .inner_margin(egui::Margin::symmetric(18, 16))
                .stroke(Stroke::new(theme::BORDER, theme::INK)),
        )
        .show(ui, |ui| {
            if ui
                .add(egui::Button::new(theme::muted(t("‹ Tus tramos", "‹ Your stages"))).frame(false))
                .clicked()
            {
                app.save();
                app.screen = Screen::Home;
            }
            ui.add_space(4.0);
            let name = egui::TextEdit::singleline(&mut app.stage.name)
                .hint_text(t("Nombre del tramo", "Stage name"))
                .font(FontId::new(22.0, theme::heavy()))
                .frame(egui::Frame::NONE)
                .desired_width(f32::INFINITY);
            if ui.add(name).lost_focus() {
                app.save();
            }
            ui.label(status(app));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let mut edited = false;
                for (field, hint) in [
                    (&mut app.stage.city, t("Lugar", "Place")),
                    (&mut app.stage.country, t("País", "Country")),
                ] {
                    edited |= ui
                        .add(egui::TextEdit::singleline(field).hint_text(hint).desired_width(128.0))
                        .on_hover_text(t("Como aparece en el juego", "As the game shows it"))
                        .lost_focus();
                }
                if edited {
                    app.save();
                }
            });
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                ui.selectable_value(&mut app.tab, SideTab::Points, theme::strong(t("Puntos", "Points")));
                let notes = app.planned.as_ref().map(|p| p.notes.len()).unwrap_or(0);
                let roadbook = format!("{} ({notes})", t("Libro de ruta", "Roadbook"));
                ui.add_enabled_ui(notes > 0, |ui| {
                    ui.selectable_value(&mut app.tab, SideTab::Roadbook, theme::strong(roadbook));
                });
            });
            ui.separator();
            match app.tab {
                SideTab::Points => points(app, ui, &ctx),
                SideTab::Roadbook => roadbook(app, ui),
            }
        });
}

/// One line under the name: what the route is, or what is happening to it.
fn status(app: &App) -> egui::RichText {
    let n = app.stage.waypoints.len();
    if n == 0 {
        return theme::muted(t(
            "Haz clic en el mapa donde empieza el tramo.",
            "Click the map where the stage starts.",
        ));
    }
    if n == 1 {
        return theme::muted(t("Ahora haz clic donde acaba.", "Now click where it ends."));
    }
    if let Some(e) = &app.plan_error {
        return egui::RichText::new(format!("{} {e}", t("No se encontró la ruta:", "No route found:")))
            .color(theme::ROAD);
    }
    if app.planning {
        return theme::muted(t(
            "Buscando la ruta por las carreteras…",
            "Finding the route along the roads…",
        ));
    }
    match &app.stage.summary {
        Some(s) => {
            let road = s
                .roads
                .first()
                .map(|r| format!(" {} {r}", t("por", "on")))
                .unwrap_or_default();
            theme::muted(format!("{}{road}", km(s.length_m)))
        }
        None => theme::muted(""),
    }
}

fn points(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    let n = app.stage.waypoints.len();
    let mut remove = None;
    egui::ScrollArea::vertical()
        // Room below for the undo button and two or three lines of help.
        .max_height(ui.available_height() - 130.0)
        .show(ui, |ui| {
            for k in 0..n {
                let [lat, lon] = app.stage.waypoints[k];
                let here = app.hover_point == Some(k) || app.dragging == Some(k);
                let frame = egui::Frame::new()
                    .fill(if here { theme::HERE } else { Color32::TRANSPARENT })
                    .inner_margin(egui::Margin::symmetric(6, 4));
                frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(theme::strong(point_label(k, n)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button("×")
                                .on_hover_text(t("Quitar este punto", "Remove this point"))
                                .clicked()
                            {
                                remove = Some(k);
                            }
                            ui.label(theme::muted(format!("{lat:.5}, {lon:.5}")).size(15.0));
                        });
                    });
                });
            }
        });
    if let Some(k) = remove {
        app.remember();
        app.stage.waypoints.remove(k);
        app.dragging = None;
        app.hover_point = None;
        app.changed(ctx);
    }
    ui.add_space(8.0);
    if ui
        .add_enabled(!app.history.is_empty(), egui::Button::new(t("Deshacer", "Undo")))
        .on_hover_text("Ctrl+Z")
        .clicked()
    {
        app.undo(ctx);
    }
    ui.label(theme::muted(if n < 2 {
        ""
    } else {
        t(
            "Clic en el mapa: añade un paso. Arrastra un punto para moverlo; clic derecho para quitarlo.",
            "Click the map to add a via. Drag a point to move it; right-click to remove it.",
        )
    }));
}

fn roadbook(app: &mut App, ui: &mut egui::Ui) {
    let Some(p) = &app.planned else { return };
    let row_h = 46.0;
    let mut picked = None;
    // The height profile the way the notes read, with the picked bend marked.
    let down = app.stage.settings.ways == Ways::Down;
    let length = p.summary.length_m.max(1.0);
    let profile: Vec<[f64; 2]> = if down {
        p.summary.profile.iter().rev().map(|q| [length - q[0], q[1]]).collect()
    } else {
        p.summary.profile.clone()
    };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    draw::profile(ui.painter(), &profile, rect, true);
    // Notes count from the start gate; the profile is the whole road.
    let gate = gt_track::layout::START_GATE_M;
    for n in p.notes.iter().filter(|n| n.grade == 1) {
        let x = rect.left() + ((n.start + gate) / length) as f32 * rect.width();
        ui.painter().line_segment(
            [pos2(x, rect.bottom() - 6.0), pos2(x, rect.bottom())],
            Stroke::new(2.0, theme::ROAD),
        );
    }
    if let Some(n) = app.note.and_then(|k| p.notes.get(k)) {
        let x = rect.left() + ((n.start + gate) / length) as f32 * rect.width();
        ui.painter().line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            Stroke::new(2.0, theme::MARK),
        );
    }
    ui.label(
        theme::muted(format!(
            "{} {}",
            km(p.timed_m),
            t("cronometrados, de la salida a la meta", "timed, start gate to finish")
        ))
        .size(14.0),
    );
    if app.stage.settings.ways == Ways::Both {
        ui.label(
            theme::muted(t(
                "En el sentido marcado; el otro, al revés.",
                "As marked; the other way reads backwards.",
            ))
            .size(14.0),
        );
    }
    if ui
        .add(egui::Button::new(theme::muted(t("Exportar a texto…", "Export as text…")).size(14.0)).frame(false))
        .on_hover_text(t("Para imprimirlo o pasarlo", "To print it or pass it on"))
        .clicked()
    {
        let text = text::roadbook(&app.stage.name, p.timed_m, &p.notes);
        match crate::library::save_roadbook(&app.stage.id, &text) {
            Ok(path) => crate::library::open_path(&path),
            Err(e) => app.plan_error = Some(format!("{e:#}")),
        }
    }
    let Some(p) = &app.planned else { return };
    ui.add_space(4.0);
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show_rows(ui, row_h, p.notes.len(), |ui, range| {
            for k in range {
                let n = &p.notes[k];
                let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                let painter = ui.painter();
                if app.note == Some(k) {
                    painter.rect_filled(rect, 0.0, theme::HERE);
                } else if response.hovered() {
                    painter.rect_filled(rect, 0.0, theme::PAPER);
                }
                painter.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, theme::RULE));
                let mid = rect.center().y;
                let notes_font = |size| FontId::new(size, theme::notes());
                painter.text(
                    pos2(rect.left() + 4.0, mid),
                    Align2::LEFT_CENTER,
                    num(n.start / 1000.0, 2),
                    notes_font(16.0),
                    theme::INK,
                );
                painter.line_segment(
                    [
                        pos2(rect.left() + 50.0, rect.top()),
                        pos2(rect.left() + 50.0, rect.bottom()),
                    ],
                    Stroke::new(1.0, theme::RULE),
                );
                let tulip = Rect::from_center_size(pos2(rect.left() + 76.0, mid), vec2(36.0, 36.0));
                draw::tulip(painter, tulip, n, theme::INK);
                painter.text(
                    pos2(rect.left() + 104.0, mid),
                    Align2::LEFT_CENTER,
                    text::note(n),
                    notes_font(19.0),
                    theme::INK,
                );
                painter.text(
                    pos2(rect.right() - 6.0, mid),
                    Align2::RIGHT_CENTER,
                    text::to_next(n),
                    notes_font(15.0),
                    theme::MUTED,
                );
                if response.clicked() {
                    picked = Some(k);
                }
            }
        });
    if let Some(k) = picked {
        app.note = Some(k);
        let at = p.note_at[k];
        app.map.center_at(lat_lon(at.lat, at.lon));
        if app.map.zoom() < 15.0 {
            let _ = app.map.set_zoom(15.0);
        }
    }
}

fn map(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let rect = ui.available_rect_before_wrap();
    if app.fit_map
        && let Some(s) = &app.stage.summary
    {
        // The legend covers the map's right-hand side: fit the route in what is left.
        let free = Rect::from_min_max(rect.min, pos2(rect.right() - LEGEND_W - 36.0, rect.bottom()));
        fit(&mut app.map, &s.route, free, rect);
        app.fit_map = false;
    }
    // Over a waypoint, dragging moves it instead of the map.
    let pointer = ctx.pointer_hover_pos();
    if app.dragging.is_none() {
        app.hover_point = pointer.and_then(|q| nearest(&app.marker_pos, q));
    }
    let pan = if app.hover_point.is_some() || app.dragging.is_some() {
        DragPanButtons::empty()
    } else {
        DragPanButtons::PRIMARY
    };
    let slot = match app.basemap {
        crate::basemap::Basemap::Ign => &mut app.ign,
        crate::basemap::Basemap::OpenTopo => &mut app.topo,
    };
    let attribution = slot.as_ref().map_or("", |t| walkers::Tiles::attribution(t).text);
    let here = lat_lon(
        app.stage.waypoints.first().map_or(40.2, |p| p[0]),
        app.stage.waypoints.first().map_or(-3.7, |p| p[1]),
    );

    let mut changed = false;
    // The map borrows these while the closure below uses the rest of the app.
    let mut tiles = slot.take();
    let mut memory = std::mem::take(&mut app.map);
    let layer = tiles.as_mut().map(|t| t as &mut dyn walkers::Tiles);
    Map::new(layer, &mut memory, here)
        .zoom_with_ctrl(false)
        .drag_pan_buttons(pan)
        .show(ui, |ui, response, projector, _memory| {
            let painter = ui.painter();
            if let Some(p) = &app.planned {
                let pts: Vec<Pos2> = p
                    .plan
                    .points()
                    .iter()
                    .map(|q| projector.project(lat_lon(q.lat, q.lon)).to_pos2())
                    .collect();
                draw::road(painter, &pts, 3.5, false);
                if let Some(k) = app.note {
                    let at = p.note_at[k];
                    painter.circle_stroke(
                        projector.project(lat_lon(at.lat, at.lon)).to_pos2(),
                        13.0,
                        Stroke::new(4.0, theme::MARK),
                    );
                }
            }
            app.marker_pos = app
                .stage
                .waypoints
                .iter()
                .map(|w| projector.project(lat_lon(w[0], w[1])).to_pos2())
                .collect();
            markers(painter, &app.marker_pos, app.hover_point.or(app.dragging));

            changed = interact(app, response, projector);
        });
    match app.basemap {
        crate::basemap::Basemap::Ign => app.ign = tiles,
        crate::basemap::Basemap::OpenTopo => app.topo = tiles,
    }
    app.map = memory;
    // Required by the map's terms: who drew it.
    let foot = Rect::from_min_size(pos2(rect.left(), rect.bottom() - 20.0), vec2(rect.width(), 20.0));
    let painter = ui.painter();
    painter.rect_filled(foot, 0.0, Color32::from_rgba_unmultiplied(0xfb, 0xfc, 0xfa, 220));
    painter.text(
        pos2(foot.left() + 8.0, foot.center().y),
        Align2::LEFT_CENTER,
        attribution,
        FontId::new(12.0, egui::FontFamily::Proportional),
        theme::MUTED,
    );
    if changed {
        app.changed(&ctx);
    }
    search_box(app, rect, &ctx);
    basemap_switch(app, rect, &ctx);
}

/// Which map is underneath, in the bottom-right corner above the credits.
fn basemap_switch(app: &mut App, map: Rect, ctx: &egui::Context) {
    use crate::basemap::Basemap;
    egui::Area::new(egui::Id::unique("basemap"))
        .anchor(
            Align2::RIGHT_BOTTOM,
            vec2(-(ctx.content_rect().right() - map.right()) - 12.0, -30.0),
        )
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(theme::BOX)
                .stroke(Stroke::new(theme::BORDER, theme::INK))
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for b in [Basemap::Ign, Basemap::OpenTopo] {
                            ui.selectable_value(&mut app.basemap, b, b.label());
                        }
                    });
                });
        });
}

/// A search box in the map's top-left corner: type a place, press Enter, pick a result.
/// The search box's width on a map `map_w` wide: up to 300, leaving the legend its room.
pub fn search_width(map_w: f32) -> f32 {
    // The legend: its width, its frame and its 18 px from the edge; then the box's own 16 px
    // margin and frame, and a clear gap between the two.
    let legend = LEGEND_W + 36.0 + 18.0;
    (map_w - legend - 16.0 - 20.0 - 24.0).clamp(150.0, 300.0)
}

fn search_box(app: &mut App, map: Rect, ctx: &egui::Context) {
    egui::Area::new(egui::Id::unique("search"))
        .fixed_pos(map.min + vec2(16.0, 16.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(theme::BOX)
                .stroke(Stroke::new(theme::BORDER, theme::INK))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    // Narrower when the map is, so it never runs under the legend.
                    ui.set_width(search_width(map.width()));
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut app.search.text)
                            .hint_text(t("Buscar un lugar o una carretera", "Search for a place or a road"))
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY),
                    );
                    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        app.search.start(ctx);
                    }
                    if app.search.busy {
                        ui.label(theme::muted(t("Buscando…", "Searching…")));
                    }
                    if let Some(e) = &app.search.error {
                        ui.label(egui::RichText::new(e.as_str()).color(theme::ROAD).size(14.0));
                    }
                    let mut picked = None;
                    for (k, p) in app.search.results.iter().enumerate() {
                        ui.separator();
                        let short: String = p.name.chars().take(80).collect();
                        if ui
                            .add(egui::Label::new(short).sense(Sense::click()))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            picked = Some(k);
                        }
                    }
                    if let Some(k) = picked {
                        let at = app.search.results[k].at;
                        app.map.center_at(lat_lon(at.lat, at.lon));
                        let _ = app.map.set_zoom(14.0);
                        app.search.clear();
                    }
                });
        });
}

/// Start (open circle), finish (filled) and numbered vias.
fn markers(painter: &egui::Painter, pos: &[Pos2], here: Option<usize>) {
    let n = pos.len();
    for (k, &q) in pos.iter().enumerate() {
        let fill = if here == Some(k) { theme::MARK } else { theme::BOX };
        if k == 0 {
            painter.circle(q, 8.0, fill, Stroke::new(2.5, theme::INK));
        } else if k + 1 == n {
            painter.circle(
                q,
                8.0,
                if here == Some(k) { theme::MARK } else { theme::INK },
                Stroke::new(2.5, theme::INK),
            );
        } else {
            painter.circle(q, 10.0, fill, Stroke::new(1.8, theme::INK));
            painter.text(
                q,
                Align2::CENTER_CENTER,
                k.to_string(),
                FontId::new(12.0, theme::bold()),
                theme::INK,
            );
        }
    }
}

/// Clicks and drags on the map. Returns whether the waypoints changed.
fn interact(app: &mut App, response: &egui::Response, projector: &Projector) -> bool {
    let to_wp = |q: Pos2| {
        let p = projector.unproject(q.to_vec2());
        [p.y(), p.x()]
    };
    if response.drag_started() && app.hover_point.is_some() {
        app.remember();
        app.dragging = app.hover_point;
    }
    if let (Some(k), Some(q)) = (app.dragging, response.interact_pointer_pos()) {
        match app.stage.waypoints.get_mut(k) {
            Some(w) => *w = to_wp(q),
            None => app.dragging = None,
        }
    }
    if response.drag_stopped() && app.dragging.take().is_some() {
        return true;
    }
    if response.secondary_clicked()
        && let Some(k) = app.hover_point
        && k < app.stage.waypoints.len()
    {
        app.remember();
        app.stage.waypoints.remove(k);
        app.hover_point = None;
        app.dragging = None;
        return true;
    }
    if response.clicked()
        && app.hover_point.is_none()
        && let Some(q) = response.interact_pointer_pos()
    {
        let wp = to_wp(q);
        let w = &mut app.stage.waypoints;
        let k = if w.len() < 2 { w.len() } else { best_insert(w, wp) };
        app.remember();
        let w = &mut app.stage.waypoints;
        w.insert(k, wp);
        return w.len() >= 2;
    }
    false
}

fn nearest(pos: &[Pos2], q: Pos2) -> Option<usize> {
    pos.iter()
        .enumerate()
        .map(|(k, p)| (k, p.distance(q)))
        .filter(|(_, d)| *d < PICK_PX)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(k, _)| k)
}

/// Where a new point goes: between the two consecutive points it lengthens the chain least, or
/// before the start or after the finish when that lengthens it less (a click past the finish
/// extends the stage instead of folding it back).
pub fn best_insert(w: &[[f64; 2]], p: [f64; 2]) -> usize {
    let c = p[0].to_radians().cos();
    let d = |a: [f64; 2], b: [f64; 2]| ((a[0] - b[0]).powi(2) + ((a[1] - b[1]) * c).powi(2)).sqrt();
    let n = w.len();
    let cost = |k: usize| match k {
        0 => d(p, w[0]),
        k if k == n => d(w[n - 1], p),
        k => d(w[k - 1], p) + d(p, w[k]) - d(w[k - 1], w[k]),
    };
    (0..=n).min_by(|&i, &j| cost(i).total_cmp(&cost(j))).unwrap_or(n)
}

/// Centres and zooms the map so `route` fills `free`, a part of the map's `whole` rectangle.
fn fit(map: &mut walkers::MapMemory, route: &[[f64; 2]], free: Rect, whole: Rect) {
    if route.is_empty() {
        return;
    }
    let (la0, la1, lo0, lo1) = route
        .iter()
        .fold((90.0f64, -90.0f64, 180.0f64, -180.0f64), |(a, b, c, d), p| {
            (a.min(p[0]), b.max(p[0]), c.min(p[1]), d.max(p[1]))
        });
    let mid = (la0 + la1) / 2.0;
    // Pixels per degree of longitude at zoom z: 256 * 2^z / 360; latitude stretches by 1/cos.
    let zx = ((free.width() as f64 - 160.0).max(200.0) * 360.0 / (256.0 * (lo1 - lo0).max(1e-4))).log2();
    let zy = ((free.height() as f64 - 180.0).max(200.0) * 360.0 * mid.to_radians().cos()
        / (256.0 * (la1 - la0).max(1e-4)))
    .log2();
    let z = zx.min(zy).clamp(3.0, 16.0);
    let _ = map.set_zoom(z);
    // The map centres on its middle: move that point so the route's middle lands on `free`'s.
    let deg_per_px = 360.0 / (256.0 * 2f64.powf(z));
    let shift = (whole.center().x - free.center().x) as f64 * deg_per_px;
    map.center_at(lat_lon(mid, (lo0 + lo1) / 2.0 + shift));
}

/// The sheet's legend: what the track will have, and the button that builds it.
fn legend(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let before = app.stage.settings.clone();
    egui::Area::new(egui::Id::unique("legend"))
        .anchor(Align2::RIGHT_TOP, vec2(-18.0, 18.0))
        .order(egui::Order::Foreground)
        .show(&ctx, |ui| {
            theme::legend_frame().show(ui, |ui| {
                ui.set_width(LEGEND_W);
                ui.set_max_width(LEGEND_W);
                ui.label(theme::heading(t("Qué lleva la pista", "What the track has"), 20.0));
                ui.add_space(6.0);
                let app_has_evo = app.evo.is_some();
                let s = &mut app.stage.settings;
                swatch_row(ui, theme::ROAD, |ui| {
                    let combo = egui::ComboBox::from_id_salt("ways")
                        .selected_text(ways_text(s.ways))
                        .width(210.0)
                        .show_ui(ui, |ui| {
                            for w in [Ways::Up, Ways::Down, Ways::Both] {
                                ui.selectable_value(&mut s.ways, w, ways_text(w));
                            }
                        });
                    // Its name for screen readers: the choice shows only the current value.
                    combo.response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t("Sentido", "Direction"))
                    });
                });
                swatch_row(ui, theme::INK, |ui| {
                    ui.checkbox(
                        &mut s.racing_line,
                        t("La IA sigue la trazada", "The AI takes a racing line"),
                    );
                });
                swatch_row(ui, theme::BUILDING, |ui| {
                    ui.checkbox(&mut s.buildings, t("Edificios hasta", "Buildings up to"));
                    ui.add_enabled(
                        s.buildings,
                        egui::DragValue::new(&mut s.building_reach)
                            .range(20.0..=240.0)
                            .speed(5.0)
                            .suffix(" m"),
                    );
                });
                swatch_row(ui, theme::FOREST, |ui| {
                    ui.checkbox(&mut s.trees, t("Árboles hasta", "Trees up to"));
                    ui.add_enabled(
                        s.trees,
                        egui::DragValue::new(&mut s.tree_reach)
                            .range(20.0..=240.0)
                            .speed(5.0)
                            .suffix(" m"),
                    );
                });
                swatch_row(ui, theme::RAIL, |ui| {
                    ui.checkbox(
                        &mut s.barriers,
                        t("Guardarraíles, muros y señales", "Guardrails, walls and signs"),
                    );
                });
                swatch_row(ui, theme::ROAD, |ui| {
                    ui.checkbox(
                        &mut s.side_roads,
                        t("Cruces con otras carreteras", "Roads at the junctions"),
                    );
                });
                swatch_row(ui, theme::PHOTO, |ui| {
                    ui.checkbox(
                        &mut s.far_ground,
                        t("Terreno lejano (hasta 3 km)", "Far ground (out to 3 km)"),
                    );
                });
                swatch_row(ui, theme::PHOTO, |ui| {
                    ui.checkbox(&mut s.ortho, t("Ortofoto (en España)", "Aerial photo (in Spain)"));
                });
                if app_has_evo {
                    swatch_row(ui, theme::INK, |ui| {
                        ui.checkbox(
                            &mut s.evo,
                            t("También para EVO (en pruebas)", "Also for EVO (experimental)"),
                        );
                    });
                }
                swatch_row(ui, theme::CONTOUR, |ui| {
                    ui.label(t("Terreno a cada lado", "Ground either side"));
                    ui.add(
                        egui::DragValue::new(&mut s.reach)
                            .range(100.0..=500.0)
                            .speed(10.0)
                            .suffix(" m"),
                    );
                });
                ui.add_space(10.0);
                let ready = app.planned.is_some() && !app.planning && app.plan_error.is_none();
                ui.vertical_centered_justified(|ui| {
                    if theme::primary(ui, t("Construir el tramo", "Build the stage"), ready).clicked() {
                        app.save();
                        app.start_build(&ctx);
                    }
                });
                if let Some(p) = &app.planned {
                    let tight = p.notes.iter().filter(|n| n.grade == 1).count();
                    if tight > 0 {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                            ui.painter()
                                .circle(r.center(), 6.0, theme::MARK, Stroke::new(1.5, theme::INK));
                            ui.label(theme::muted(format!(
                                "{tight} {}",
                                t("horquillas de menos de 15 m de radio", "hairpins tighter than 15 m")
                            )));
                        });
                    }
                }
            });
        });
    let now = &app.stage.settings;
    if *now != before {
        // What was built no longer matches.
        app.stage.built = None;
        // The roadbook comes from the AI's line and the way the stage is driven.
        if now.racing_line != before.racing_line || now.ways != before.ways {
            app.replan(&ctx);
        }
    }
}

fn ways_text(w: Ways) -> &'static str {
    match w {
        Ways::Up => t("En el sentido marcado", "As marked"),
        Ways::Down => t("Al revés", "Reversed"),
        Ways::Both => t("En los dos sentidos", "Both ways"),
    }
}

/// A legend row: a colour key, then its controls.
fn swatch_row(ui: &mut egui::Ui, color: Color32, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(18.0, 22.0), Sense::hover());
        ui.painter().add(Shape::rect_filled(
            Rect::from_center_size(r.center(), vec2(18.0, 6.0)),
            0.0,
            color,
        ));
        add(ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_via_goes_between_the_points_it_lies_between() {
        let w = [[0.0, 0.0], [0.0, 1.0], [0.0, 2.0]];
        assert_eq!(best_insert(&w, [0.1, 0.5]), 1);
        assert_eq!(best_insert(&w, [0.1, 1.6]), 2);
    }

    #[test]
    fn a_click_past_either_end_extends_the_stage() {
        let w = [[0.0, 0.0], [0.0, 1.0]];
        assert_eq!(best_insert(&w, [0.0, 1.5]), 2);
        assert_eq!(best_insert(&w, [0.0, -0.4]), 0);
    }
}
