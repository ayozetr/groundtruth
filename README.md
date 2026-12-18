# Groundtruth

Build drivable tracks from real roads, for [Assetto Corsa](https://store.steampowered.com/app/244210/)
and Assetto Corsa EVO. Mark two points on a map and it follows the roads between them, lays them
over the real terrain and installs the track in the game. A desktop app and a command line, for
Linux and Windows.

It uses open data only: roads from OpenStreetMap; elevation from the IGN's 5 m terrain model
(MDT05) in Spain and the Copernicus GLO-30 DEM everywhere else; in Spain, the ground is covered with
the PNOA orthophoto. Tracks can be shared, with the
attribution each one carries.

> **Status: early development.** The app and the command line work end to end and check their own
> output. Assetto Corsa tracks are being tried in the game; the EVO export is experimental.

## What a track has today

- The road as OSM maps it, smoothed into a real alignment, with its width from the OSM tags, edge
  lines and a dashed centre line.
- Its surface from OSM: asphalt, gravel or dirt, each with its own grip, sound, texture and camber.
  On unsealed roads the AI is told to slow down, and the track is tagged `gravel` (and `rally` when
  more than half is unsealed).
- Grass verges, and the ground out to 250 m either side shaped from the DEM, with cuttings and
  embankments where the road meets it. In Spain the ground carries the real aerial photo (PNOA,
  0.5 m per pixel by default); elsewhere a generic ground texture.
- Trees where ESA WorldCover maps forest, out to 120 m from the road: crossed sprites of a pine
  drawn by our own code, as tall as the canopy measured in Spain (surface model minus terrain
  model), 12 m elsewhere; culled beyond 1.2 km. Trees within 20 m of the road have an invisible
  solid trunk.
- Buildings out to 150 m: in Spain from the Catastro, each part raised to its own floor count;
  elsewhere from OSM (`building:levels` or `height` where mapped, else a default by kind). 3 m a
  floor, standing on the terrain, a window-bay facade in one of three colours (whitewash, cream,
  ochre), flat roof, solid walls in AC. Buildings
  touching the road or its verges are left out.
- Guardrails where the ground drops more than 2.5 m beside the road (a galvanised rail on posts,
  solid), and walls, retaining walls and road barriers from OpenStreetMap out to 150 m (dry-stone
  walls 1.2 m high, cut back from the road and its verges).
- TV replay cameras every ~220 m: beside the road on the outside of the bends, 3.5 m up, aimed
  back at the oncoming cars, kept out of buildings and trees.
- Textures in DXT1.
- A start grid (up to 5 cars), timing gates, a hot-lap start, invisible walls at both ends.
- An AI racing line (minimum curvature, 1 m clear of each edge) with a speed profile, and pace
  hints that stop the AI after the finish.
- `map.png`, the UI images and `ui_track.json` for the game and Content Manager.

Not yet: signs, and side roads at junctions.

The track is built once in a game-neutral form and each game has its own exporter: Assetto Corsa,
Assetto Corsa EVO (experimental) and a neutral glTF. Assetto Corsa Rally is planned.

## Requirements

- Rust 1.95 or newer, to build.
- Assetto Corsa (Steam), to drive the tracks. On Linux it runs under Proton; Groundtruth finds it in
  any Steam library, including Flatpak and Snap installs.
- Internet the first time an area is built. Downloads are cached and later builds work offline.

## Build

```sh
git clone https://github.com/ayozetr/groundtruth.git
cd groundtruth
cargo build --release
```

The binary is `target/release/groundtruth`.

Ready-made builds for Windows and Linux (the command, `groundtruth`, and the app,
`groundtruth-app`) come from the Release workflow: on each `v*` tag it drafts a release with
them, and run by hand it leaves them as the run's artifacts. On Windows, Steam is found through
the registry (wherever it is installed) and EVO's mods go to the Saved Games folder, wherever the
user moved it.

## The app

`groundtruth-app` does the same without the command line, in English or Spanish (the system's
language picks):

1. Your stages, as small map sheets with their route and profile. Start a new one from the blank
   sheet; right-click a sheet to delete it.
2. Find the place by name, then click the map where the stage starts and where it ends; click
   again to add vias (or to extend it past either end), drag a point to move it, right-click it
   to remove it. The route along the roads is found as you go, keeping to the carriageway that
   runs the stage's way. The map is the IGN's in Spain and OpenTopoMap elsewhere.
3. Review it in the roadbook: the height profile, and each bend's grade (1 tightest to 6), side
   and the distance to the next, worked out from the AI's line, read the way the stage is driven.
   Picking one shows it on the map.
4. Choose what the track has in the legend (one way or both, buildings, trees, guardrails and
   walls, aerial photo, how far the ground reaches, and an Assetto Corsa EVO package too when EVO
   is installed) and build it, watching each stage; you can cancel.
5. Install it in Assetto Corsa or in EVO, or open its folder.

```sh
cargo run -p groundtruth-app
```

A debug build optimises the heavy crates, so a track takes seconds either way.

Stages are kept in `~/.local/share/groundtruth` (`%APPDATA%\groundtruth` on Windows).

## Usage

```sh
# A track along the roads from one point to another ("lat,lon"), passing a waypoint.
groundtruth generate \
  --from 28.42629,-16.38519 \
  --via 28.40746,-16.4239 \
  --to 28.37923,-16.45917 \
  --country Spain --city Tenerife

# Same, and copy it into Assetto Corsa.
groundtruth generate --from ... --to ... --install

# Also write the game-neutral track: <id>.glb (opens in Blender) and <id>.track.json.
groundtruth generate --from ... --to ... --format ac,gltf

# An Assetto Corsa EVO mod package instead, put in EVO's mods folder and listed in its menus
# (experimental; needs EVO installed: see below).
groundtruth generate --from ... --to ... --format evo --install

# Install a track folder you built earlier.
groundtruth install tracks/gt_carretera_de_la_esperanza_tf_24

# Check a track folder, or list what's in a KN5.
groundtruth validate tracks/gt_carretera_de_la_esperanza_tf_24
groundtruth inspect tracks/gt_carretera_de_la_esperanza_tf_24/gt_carretera_de_la_esperanza_tf_24.kn5
```

The route is the shortest drive between the points, preferring proper roads over tracks and
service roads. Add `--via` points (in order) to force a particular road.

Options for `generate`:

| Option | Default | |
|---|---|---|
| `--name` | the road's OSM name | Name shown in game |
| `--id` | made from the name | Folder and KN5 name |
| `--format` | `ac` | Comma-separated: `ac` (Assetto Corsa folder), `gltf` (neutral `.glb` + `.track.json`), `evo` (EVO package) |
| `--elevation` | `auto` | `auto` (IGN MDT05 when the route is in Spain, else Copernicus), `copernicus`, `mdt05` |
| `--ortho` | `auto` | `auto` (PNOA orthophoto when the route is in Spain), `none` |
| `--ortho-res` | 0.5 | Orthophoto metres per pixel (finer makes bigger tracks) |
| `--trees` | `auto` | `auto` (trees where WorldCover maps forest), `none` |
| `--barriers` | `auto` | `auto` (guardrails where the ground drops, walls from OSM), `none` |
| `--tree-spacing` | 7 | Mean metres between trees in a forest |
| `--tree-reach` | 120 | Trees stand up to this far from the road |
| `--buildings` | `auto` | `auto` (Catastro in Spain, OSM elsewhere), `none` |
| `--building-reach` | 150 | Buildings stand up to this far from the road |
| `--layouts` | `forward` | `forward`, `reverse`, or `both` (an AC track with two layouts, each its own start, AI line and cameras) |
| `--ai-line` | `racing` | `racing` (minimum curvature within the road, 1 m off each edge) or `centre` |
| `--reach` | 250 | Metres of terrain either side of the road |
| `--out` | `tracks` | Where track folders are written |
| `--ac-dir` | found automatically | Assetto Corsa's install folder |
| `--cache` | `~/.cache/groundtruth` | Download cache |

### Assetto Corsa EVO (experimental)

`--format evo` writes `<id>.kspkg`, a mod package of the kind EVO loads since 0.10, and
`<id>.groundtruth.json`. With `--install` both go into EVO's mods folder
(`Saved Games\ACE\mods`; under Proton, inside the game's prefix), and
`groundtruth_tracks_registry.kspkg` there is rebuilt so every installed Groundtruth track appears
in the menus, with an A-to-B event, a time attack and a hot lap for each direction. To remove a
track, delete its two files and install any other one (or delete the registry too if it was the
last).

EVO's files are Protobuf messages whose schemas are compiled into the game and its SDK:
Groundtruth reads them from your own install each time and ships none of them. The track looks
come from the game's own shared materials (asphalt, grass, sand), so the package carries only
geometry and layout. Guardrails, stone walls and trees are the game's own models (its metal
guardrail and posts, its stone wall cut to 1.2 m, Aleppo and stone pines), placed as instances
where ours stand; ours stay as unseen solid walls and trunks. The game's inflatable arch stands over
the start and finish lines, as at its own rally events. Orthophotos drape the terrain as
in AC (BC1 textures in the game's tiled form). No other tool's track registry is merged with ours: whichever registry the game reads last lists its
tracks.

The public Overpass servers are often busy; Groundtruth tries several mirrors and retries with
backoff.

## Layout

| Crate | |
|---|---|
| `crates/gt-geo` | Local metric frame, OSM via Overpass, routing, elevation (Copernicus, IGN MDT05), PNOA orthophotos, Catastro buildings, ESA WorldCover land cover, a range-request COG reader, HTTP cache |
| `crates/gt-mesh` | Centreline profile, surfaces, road and verges, terrain, trees, buildings, end walls (game-neutral: east-north-up metres) |
| `crates/gt-track` | The neutral track: layout (grid, gates), AI path with speeds, metadata; glTF and JSON export |
| `crates/gt-ac` | Assetto Corsa exporter: KN5, DDS, `fast_lane.ai`, ini and UI files, validation, install |
| `crates/gt-evo` | Assetto Corsa EVO exporter: `.kspkg` packages, schemas from the installed game, track files, registry, install |
| `crates/gt-build` | The build every front end runs, from waypoints to finished tracks, reporting progress as events |
| `crates/gt-app` | The desktop app (egui): mark, review, build and install a stage |
| `crates/gt-cli` | The `groundtruth` command |

```sh
cargo test --workspace
```

GitHub Actions runs `cargo fmt --check`, `cargo clippy -D warnings` and the tests on Linux and
Windows for every push to `main` and every pull request, and opens the app in a real window on
both (`GROUNDTRUTH_SMOKE=1` makes it show the home screen and the editor, then close itself) (`.github/workflows/ci.yml`). Dependabot proposes
dependency and action updates weekly (`.github/dependabot.yml`).

Set `GT_TEST_DEM` to a Copernicus tile (`Copernicus_DSM_COG_10_N28_00_W017_00_DEM.tif`) to also
check real DEM reading against Teide's summit, `GT_TEST_MDT` to a saved MDT05 answer for
Lat(28.41,28.42) Long(-16.40,-16.39) to check MDT05 reading, `GT_TEST_PNOA` to a saved
512 x 512 PNOA JPEG to check its decoding, `GT_TEST_EVO_SDK` to EVO's `sdk.kspkg` and
`GT_TEST_EVO_EDITOR` to `AssettoCorsaEVOEditor.exe` to check package and schema reading.

The app's own tests (`crates/gt-app/src/ui_tests.rs`) drive it headless with `egui_kittest`, as a
user would: opening, the editor and its legend, opening and deleting a saved stage, the result's
install buttons, cancelling a build, undo; and every screen at 960 x 640 (the smallest window),
1280 x 800, 1920 x 1080 and 2560 x 1440, checking that no control runs off the window or sits on
another. They need no network and keep to a folder of their own.

## Documentation

- [`docs/research/`](docs/research/): Assetto Corsa Rally, AC EVO, the AC SDK.

## Support

If Groundtruth is useful to you, you can support it on [Ko-fi](https://ko-fi.com/ayozetr).

## Licence

GPL-3.0-or-later. See `LICENSE`, and `THIRD_PARTY_NOTICES.md` for the format references and the
data licences that apply to built tracks.
