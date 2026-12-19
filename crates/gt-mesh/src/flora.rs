//! What kind of tree grows where: a broad region from the track's place, then the tree from the
//! ground's height above the sea, so a game with several tree models can draw the right ones.
//!
//! The maps we read (ESA WorldCover, canopy heights) say where trees stand and how tall, not what
//! they are; this fills that in from what grows in each region, coarsely and on purpose.

/// The region a track lies in, by what grows there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flora {
    /// The Canary Islands: palms near the coast, Canary pine above.
    Canary,
    /// Summer-dry lowlands and hills: Aleppo and stone pines, cypresses; pines higher up.
    Mediterranean,
    /// Wetter, cooler country: broadleaf woods, spruce and fir on the mountains.
    Temperate,
}

/// What a tree is, as far as choosing a model goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeType {
    Palm,
    /// A pine with a tall, loose crown (Aleppo, Canary, Scots).
    Pine,
    /// The umbrella-crowned stone pine.
    StonePine,
    Cypress,
    /// Beech, plane, birch, poplar and the like.
    Broadleaf,
    /// Spruce and fir.
    Fir,
}

/// The region at a place: the Canaries by their box, the Cantabrian and Galician coasts and
/// everything north of the Mediterranean's reach as temperate, the rest of Iberia, southern
/// France's coast and the islands of the western Mediterranean as Mediterranean.
pub fn flora(lat: f64, lon: f64) -> Flora {
    if (27.4..29.6).contains(&lat) && (-18.4..-13.2).contains(&lon) {
        return Flora::Canary;
    }
    // Galicia, Asturias, Cantabria, the Basque coast.
    let green_spain = lat > 42.4 && lon < -1.5 || lat > 41.8 && lon < -7.0;
    let iberia = (35.8..43.9).contains(&lat) && (-9.6..3.4).contains(&lon);
    // Provence, Languedoc, Roussillon below the hills, and Corsica.
    let south_france = (42.3..44.0).contains(&lat) && (2.5..7.8).contains(&lon);
    let corsica = (41.3..43.1).contains(&lat) && (8.5..9.6).contains(&lon);
    if (iberia && !green_spain) || south_france || corsica {
        Flora::Mediterranean
    } else {
        Flora::Temperate
    }
}

/// A deterministic share in [0, 1) for the `k`th tree, so the mix is the same every build.
fn share(k: usize) -> f64 {
    let mut h = (k as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 29;
    (h % 10_000) as f64 / 10_000.0
}

/// The `k`th tree, standing `altitude` metres above the sea, in region `f`.
pub fn tree_at(f: Flora, altitude: f64, k: usize) -> TreeType {
    let r = share(k);
    match f {
        Flora::Canary => {
            // Palms thin out as the pine forest (the corona forestal, from 500 m or so) begins.
            let palms = if altitude < 300.0 {
                0.7
            } else if altitude < 600.0 {
                0.15
            } else {
                0.0
            };
            if r < palms { TreeType::Palm } else { TreeType::Pine }
        }
        Flora::Mediterranean => {
            // Above 1300 m, pines only.
            if altitude > 1300.0 || r < 0.45 {
                TreeType::Pine
            } else if r < 0.85 {
                TreeType::StonePine
            } else {
                TreeType::Cypress
            }
        }
        Flora::Temperate => {
            let firs = ((altitude - 1000.0) / 600.0).clamp(0.0, 1.0);
            if r < firs { TreeType::Fir } else { TreeType::Broadleaf }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_fall_in_their_regions() {
        assert_eq!(flora(28.39, -16.36), Flora::Canary); // Tenerife
        assert_eq!(flora(28.1, -15.5), Flora::Canary); // Gran Canaria
        assert_eq!(flora(37.2, -3.6), Flora::Mediterranean); // Granada
        assert_eq!(flora(41.4, 2.1), Flora::Mediterranean); // Barcelona
        assert_eq!(flora(43.6, 7.0), Flora::Mediterranean); // Grasse
        assert_eq!(flora(43.3, -4.0), Flora::Temperate); // Cantabria
        assert_eq!(flora(42.9, -8.5), Flora::Temperate); // Santiago
        assert_eq!(flora(45.1, 5.7), Flora::Temperate); // Grenoble
        assert_eq!(flora(50.4, 3.0), Flora::Temperate); // Pas-de-Calais
    }

    #[test]
    fn the_mix_follows_the_height() {
        let count = |f, alt, t| (0..1000).filter(|&k| tree_at(f, alt, k) == t).count();
        assert!(count(Flora::Canary, 100.0, TreeType::Palm) > 600);
        assert_eq!(count(Flora::Canary, 900.0, TreeType::Palm), 0);
        assert_eq!(count(Flora::Temperate, 500.0, TreeType::Fir), 0);
        assert_eq!(count(Flora::Temperate, 1800.0, TreeType::Fir), 1000);
        let stone = count(Flora::Mediterranean, 400.0, TreeType::StonePine);
        assert!((300..500).contains(&stone), "{stone}");
        // The same tree is the same every time.
        assert_eq!(
            tree_at(Flora::Mediterranean, 400.0, 7),
            tree_at(Flora::Mediterranean, 400.0, 7)
        );
    }
}
