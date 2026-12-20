//! What the menus and the HUD show of a layout: its minimap (a texture, and the numbers that place
//! cars on it), the outline the track menus draw, and the picture on its card.
//!
//! The game finds them by name, `<track>-<layout>` from the names shown (lower case, spaces as
//! underscores), under `uiresources\images\trackmaps` (minimap and outline) and
//! `uiresources\images\tracks` (card). The minimap's numbers were checked against the game's own:
//! a point (x, z) of the world is at `(x - min_x) * (2048 - 2 margin) / k_multiplier + margin +
//! offset_x` (and z alike) on a 2048 px square, north up, whatever the texture's real size.

use gt_ac::files::draw_line;
use gt_mesh::image::Image;

/// The minimap's square, as the numbers count it, and its margin.
const MAP_SPACE: f64 = 2048.0;
const MAP_MARGIN: i32 = 10;
/// The minimap texture's side (the game's are half the space too).
const MAP_PX: u32 = 1024;
const CARD_W: u32 = 1920;
const CARD_H: u32 = 1080;
/// The outline's box, as the game's own.
const SVG_W: f64 = 380.0;
const SVG_H: f64 = 240.0;

/// The numbers placing the world on a minimap: as `TrackLayoutImage`.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LayoutImage {
    pub margin: i32,
    pub min_x: f64,
    pub min_y: f64,
    pub k_multiplier: f64,
    pub offset_x: f64,
    pub offset_y: f64,
}

impl LayoutImage {
    /// Fits `xz` (the game's x and z), with `pad` metres round it, centred on the short side.
    pub fn fit(xz: &[(f64, f64)], pad: f64) -> Self {
        let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for &(x, z) in xz {
            lo = (lo.0.min(x - pad), lo.1.min(z - pad));
            hi = (hi.0.max(x + pad), hi.1.max(z + pad));
        }
        let (w, h) = (hi.0 - lo.0, hi.1 - lo.1);
        let k = w.max(h).max(1.0);
        let inner = MAP_SPACE - 2.0 * MAP_MARGIN as f64;
        LayoutImage {
            margin: MAP_MARGIN,
            min_x: lo.0,
            min_y: lo.1,
            k_multiplier: k,
            offset_x: (inner - w / k * inner) / 2.0,
            offset_y: (inner - h / k * inner) / 2.0,
        }
    }

    /// Where (x, z) falls on the 2048 px square.
    pub fn place(&self, x: f64, z: f64) -> (f64, f64) {
        let s = (MAP_SPACE - 2.0 * self.margin as f64) / self.k_multiplier;
        let m = self.margin as f64;
        (
            (x - self.min_x) * s + m + self.offset_x,
            (z - self.min_y) * s + m + self.offset_y,
        )
    }
}

/// The name the game looks the images up by, in plain ASCII: a letter with an accent loses it
/// (ñ becomes n) and anything else outside ASCII is left out. A path with an ñ in it (from
/// "España") hung the game while it loaded, before its first frame.
pub fn ui_name(track: &str, layout: &str) -> String {
    let slug = |s: &str| {
        ascii(&s.trim().to_lowercase())
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("_")
    };
    format!("{}-{}", slug(track), slug(layout))
}

/// `s` in ASCII: accented Latin letters lose their accents, other characters outside ASCII go.
pub fn ascii(s: &str) -> String {
    s.chars()
        .filter_map(|c| {
            if c.is_ascii() {
                return Some(c);
            }
            Some(match c {
                'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
                'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å' => 'A',
                'é' | 'è' | 'ê' | 'ë' => 'e',
                'É' | 'È' | 'Ê' | 'Ë' => 'E',
                'í' | 'ì' | 'î' | 'ï' => 'i',
                'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
                'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o',
                'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' | 'Ø' => 'O',
                'ú' | 'ù' | 'û' | 'ü' => 'u',
                'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
                'ñ' => 'n',
                'Ñ' => 'N',
                'ç' => 'c',
                'Ç' => 'C',
                'ý' | 'ÿ' => 'y',
                'Ý' => 'Y',
                _ => return None,
            })
        })
        .collect()
}

/// A tick across the road at point `k` of `px`, `len` px long.
fn tick(px: &[(f64, f64)], k: usize, len: f64) -> [(f64, f64); 2] {
    let k = k.min(px.len() - 1);
    let (a, b) = (px[k.saturating_sub(1)], px[(k + 1).min(px.len() - 1)]);
    let l = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
    let (nx, ny) = (-(b.1 - a.1) / l * len / 2.0, (b.0 - a.0) / l * len / 2.0);
    let c = px[k];
    [(c.0 - nx, c.1 - ny), (c.0 + nx, c.1 + ny)]
}

/// The minimap: the road in white with a dark edge on a clear square, ticks across it at the start
/// and the finish (points `start` and `finish` of `xz`).
pub fn minimap(xz: &[(f64, f64)], li: &LayoutImage, start: usize, finish: usize) -> Image {
    let mut img = Image::new(MAP_PX, MAP_PX);
    let k = MAP_PX as f64 / MAP_SPACE;
    let px: Vec<(f64, f64)> = xz
        .iter()
        .map(|&(x, z)| li.place(x, z))
        .map(|(a, b)| (a * k, b * k))
        .collect();
    draw_line(&mut img, &px, 12.0, [40, 40, 46, 255]);
    draw_line(&mut img, &px, 7.0, [255, 255, 255, 255]);
    for at in [start, finish] {
        draw_line(&mut img, &tick(&px, at, 30.0), 4.0, [255, 255, 255, 255]);
    }
    img
}

/// The route fitted into `w` x `h` with `pad` round it, north up.
fn fit(xz: &[(f64, f64)], w: f64, h: f64, pad: f64) -> Vec<(f64, f64)> {
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for &(x, z) in xz {
        lo = (lo.0.min(x), lo.1.min(z));
        hi = (hi.0.max(x), hi.1.max(z));
    }
    let s = ((w - 2.0 * pad) / (hi.0 - lo.0).max(1e-6)).min((h - 2.0 * pad) / (hi.1 - lo.1).max(1e-6));
    let (ox, oz) = ((w - (hi.0 - lo.0) * s) / 2.0, (h - (hi.1 - lo.1) * s) / 2.0);
    xz.iter()
        .map(|&(x, z)| (ox + (x - lo.0) * s, oz + (z - lo.1) * s))
        .collect()
}

/// The outline the menus draw: the road as a grey line, a white mark at the start.
pub fn outline_svg(xz: &[(f64, f64)], start: usize) -> String {
    let px = fit(xz, SVG_W, SVG_H, 16.0);
    let d: Vec<String> = px
        .iter()
        .enumerate()
        .map(|(k, (x, y))| format!("{}{x:.2},{y:.2}", if k == 0 { "M" } else { "L" }))
        .collect();
    let s = px[start.min(px.len() - 1)];
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {SVG_W} {SVG_H}\">\n  \
         <path d=\"{}\" fill=\"none\" stroke=\"#aba8b2\" stroke-width=\"3\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/>\n  \
         <circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"4\" fill=\"#fff\" stroke=\"#3e3c46\" stroke-width=\"1.5\"/>\n</svg>\n",
        d.join(""),
        s.0,
        s.1
    )
}

/// The card: the route in white on a dark slate, green at the start and red at the finish.
pub fn card(xz: &[(f64, f64)], start: usize, finish: usize) -> Image {
    // Flat: a gradient bands in BC1.
    let mut img = Image::new(CARD_W, CARD_H);
    for y in 0..CARD_H {
        for x in 0..CARD_W {
            img.put(x, y, [28, 32, 40, 255]);
        }
    }
    let px = fit(xz, CARD_W as f64, CARD_H as f64, 140.0);
    draw_line(&mut img, &px, 26.0, [14, 16, 20, 255]);
    draw_line(&mut img, &px, 12.0, [236, 236, 240, 255]);
    for (at, colour) in [(start, [60, 190, 90, 255]), (finish, [220, 50, 50, 255])] {
        let p = px[at.min(px.len() - 1)];
        draw_line(&mut img, &[p, p], 34.0, [14, 16, 20, 255]);
        draw_line(&mut img, &[p, p], 24.0, colour);
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_minimap_numbers_match_the_games_own() {
        // Oulton Park Fosters, as the game ships it: its centreline spans x -338.2..319.9 and z
        // -684.8..232.6; the game's numbers are k 930.39, min (-345.49, -689.49), offset_x 283.81.
        let xz = [(-338.204559, -684.784485), (319.882507, 232.597168)];
        let li = LayoutImage::fit(&xz, 5.0);
        assert!((li.k_multiplier - 927.4).abs() < 5.0, "{li:?}");
        assert!((li.offset_x - 283.81).abs() < 8.0, "{li:?}");
        assert!(li.offset_y.abs() < 1e-9);
        // The corners land in the square, inside its margin.
        let (a, b) = (
            li.place(xz[0].0 - 5.0, xz[0].1 - 5.0),
            li.place(xz[1].0 + 5.0, xz[1].1 + 5.0),
        );
        assert!((a.1 - 10.0).abs() < 1e-6 && (b.1 - 2038.0).abs() < 1e-6, "{a:?} {b:?}");
        assert!((a.0 + b.0 - 2048.0).abs() < 1e-6, "centred across: {a:?} {b:?}");
    }

    #[test]
    fn names_follow_the_games() {
        assert_eq!(ui_name("Paul Ricard", "Layout 1A-V2"), "paul_ricard-layout_1a-v2");
        assert_eq!(ui_name("Cuesta Las Tablas", "Reverse"), "cuesta_las_tablas-reverse");
        assert_eq!(
            ui_name("Carretera España (TF-217)", "Forward"),
            "carretera_espana_(tf-217)-forward"
        );
        assert_eq!(ui_name("Col de l'Échelle ★", "Forward"), "col_de_l'echelle-forward");
        assert!(ui_name("Ñandú Ålesund Straße", "x").is_ascii());
    }

    #[test]
    fn the_images_draw_the_route() {
        let xz: Vec<(f64, f64)> = (0..100)
            .map(|k| (k as f64 * 10.0, (k as f64 / 10.0).sin() * 200.0))
            .collect();
        let li = LayoutImage::fit(&xz, 5.0);
        let m = minimap(&xz, &li, 5, 95);
        assert_eq!((m.width, m.height), (1024, 1024));
        let (x, y) = li.place(xz[50].0, xz[50].1);
        assert_eq!(m.get((x / 2.0) as u32, (y / 2.0) as u32)[3], 255, "the road is opaque");
        assert_eq!(m.get(2, 2)[3], 0, "the rest is clear");
        let c = card(&xz, 5, 95);
        assert_eq!((c.width, c.height), (1920, 1080));
        let svg = outline_svg(&xz, 5);
        assert!(svg.contains("viewBox=\"0 0 380 240\"") && svg.contains("<path d=\"M"));
    }
}
