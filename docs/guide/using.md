# Using it

Groundtruth comes as two programs: `groundtruth-app`, a desktop app, and `groundtruth`, the same
build on the command line. Both run on Linux and Windows and build the same tracks.

## Getting it

- **Ready-made builds** for Windows (`.zip`) and Linux (`.tar.gz`) come from the repository's
  Release workflow: a draft release on each `v*` tag, or the artifacts of a run started by hand.
  Each archive holds both programs, the README, the licence and the third-party notices.
- **From source**: install Rust 1.95 or newer, then `cargo build --release`. The programs are
  `target/release/groundtruth` and `target/release/groundtruth-app` (`.exe` on Windows). On Linux
  the app needs the usual window libraries (X11 or Wayland, OpenGL or Vulkan). While developing,
  `cargo run -p groundtruth-app` is enough: debug builds optimise the heavy crates, so a track takes
  seconds either way.

Building a track needs the internet: roads, elevation, photos and buildings are downloaded the
first time and then kept in a cache.

## The app

The app follows the system's language (Spanish for any Spanish locale, English otherwise) unless
another is picked in its settings.

A rail on the left moves between **Your stages**, **Installed** and **Settings**, with the version
at its foot.

**Installed** lists the Groundtruth tracks in Assetto Corsa and in EVO. "Remove" asks again, then
takes the track out of its game: in AC its folder goes (only folders Groundtruth made); in EVO its
kept copy goes and the game's package is put back together with the rest, so EVO must be closed.
Your stage stays in **Your stages**, to build or install again.

The settings hold:

- **Language**: automatic (the system's), Spanish or English; it changes at once.
- **Games**: where Assetto Corsa and EVO are. Both are looked up in Steam's libraries; when one
  isn't found (or is somewhere else), pick its folder in the system's dialog ("Pick a folder…") or
  type or paste the path (the quotes Windows' "Copy as path" adds are fine); it's checked (AC's
  must have `content/tracks`, EVO's `content.kspkg`) and remembered. "Back to the default" forgets
  it. The result screen offers the same picker when AC isn't found.
- **Folders**: where built tracks go and where downloads (map data, heights, photos) are kept,
  each changeable the same way; and where the stages and settings themselves live. "Open" shows
  any of them in the file manager.
- **About**: the version, the source code on GitHub, the author and Ko-fi.


1. **Your stages.** The home screen shows each stage as a small map sheet: its route, length and
   height profile, and whether it has been built. Click a sheet to open it; right-click it to
   copy a code to share it or to delete it (after a confirmation). The blank sheet starts a new
   one.

   **Sharing a stage.** "Copy a code to share" puts one line of text on the clipboard,
   `groundtruth:1:…`: the stage's name, place, points and options, a few hundred characters,
   short enough for any chat. Whoever gets it presses "Paste a stage code…", pastes it (the whole
   message is fine) and the stage opens as a new one of theirs; nothing is downloaded until they
   build it. A code is checked before it opens: its points must be places on Earth, there must be
   2 to 200 of them, names lose control characters and are cut to 120 characters, and distances
   are held to what the editor allows.
2. **Mark the route.** Search for a place or a road (press Enter), then click the map where the
   stage starts and where it ends. Every further click adds a via, placed where it best fits the
   route (or extends it past either end). Drag a point to move it; right-click it, or press its
   ×, to remove it. Ctrl+Z or "Undo" goes back a step. The route along the roads is found as you
   go, keeping to the carriageway that runs the stage's way. The map is the IGN's in Spain and
   OpenTopoMap elsewhere (switch them at the bottom right). Give the stage a name, a place and a
   country: they are what the game shows.
3. **Read the roadbook.** The "Roadbook" tab shows the height profile and every bend as a co-driver
   would call it: distance from the start gate, grade (1 tightest to 6 open), side, and the gap to
   the next. Click one to see it on the map. "Export to text…" saves it as a text file.
4. **Choose what the track has** in the legend on the map: one direction or both, whether the AI
   takes a racing line, buildings and how far out, trees and how far out, guardrails, walls and signs,
   the roads at the junctions, the aerial photo (Spain), how far the ground reaches, and, when Assetto Corsa EVO is installed,
   an EVO package as well. Hairpins tighter than 15 m are pointed out.
5. **Build it.** Each step shows as it runs, with its progress; "Cancel" stops it at the next step.
6. **Install it.** The result screen shows the track in 3D beside its length, heights, layouts,
   grid and size: drag to turn it, the wheel to come closer, the right button (or shift and drag)
   to move across it, a double click to go back to the first view. Below are "Install in Assetto
   Corsa", "Install in EVO" (when built for EVO) and "Open the folder".
   If Assetto Corsa isn't found in Steam's libraries, type its folder once; it is remembered.

Where the app keeps things:

| | Linux | Windows |
|---|---|---|
| Stages and preferences | `~/.local/share/groundtruth` (or `$XDG_DATA_HOME/groundtruth`) | `%APPDATA%\groundtruth` |
| Built tracks | `…/groundtruth/tracks` | `%LOCALAPPDATA%\groundtruth\tracks` |
| Download cache | `~/.cache/groundtruth` (or `$XDG_CACHE_HOME`) | `%LOCALAPPDATA%\groundtruth` |

## The command line

```sh
# A track along the roads between two points ("lat,lon"), through a via.
groundtruth generate --from 28.42629,-16.38519 --via 28.40746,-16.4239 --to 28.37923,-16.45917 \
  --name "Carretera de La Esperanza" --country Spain --city Tenerife

# Both directions, built for Assetto Corsa and EVO, and installed in both.
groundtruth generate --from ... --to ... --layouts both --format ac,evo --install

# Install a track folder built earlier, check one, or list what's in a KN5.
groundtruth install tracks/gt_carretera_de_la_esperanza
groundtruth validate tracks/gt_carretera_de_la_esperanza
groundtruth inspect tracks/gt_carretera_de_la_esperanza/gt_carretera_de_la_esperanza.kn5
```

`groundtruth generate --help` lists every option. The main ones:

| Option | Default | |
|---|---|---|
| `--from`, `--to`, `--via` | | The start, the finish and any number of vias, in order |
| `--name`, `--id` | the road's name | The name shown in game; the folder and file name |
| `--country`, `--city` | | Shown in game; the country also picks the EVO flag |
| `--layouts` | `forward` | `forward`, `reverse` or `both` |
| `--format` | `ac` | Any of `ac`, `gltf` (neutral `.glb` + `.track.json`), `evo` |
| `--install` | | Copy into AC (`ac`) and/or EVO's mods (`evo`) |
| `--preview` | | Also write `<id>.preview`, the light 3D model the app shows |
| `--ai-line` | `racing` | `racing` (minimum curvature) or `centre` |
| `--reach` | 250 | Metres of ground either side |
| `--elevation` | `auto` | `auto` (MDT05 in Spain, Copernicus elsewhere), `copernicus`, `mdt05` |
| `--ortho`, `--ortho-res` | `auto`, 0.5 | Aerial photo in Spain, metres per pixel |
| `--trees`, `--tree-spacing`, `--tree-reach` | `auto`, 7, 120 | Trees where the land cover is forest |
| `--buildings`, `--building-reach` | `auto`, 150 | Buildings from the Catastro (Spain) or OSM |
| `--barriers` | `auto` | Guardrails where the ground drops, walls and signs from OSM |
| `--side-roads` | `auto` | The first 40 m of every road meeting the stage |
| `--far-ground` | `auto` | The ground out to 3 km, seen only, so the sky doesn't show past the edge |
| `--out`, `--cache`, `--ac-dir` | | Output folder, cache folder, AC's folder if not found |

## Installing and removing

- **Assetto Corsa**: the track folder goes to `<AC>/content/tracks/<id>`. A folder there is only
  replaced if Groundtruth made it (it carries a `.groundtruth` marker). To remove a track, delete
  that folder.
- **Assetto Corsa EVO**: the track and the game's track tables go into its `content.kspkg` (the
  app asks first; see [EVO](evo.md#in-the-menus) for how, and how it's undone), and the package is
  kept in `Saved Games\ACE\groundtruth`. The mods folder is `Saved Games\ACE\mods` on Windows (wherever Saved Games was moved) and,
  under Proton, `steamapps/compatdata/3058630/pfx/drive_c/users/steamuser/Saved Games/ACE/mods`.
  To remove a track, delete its two files and install any other track (or delete the registry if
  it was the last one). Close EVO before installing: it keeps its packages open while it runs.

Steam is found in its usual places and, on Windows, through the registry, so libraries on other
drives are found too.

Every track carries `ATTRIBUTION.txt` with the data notices it needs when shared.
