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
- Guardrails where the ground drops beside the road, and walls and barriers from OSM.
- Side roads: the first 40 m of every road meeting the stage, off the track.
- Far ground out to 3 km, coarse and seen only, so the world doesn't end at the edge (the sea
  beside a coast road, the mountains behind).
- No photo on banks too steep for one: bare ground instead of streaks.
- Road signs from OSM: stops and give-ways on the side roads, milestones beside the stage.
- EVO: a minimap, a menu outline and a card picture for every layout.
- Bend warnings before hairpins and very tight bends, each way the stage is driven.
- App settings in a side rail: the language, the games' folders when Steam doesn't list them,
  where tracks and downloads go, and the project's links.
- Stage codes: copy a stage as one line of text and paste it into another copy of the app.
- France: 5 m terrain (IGN RGE ALTI) and aerial photos (BD ORTHO); Portugal: aerial photos (DGT).
- One direction or both; grid, timing gates, hot-lap start, end walls.
- A minimum-curvature AI racing line with a speed profile; TV replay cameras.
- Pace notes: every bend graded from the AI line, read from the start gate.

### Games

- **Assetto Corsa**: a track folder with KN5, DDS textures, `fast_lane.ai`, ini and UI files,
  checked after writing, and installed into the game.
- **Assetto Corsa EVO** (experimental): a mod package checked against the game's own schemas, with
  the game's own materials, guardrails, stone walls, pines and start arches, aerial photos,
  A-to-B, time-attack and hot-lap events, installed into the mods folder and listed in the menus.
- A neutral glTF and JSON of every track.

### App

- A desktop app in English and Spanish: your stages as map sheets; marking a route on the IGN map
  (Spain) or OpenTopoMap, with place search, vias, dragging and undo; the roadbook with its height
  profile, exportable as text; the legend of what the track has; building with progress and cancel;
  installing in AC or EVO.
- The version and links to the code, the author and Ko-fi on the home screen.
- Screens that stay whole from the smallest window (960 × 640) up.

### Platforms and quality

- Linux and Windows: Steam found in every library (on Windows through the registry too), EVO's mods
  in the real Saved Games folder, installs that leave the old track as it was if the game holds it.
- Ready-made builds for both from the Release workflow.
- Tests for every crate; the app tested headless as a user would and at four window sizes; CI on
  Linux and Windows that also opens the real app.
- Downloads cached and checked before caching; bad answers and odd input refused rather than
  crashing.
