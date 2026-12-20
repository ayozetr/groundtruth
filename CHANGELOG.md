# Changelog

What changed, newest first. The format follows [Keep a Changelog](https://keepachangelog.com/);
versions follow [Semantic Versioning](https://semver.org/) once the first one is out.

## [Unreleased]

The work towards 0.1.

### Tracks

- Point-to-point tracks along real roads: the shortest drive through the given points, snapped to
  the nearest road, keeping to the carriageway that runs the stage's way.
- Elevation from the IGN's 5 m terrain model in Spain and Copernicus GLO-30 elsewhere; the road
  smoothed into a real alignment, its width and surface (asphalt, gravel, dirt) from OSM.
- Verges and terrain with cuttings and embankments; PNOA aerial photos in Spain.
- Trees where ESA WorldCover maps forest, with real canopy heights in Spain.
- Buildings from the Catastro in Spain and from OSM elsewhere.
- Guardrails where the ground drops beside the road, and walls, fences, hedges and barriers from
  OSM (the game's own fences and hedge in EVO).
- Side roads: the first 40 m of every road meeting the stage, off the track.
- EVO: the roadside dressed with the game's own models: marker posts, mirrors at blind junctions,
  street lamps through villages, rocks and shrubs of the region. AC: marker posts, rocks and
  shrubs of our own.
- Footways with raised kerbs where OSM maps them.
- Bridges laid level across their valleys, on a concrete deck with parapets and piers (grey concrete
  in EVO); tunnels laid level through the hill, in a concrete tube with portals.
- Painted lines from OSM and the road's shape: edge lines, a centre line solid through blind bends
  and dashed elsewhere, none on narrow or unsealed roads; in EVO too, where the road had none.
  Stop and give-way lines across the side roads.
- Far ground out to 3 km, coarse and seen only, so the world doesn't end at the edge (the sea
  beside a coast road, the mountains behind).
- No photo on banks too steep for one: bare ground instead of streaks, on the road's cuttings and
  embankments past 35° and on natural slopes only past 60° (mountainsides keep their photo).
- Road signs from OSM: stops and give-ways on the side roads, milestones beside the stage.
- Direction signs before the junctions, naming where each side road goes: its OSM destination, or
  the town or village it heads for.
- EVO: a minimap, a menu outline and a card picture for every layout; the card is the stage in
  3D (it was the route, which the menus then showed twice under their own minimap). Their files are named in plain ASCII, so
  a name with an ñ or accents no longer stops the game from starting.
- Bend warnings before hairpins and very tight bends, each way the stage is driven.
- Stage codes: copy a stage as one line of text and paste it into another copy of the app.
- France: 5 m terrain (IGN RGE ALTI) and aerial photos (BD ORTHO); Portugal: aerial photos (DGT).
- One direction or both; grid, timing gates, hot-lap start, end walls.
- A minimum-curvature AI racing line with a speed profile; TV replay cameras.
- Pace notes: every bend graded from the AI line, read from the start gate.

### Games

- **Assetto Corsa**: a track folder with KN5, DDS textures, `fast_lane.ai`, ini and UI files,
  checked after writing, and installed into the game.
- **Assetto Corsa EVO** (experimental): a package checked against the game's own schemas, with
  the game's own materials, guardrails, stone walls, start arches and trees chosen by region and height, aerial photos,
  A-to-B, time-attack, hot-lap, race and hot-stint events. The game reads tracks only from its own
  `content.kspkg`, so installing adds the track and its menu tables at the end of that file (the
  original bytes untouched; removing them cuts it back), and refuses while the game is running.
  Driven in the game: listed in the menus, loads, starts on the grid, minimap and menu camera.
- EVO looks: the ground photos under the game's own sand detail, which takes their colours;
  banks too steep for a photo in the same sand projected from the world, tinted with the photo;
  photos loaded whole; buildings in their three facade colours; the road without the game's
  tyre-mark layer, which needs UVs our roads don't have.
- A neutral glTF and JSON of every track.

### App

- The app shows a built track in 3D on its card: the ground in its aerial photo, the road,
  buildings, bridges and trees, turned and zoomed with the pointer. The command line writes the
  same model with `--preview`.

- A desktop app in English and Spanish: your stages as map sheets; marking a route on the IGN map
  (Spain) or OpenTopoMap, with place search, vias, dragging and undo; the roadbook with its height
  profile, exportable as text; the legend of what the track has; building with progress and cancel;
  installing in AC or EVO.
- Installed tracks in the app: Groundtruth's tracks in AC and EVO, each removable after a yes.
- A side rail between your stages and the settings: language (the system's, Spanish or English),
  the games' folders when Steam doesn't list them and where tracks and downloads go, each picked
  in the system's folder dialog or typed; the version, the source, the author and Ko-fi.
- Screens that stay whole from the smallest window (960 × 640) up.

### Platforms and quality

- Linux and Windows: the code checked for both on every change; EVO's running game detected on
  each (`/proc` under Proton, `tasklist` on Windows); Steam found in every library (on Windows through the registry too), EVO's mods
  in the real Saved Games folder, installs that leave the old track as it was if the game holds it.
- Ready-made builds for both from the Release workflow.
- A map or elevation service that answers with an error page shows as one short line (the page's
  title), not a screen of HTML; one that is busy or briefly unreachable is asked again, after 1,
  2 and 4 s, before the build gives up.
- Tests for every crate; the app tested headless as a user would and at four window sizes; CI on
  Linux and Windows that also opens the real app.
- Downloads cached and checked before caching; bad answers and odd input refused rather than
  crashing.
