//! What the app says, in English and Spanish: the system's language picks one (Spanish for any
//! `es` locale, English otherwise). Every text is written in both, side by side, through [`t`].

use gt_build::{Event, Stage};
use gt_track::pacenotes::{Note, Side};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Es,
}

static LANG: OnceLock<Lang> = OnceLock::new();

/// The language for a locale tag such as `es-ES`, `es_ES.UTF-8` or `en-GB`.
pub fn lang_for(locale: &str) -> Lang {
    let l = locale.to_ascii_lowercase();
    if l == "es" || l.starts_with("es-") || l.starts_with("es_") || l.starts_with("es.") {
        Lang::Es
    } else {
        Lang::En
    }
}

/// Picks the language from the system, once, before the first text is shown.
pub fn init() {
    let lang = sys_locale::get_locale().map(|l| lang_for(&l)).unwrap_or(Lang::En);
    let _ = LANG.set(lang);
}

pub fn lang() -> Lang {
    *LANG.get().unwrap_or(&Lang::En)
}

/// The Spanish or the English text, by the system's language.
pub fn t(es: &'static str, en: &'static str) -> &'static str {
    match lang() {
        Lang::Es => es,
        Lang::En => en,
    }
}

/// `x` with `decimals` decimals: a decimal comma in Spanish, a point in English.
pub fn num(x: f64, decimals: usize) -> String {
    num_in(lang(), x, decimals)
}

fn num_in(lang: Lang, x: f64, decimals: usize) -> String {
    let s = format!("{x:.decimals$}");
    match lang {
        Lang::Es => s.replace('.', ","),
        Lang::En => s,
    }
}

pub fn km(m: f64) -> String {
    // Two decimals: a stage's length to ten metres.
    format!("{} km", num(m / 1000.0, 2))
}

/// A note as a co-driver reads it: "3 izq larga", "horquilla dcha"; "3 left long", "hairpin right".
pub fn note(n: &Note) -> String {
    note_in(lang(), n)
}

fn note_in(lang: Lang, n: &Note) -> String {
    let (left, right, hairpin, long) = match lang {
        Lang::Es => ("izq", "dcha", "horquilla", " larga"),
        Lang::En => ("left", "right", "hairpin", " long"),
    };
    let side = match n.side {
        Side::Left => left,
        Side::Right => right,
    };
    let grade = if n.grade == 1 {
        hairpin.to_string()
    } else {
        n.grade.to_string()
    };
    format!("{grade} {side}{}", if n.is_long() { long } else { "" })
}

/// Metres to the next note, rounded to tens as co-drivers call them.
pub fn to_next(n: &Note) -> String {
    n.to_next
        .map(|d| format!("{}", ((d / 10.0).round() * 10.0) as i64))
        .unwrap_or_default()
}

/// The build's stages as the app lists them, in order: (Spanish, English, the [`Stage`]s covered).
pub const STAGES: [(&str, &str, &[Stage]); 8] = [
    ("Carreteras", "Roads", &[Stage::Roads]),
    ("Relieve", "Elevation", &[Stage::Elevation]),
    ("Ruta", "Route", &[Stage::Route]),
    ("Terreno", "Ground", &[Stage::Orthophoto, Stage::Geometry]),
    ("Edificios", "Buildings", &[Stage::Buildings]),
    ("Árboles", "Trees", &[Stage::Trees]),
    ("Cámaras", "Cameras", &[Stage::Cameras]),
    (
        "Assetto Corsa",
        "Assetto Corsa",
        &[Stage::Ac, Stage::Problem, Stage::Gltf],
    ),
];

/// An event of the build in the app's language. The build reports in English (for the command
/// line), so in English it is shown as it came, its first letter capitalised. In Spanish the
/// lines it prints are matched here; anything unknown is shown as it came.
pub fn event(e: &Event) -> String {
    event_in(lang(), e)
}

fn event_in(lang: Lang, e: &Event) -> String {
    if e.text == "ready" {
        return match lang {
            Lang::Es => "Hecho al marcar la ruta".into(),
            Lang::En => "Done when the route was marked".into(),
        };
    }
    if lang == Lang::En {
        let mut c = e.text.chars();
        return match (e.step, c.next()) {
            (Some((k, n)), _) => format!("{k} of {n}"),
            (None, Some(f)) => f.to_uppercase().chain(c).collect(),
            (None, None) => String::new(),
        };
    }
    if let Some((k, n)) = e.step {
        let what = match e.stage {
            Stage::Elevation => "Hoja del MDT05",
            Stage::Orthophoto => "Tesela",
            Stage::Buildings => "Hoja del Catastro",
            _ => "Paso",
        };
        return format!("{what} {k} de {n}");
    }
    let t = e.text.as_str();
    let words: Vec<&str> = t.split_whitespace().collect();
    let first_num = || words.first().and_then(|w| w.parse::<usize>().ok());
    match e.stage {
        Stage::Roads if t.starts_with("asking") => "Pidiendo las carreteras a OpenStreetMap".into(),
        Stage::Roads if t.contains("ways") => {
            format!(
                "{} vías, {} nodos",
                words.first().unwrap_or(&"?"),
                words.get(2).unwrap_or(&"?")
            )
        }
        Stage::Elevation if t.starts_with("loading Copernicus") => "Copernicus a 30 m".into(),
        Stage::Elevation if t.starts_with("MDT05") => {
            format!("MDT05 del IGN a 5 m, {} hojas", words.get(4).unwrap_or(&"?"))
        }
        Stage::Route if t.starts_with("tightest") => {
            format!("Curva más cerrada: {} m de radio", words.get(3).unwrap_or(&"?"))
        }
        Stage::Route if t.contains(" km on ") => {
            let (len, rest) = t.split_once(" km on ").unwrap_or((t, ""));
            let rest = if rest == "unnamed roads" {
                "carreteras sin nombre"
            } else {
                rest
            };
            format!("{} km por {rest}", len.replace('.', ","))
        }
        Stage::Route if t.contains("unsealed") => {
            format!("{} km sin asfaltar", words.first().unwrap_or(&"?").replace('.', ","))
        }
        Stage::Route if t.starts_with("warning") => "Hay curvas demasiado cerradas para dibujarlas limpias".into(),
        Stage::Geometry => "Calzada, arcenes y terreno hechos".into(),
        Stage::Buildings if t.starts_with("asking") => "Pidiendo los edificios a OpenStreetMap".into(),
        Stage::Buildings => match first_num() {
            Some(n) => format!("{n} edificios"),
            None => t.into(),
        },
        Stage::Trees if t.starts_with("reading") => "Leyendo dónde hay bosque".into(),
        Stage::Trees => match first_num() {
            Some(n) => format!("{n} árboles"),
            None => t.into(),
        },
        Stage::Cameras => match first_num() {
            Some(n) if t.contains("(reverse)") => format!("{n} cámaras de TV en sentido contrario"),
            Some(n) => format!("{n} cámaras de TV"),
            None => t.into(),
        },
        Stage::Ac if t == "validation ok" => "Comprobada: todo en orden".into(),
        Stage::Ac if t.contains("AI points") => "Línea de la IA y parrilla escritas".into(),
        Stage::Ac if t.contains("MB of KN5") => "Escribiendo los archivos del juego".into(),
        Stage::Problem => format!("Problema: {t}"),
        _ => t.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(stage: Stage, text: &str) -> Event {
        Event {
            stage,
            text: text.into(),
            step: None,
        }
    }

    /// The lines the build prints today (from a real run), as the app shows them.
    #[test]
    fn build_lines_read_in_spanish() {
        let cases = [
            (Stage::Roads, "1244 ways, 9936 nodes", "1244 vías, 9936 nodos"),
            (
                Stage::Elevation,
                "MDT05 5 m from 5 tiles, Copernicus where it has no data",
                "MDT05 del IGN a 5 m, 5 hojas",
            ),
            (
                Stage::Route,
                "6.94 km on Carretera General del Sur (TF-28)",
                "6,94 km por Carretera General del Sur (TF-28)",
            ),
            (
                Stage::Route,
                "tightest bend radius 10 m",
                "Curva más cerrada: 10 m de radio",
            ),
            (
                Stage::Buildings,
                "815 parts within 150 m in 160 meshes (25 left out for touching the road)",
                "815 edificios",
            ),
            (Stage::Trees, "214 in 12 meshes", "214 árboles"),
            (Stage::Cameras, "32 TV cameras (forward)", "32 cámaras de TV"),
            (Stage::Ac, "validation ok", "Comprobada: todo en orden"),
        ];
        for (stage, en, es) in cases {
            assert_eq!(event_in(Lang::Es, &ev(stage, en)), es);
        }
        let tick = Event {
            stage: Stage::Orthophoto,
            text: "PNOA tile 50/78 (512x512 px)".into(),
            step: Some((50, 78)),
        };
        assert_eq!(event_in(Lang::Es, &tick), "Tesela 50 de 78");
        assert_eq!(event_in(Lang::En, &tick), "50 of 78");
        assert_eq!(event_in(Lang::En, &ev(Stage::Ac, "validation ok")), "Validation ok");
    }

    #[test]
    fn spanish_locales_are_spanish() {
        for l in ["es", "es-ES", "es_ES.UTF-8", "ES-mx", "es.UTF-8"] {
            assert_eq!(lang_for(l), Lang::Es, "{l}");
        }
        for l in ["en-US", "en_GB.UTF-8", "pt-BR", "eu-ES", "est", ""] {
            assert_eq!(lang_for(l), Lang::En, "{l}");
        }
    }

    #[test]
    fn notes_read_like_a_co_driver() {
        let n = |grade, side, len: f64| Note {
            start: 0.0,
            end: len,
            grade,
            side,
            to_next: Some(46.0),
        };
        assert_eq!(note_in(Lang::Es, &n(1, Side::Right, 10.0)), "horquilla dcha");
        assert_eq!(note_in(Lang::Es, &n(3, Side::Left, 80.0)), "3 izq larga");
        assert_eq!(note_in(Lang::En, &n(1, Side::Right, 10.0)), "hairpin right");
        assert_eq!(note_in(Lang::En, &n(3, Side::Left, 80.0)), "3 left long");
        assert_eq!(to_next(&n(3, Side::Left, 80.0)), "50");
        assert_eq!(num_in(Lang::Es, 6.938, 2), "6,94");
        assert_eq!(num_in(Lang::En, 6.938, 2), "6.94");
    }
}
