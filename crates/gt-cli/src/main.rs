//! `groundtruth`: build an Assetto Corsa track from a real road.

use anyhow::Result;
use clap::{Parser, Subcommand};
use gt_geo::LatLon;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    version,
    about = "Build drivable Assetto Corsa tracks from real roads (OpenStreetMap + Copernicus DEM)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
#[allow(clippy::large_enum_variant)] // parsed once at start-up
enum Command {
    /// Build a point-to-point track along the roads from one point to another.
    Generate {
        /// Start, as "lat,lon".
        #[arg(long, allow_hyphen_values = true)]
        from: LatLon,
        /// Finish, as "lat,lon".
        #[arg(long, allow_hyphen_values = true)]
        to: LatLon,
        /// A point the route must pass, as "lat,lon". Repeat for several, in order.
        #[arg(long, allow_hyphen_values = true)]
        via: Vec<LatLon>,
        /// Track name shown in game. Defaults to the road's name from OSM.
        #[arg(long)]
        name: Option<String>,
        /// Folder and file name (lowercase, digits, underscores). Defaults to one made from the name.
        #[arg(long)]
        id: Option<String>,
        #[arg(long, default_value = "")]
        country: String,
        #[arg(long, default_value = "")]
        city: String,
        /// Ground modelled either side of the road, in metres.
        #[arg(long, default_value_t = 250.0)]
        reach: f64,
        /// Where the track folder is written (inside it, a folder named after the id).
        #[arg(long, default_value = "tracks")]
        out: PathBuf,
        /// Also install the track: into Assetto Corsa's content/tracks (ac), into EVO's mods
        /// folder and its menus (evo).
        #[arg(long)]
        install: bool,
        /// Also write a light 3D model of the track, `<id>.preview` in --out, as the app shows it.
        #[arg(long)]
        preview: bool,
        /// Assetto Corsa's install folder, if it isn't found automatically.
        #[arg(long)]
        ac_dir: Option<PathBuf>,
        /// Download cache. Defaults to the user cache folder.
        #[arg(long)]
        cache: Option<PathBuf>,
        /// Formats to write, comma-separated: ac (Assetto Corsa), gltf (neutral glTF + JSON), evo
        /// (Assetto Corsa EVO mod package; needs EVO installed).
        #[arg(long, value_delimiter = ',', default_value = "ac")]
        format: Vec<gt_build::Format>,
        /// Elevation source: auto (IGN MDT05 in Spain, IGN RGE ALTI in France, else Copernicus),
        /// copernicus, mdt05, rge-alti.
        #[arg(long, value_enum, default_value = "auto")]
        elevation: gt_build::ElevationSource,
        /// Orthophoto on the terrain: auto (PNOA in Spain, BD ORTHO in France, DGT in Portugal, else
        /// none), none.
        #[arg(long, value_enum, default_value = "auto")]
        ortho: gt_build::OrthoSource,
        /// Orthophoto resolution, metres per pixel (PNOA has 0.25 m; finer makes bigger tracks).
        #[arg(long, default_value_t = 0.5)]
        ortho_res: f64,
        /// Trees where ESA WorldCover maps forest: auto (yes), none.
        #[arg(long, value_enum, default_value = "auto")]
        trees: Trees,
        /// Mean distance between trees in a forest, metres.
        #[arg(long, default_value_t = 7.0)]
        tree_spacing: f64,
        /// Trees stand up to this far from the road, metres.
        #[arg(long, default_value_t = 120.0)]
        tree_reach: f64,
        /// Guardrails where the ground drops beside the road, walls and signs from OSM: auto (yes),
        /// none.
        #[arg(long, value_enum, default_value = "auto")]
        barriers: Trees,
        /// The first metres of every road meeting the stage: auto (yes), none.
        #[arg(long, value_enum, default_value = "auto")]
        side_roads: Trees,
        /// The ground beyond --reach out to 3 km, coarse and seen only (no sky past the edge):
        /// auto (yes), none.
        #[arg(long, value_enum, default_value = "auto")]
        far_ground: Trees,
        /// Buildings from the Catastro (Spain only): auto (yes), none.
        #[arg(long, value_enum, default_value = "auto")]
        buildings: Trees,
        /// Buildings stand up to this far from the road, metres.
        #[arg(long, default_value_t = 150.0)]
        building_reach: f64,
        /// Which ways to drive it: forward (from --from to --to), reverse, or both (two layouts).
        #[arg(long, value_enum, default_value = "forward")]
        layouts: Layouts,
        /// The AI's line: racing (minimum curvature within the road, 1 m off each edge) or centre.
        #[arg(long, value_enum, default_value = "racing")]
        ai_line: AiLine,
    },
    /// Copy a generated track folder into Assetto Corsa.
    Install {
        track: PathBuf,
        #[arg(long)]
        ac_dir: Option<PathBuf>,
    },
    /// List a KN5 file's textures, materials and nodes.
    Inspect { kn5: PathBuf },
    /// Check a generated track folder.
    Validate { track: PathBuf },
}

/// The line the AI follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum AiLine {
    Racing,
    Centre,
}

/// Which ways the road is driven.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum Layouts {
    Forward,
    Reverse,
    Both,
}

/// Whether to add an optional layer (trees, buildings, barriers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum Trees {
    Auto,
    None,
}

/// Prints the build's progress as the command line always has: one line per step, and for steps
/// fetched in pieces only the first, every tenth and the last.
fn print_event(e: gt_build::Event) {
    if let Some((k, n)) = e.step
        && !(k == 1 || k == n || k % 10 == 0)
    {
        return;
    }
    match e.stage {
        gt_build::Stage::Done => println!("done {}", e.text),
        stage => println!("{}: {}", stage.name(), e.text),
    }
}

fn ac_dir(given: Option<PathBuf>) -> Result<PathBuf> {
    given.or_else(gt_ac::install::find_ac).ok_or_else(|| {
        anyhow::anyhow!("Assetto Corsa wasn't found in any Steam library; pass --ac-dir <its install folder>")
    })
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Generate {
            from,
            to,
            via,
            name,
            id,
            country,
            city,
            reach,
            out,
            install,
            preview,
            ac_dir: ac,
            cache,
            format,
            elevation,
            ortho,
            ortho_res,
            trees,
            tree_spacing,
            tree_reach,
            buildings,
            building_reach,
            barriers,
            side_roads,
            far_ground,
            layouts,
            ai_line,
        } => {
            let mut waypoints = vec![from];
            waypoints.extend(via);
            waypoints.push(to);
            let dir = gt_build::generate(
                &gt_build::Options {
                    waypoints,
                    name,
                    id,
                    country,
                    city,
                    reach,
                    out,
                    cache: cache.unwrap_or_else(gt_geo::http::Client::default_cache_dir),
                    formats: format.clone(),
                    elevation,
                    ortho,
                    ortho_res,
                    trees: trees == Trees::Auto,
                    tree_spacing,
                    tree_reach,
                    buildings: buildings == Trees::Auto,
                    barriers: barriers == Trees::Auto,
                    side_roads: side_roads == Trees::Auto,
                    far_ground: far_ground == Trees::Auto,
                    building_reach,
                    directions: match layouts {
                        Layouts::Forward => gt_track::Directions::Forward,
                        Layouts::Reverse => gt_track::Directions::Reverse,
                        Layouts::Both => gt_track::Directions::Both,
                    },
                    racing_line: ai_line == AiLine::Racing,
                    cancel: None,
                    install_evo: install && format.contains(&gt_build::Format::Evo),
                    preview,
                },
                &mut print_event,
            )?;
            if install && let Some(dir) = dir {
                let dest = gt_ac::install::install(&dir, &ac_dir(ac)?)?;
                println!("installed in {}", dest.display());
            }
        }
        Command::Install { track, ac_dir: ac } => {
            let dest = gt_ac::install::install(&track, &ac_dir(ac)?)?;
            println!("installed in {}", dest.display());
        }
        Command::Inspect { kn5 } => {
            let k = gt_ac::kn5::read(&std::fs::read(&kn5)?)?;
            println!("KN5 version {}", k.version);
            for (name, len) in &k.textures {
                println!("texture  {name} ({len} bytes)");
            }
            for (name, shader, maps) in &k.materials {
                println!("material {name} [{shader}] {}", maps.join(", "));
            }
            for n in &k.nodes {
                let kind = if n.class == 1 {
                    "dummy".to_string()
                } else {
                    format!("mesh {}v {}t", n.positions.len(), n.indices.len() / 3)
                };
                let hidden = if n.class == 2 && !n.renderable { " (hidden)" } else { "" };
                println!("{}{} {kind}{hidden}", "  ".repeat(n.depth), n.name);
            }
        }
        Command::Validate { track } => {
            let id = track
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let problems = gt_ac::track::validate(&track, &id)?;
            if problems.is_empty() {
                println!("ok");
            } else {
                for p in &problems {
                    println!("problem: {p}");
                }
                std::process::exit(1);
            }
        }
    }
    Ok(())
}
