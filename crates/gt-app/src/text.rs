//! What the app says, in English and Spanish: the one picked in the settings, else the system's
//! (Spanish for any `es` locale, English otherwise). Every text is written in both, side by side,
//! through [`t`].

use gt_build::{Event, Stage};
use gt_track::pacenotes::{Note, Side};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Lang {
    En,
    Es,
}

/// 0: English (also before any is picked, as in tests), 1: Spanish.
static LANG: AtomicU8 = AtomicU8::new(0);

/// The language for a locale tag such as `es-ES`, `es_ES.UTF-8` or `en-GB`.
pub fn lang_for(locale: &str) -> Lang {
    let l = locale.to_ascii_lowercase();
    if l == "es" || l.starts_with("es-") || l.starts_with("es_") || l.starts_with("es.") {
        Lang::Es
    } else {
        Lang::En
    }
}

/// The system's language.
pub fn system_lang() -> Lang {
    sys_locale::get_locale().map(|l| lang_for(&l)).unwrap_or(Lang::En)
}

/// Picks the language before the first text is shown: `chosen` in the settings, else the
/// system's.
pub fn init(chosen: Option<Lang>) {
    set_lang(chosen.unwrap_or_else(system_lang));
}

/// Switches the language; the next frame is drawn in it.
pub fn set_lang(lang: Lang) {
    LANG.store(matches!(lang, Lang::Es) as u8, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 {
        Lang::Es
    } else {
        Lang::En
    }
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

/// Why a route couldn't be found, said so the user knows what to do. The planner explains in
/// English; its usual reasons are matched here, anything else is shown as it came.
/// Why a stage code couldn't be opened, in the user's language.
pub fn share_error(e: &str) -> String {
    share_error_in(lang(), e)
}

fn share_error_in(lang: Lang, e: &str) -> String {
    if lang == Lang::En {
        let mut c = e.chars();
        return c
            .next()
            .map(|f| f.to_uppercase().chain(c).collect())
            .unwrap_or_default();
    }
    if e.contains("no stage code") {
        "Aquí no hay ningún código de tramo (empiezan por groundtruth:1:).".into()
    } else if e.contains("damaged") {
        "El código está dañado. ¿Se cortó al copiarlo?".into()
    } else if e.contains("too long") {
        "Esto es demasiado largo para ser un código de tramo.".into()
    } else if e.contains("between 2 and") {
        "Un tramo necesita al menos un punto de salida y uno de llegada.".into()
    } else if e.contains("on Earth") {
        "Un punto de este código no es un lugar de la Tierra.".into()
    } else {
        e.into()
    }
}

pub fn plan_error(e: &str) -> String {
    plan_error_in(lang(), e)
}

fn plan_error_in(lang: Lang, e: &str) -> String {
    // The number after `before` and up to the next space.
    let number_after = |before: &str| -> Option<String> {
        let rest = e.split_once(before)?.1;
        Some(rest.split_whitespace().next()?.to_string())
    };
    let es = lang == Lang::Es;
    if e.contains("no road within") {
        let near = number_after("nearest is ").unwrap_or_default();
        let max = number_after("no road within ").unwrap_or_default();
        return if es {
            format!("un punto está a {near} m de la carretera más cercana. Acércalo a menos de {max} m de una.")
        } else {
            format!("a point is {near} m from the nearest road. Move it within {max} m of one.")
        };
    }
    if e.contains("a stage can span at most") {
        let km = number_after("the points are ").unwrap_or_default();
        return if es {
            format!("los puntos están a {km} km; un tramo puede abarcar como mucho 50 km.")
        } else {
            format!("the points are {km} km apart; a stage can span at most 50 km.")
        };
    }
    if e.contains("a track needs at least") {
        let m = number_after("the route is ").unwrap_or_default();
        return if es {
            format!("la ruta mide {m} m y una pista necesita al menos 400. Aleja la llegada.")
        } else {
            format!("the route is {m} m long and a track needs at least 400. Move the finish further.")
        };
    }
    if e.contains("no road connects") {
        return t_in(
            lang,
            "ninguna carretera une los puntos dentro de la zona. Prueba con puntos más cercanos entre sí.",
            "no road joins the points within the area. Try points closer together.",
        )
        .into();
    }
    if e.contains("snap to the same point") {
        return t_in(
            lang,
            "los dos puntos caen en el mismo sitio de la carretera.",
            "both points land on the same spot of the road.",
        )
        .into();
    }
    e.to_string()
}

fn t_in(lang: Lang, es: &'static str, en: &'static str) -> &'static str {
    match lang {
        Lang::Es => es,
        Lang::En => en,
    }
}

/// A roadbook as plain text, one bend a line: distance from the start (km), the note, metres to
/// the next.
pub fn roadbook(name: &str, timed_m: f64, notes: &[Note]) -> String {
    roadbook_in(lang(), name, timed_m, notes)
}

fn roadbook_in(lang: Lang, name: &str, timed_m: f64, notes: &[Note]) -> String {
    let (timed, made) = match lang {
        Lang::Es => (
            "km cronometrados",
            "Notas sacadas de la trazada por Groundtruth; no sustituyen a las de un copiloto.",
        ),
        Lang::En => (
            "km timed",
            "Notes worked out from the racing line by Groundtruth; no substitute for a co-driver's.",
        ),
    };
    let mut out = format!("{name}\n{} {timed}\n\n", num_in(lang, timed_m / 1000.0, 2));
    for n in notes {
        let next = n
            .to_next
            .map(|d| format!("{}", ((d / 10.0).round() * 10.0) as i64))
            .unwrap_or_default();
        let line = format!(
            "{:>6}  {:<18} {next}",
            num_in(lang, n.start / 1000.0, 2),
            note_in(lang, n)
        );
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out.push_str(&format!("\n{made}\n"));
    out
}

/// The build's stages as the app lists them, in order: (Spanish, English, the [`Stage`]s covered).
pub const STAGES: [(&str, &str, &[Stage]); 9] = [
    ("Carreteras", "Roads", &[Stage::Roads]),
    ("Relieve", "Elevation", &[Stage::Elevation]),
    ("Ruta", "Route", &[Stage::Route]),
    ("Terreno", "Ground", &[Stage::Orthophoto, Stage::Geometry]),
    ("Edificios", "Buildings", &[Stage::Buildings]),
    ("Árboles", "Trees", &[Stage::Trees]),
    ("Barreras y señales", "Barriers and signs", &[Stage::Barriers]),
    ("Cámaras", "Cameras", &[Stage::Cameras]),
    (
        "Assetto Corsa",
        "Assetto Corsa",
        &[Stage::Ac, Stage::Problem, Stage::Gltf, Stage::Evo],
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
            Stage::Elevation => "Hoja de elevación",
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
        Stage::Elevation if t.starts_with("RGE ALTI") => {
            format!("RGE ALTI del IGN francés a 5 m, {} hojas", words.get(5).unwrap_or(&"?"))
        }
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
        Stage::Geometry if t.contains("side roads") => match first_num() {
            Some(1) => "1 cruce con otra carretera".into(),
            Some(n) => format!("{n} cruces con otras carreteras"),
            None => t.into(),
        },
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
        Stage::Barriers if t.starts_with("asking Overpass for signs") => "Pidiendo las señales a OpenStreetMap".into(),
        Stage::Barriers if t.starts_with("asking") => "Pidiendo los muros a OpenStreetMap".into(),
        Stage::Barriers if t.contains("signs:") => {
            let n = |k: usize| words.get(k).map(|w| w.trim_end_matches(',')).unwrap_or("?");
            format!(
                "{} señales: {} stops, {} cedas el paso, {} puntos kilométricos",
                n(0),
                n(2),
                n(4),
                n(6)
            )
        }
        Stage::Barriers => {
            let n = |k: usize| words.get(k).copied().unwrap_or("?");
            format!("{} guardarraíles, {} muros y barreras del mapa", n(0), n(2))
        }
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

    #[test]
    fn share_errors_are_said_in_both_languages() {
        for e in [
            "there is no stage code here (they start with groundtruth:1:)",
            "this code is damaged (was it cut short?)",
            "this code is too long to be a stage",
            "a stage needs between 2 and 200 points",
            "a point of this code isn't a place on Earth",
        ] {
            let es = share_error_in(Lang::Es, e);
            assert_ne!(es, e, "{e} has a Spanish text");
            assert!(share_error_in(Lang::En, e).starts_with(|c: char| c.is_uppercase()));
        }
    }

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
                Stage::Elevation,
                "RGE ALTI 5 m from 7 tiles, Copernicus where it has no data",
                "RGE ALTI del IGN francés a 5 m, 7 hojas",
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
            (
                Stage::Geometry,
                "7 side roads at the junctions",
                "7 cruces con otras carreteras",
            ),
            (
                Stage::Barriers,
                "12 guardrails, 1527 walls and barriers from the map in 31 meshes",
                "12 guardarraíles, 1527 muros y barreras del mapa",
            ),
            (
                Stage::Barriers,
                "9 signs: 3 stops, 5 give-ways, 1 milestones",
                "9 señales: 3 stops, 5 cedas el paso, 1 puntos kilométricos",
            ),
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
    fn a_roadbook_reads_line_by_line() {
        let n = |start: f64, grade, to_next| Note {
            start,
            end: start + 20.0,
            grade,
            side: Side::Left,
            to_next,
        };
        let text = roadbook_in(
            Lang::Es,
            "Cuesta Las Tablas",
            6600.0,
            &[n(150.0, 5, Some(34.0)), n(204.0, 1, None)],
        );
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Cuesta Las Tablas");
        assert_eq!(lines[1], "6,60 km cronometrados");
        assert_eq!(lines[3], "  0,15  5 izq              30");
        assert_eq!(lines[4], "  0,20  horquilla izq");
        assert!(roadbook_in(Lang::En, "X", 1000.0, &[]).contains("1.00 km timed"));
    }

    /// The planner's real messages.
    #[test]
    fn planning_errors_say_what_to_do() {
        let far = "no road within 100 m of 28.379959,-16.347114 (nearest is 731 m away)";
        assert_eq!(
            plan_error_in(Lang::Es, far),
            "un punto está a 731 m de la carretera más cercana. Acércalo a menos de 100 m de una."
        );
        assert!(plan_error_in(Lang::En, far).starts_with("a point is 731 m from"));
        let short = "the route is 312 m long; a track needs at least 400 m";
        assert!(plan_error_in(Lang::Es, short).starts_with("la ruta mide 312 m"));
        let wide = "the points are 73 km apart; a stage can span at most 50 km";
        assert!(plan_error_in(Lang::Es, wide).contains("73 km"));
        assert_eq!(plan_error_in(Lang::Es, "GET x: HTTP 503"), "GET x: HTTP 503");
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
