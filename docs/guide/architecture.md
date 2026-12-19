# Architecture

A Cargo workspace of small crates, each with one job. Data flows one way: geography in, a neutral
track in the middle, one exporter per game out.

```
gt-geo ──► gt-mesh ──► gt-track ──┬──► gt-ac   (Assetto Corsa)
  data       geometry    neutral   ├──► gt-evo  (Assetto Corsa EVO)
                         track     └──► glTF + JSON (in gt-track)
                 ▲
            gt-build  (the pipeline: plan, build, events)
             ▲     ▲
        gt-cli    gt-app
```

| Crate | Job |
|---|---|
| `gt-geo` | The local frame; HTTP with an on-disk cache; Overpass (roads, buildings, barriers); routing; elevation (Copernicus GeoTIFF via range reads, IGN MDT05); PNOA photos; Catastro; ESA WorldCover; Nominatim place search |
| `gt-mesh` | The road profile, road and verges, terrain, trees, buildings, barriers, props, the app's light preview model; images. Game-neutral: east-north-up metres, counter-clockwise triangles, meshes tagged with what they are (`Kind`) |
| `gt-track` | The neutral `Track`: meta, meshes, images, props and one `Variant` per direction (profile, layout, AI line, cameras); pace notes; sprites; glTF and JSON export |
| `gt-ac` | Assetto Corsa: KN5, DDS, textures, `fast_lane.ai`, ini and UI files, validation, Steam lookup and install |
| `gt-evo` | Assetto Corsa EVO: `.kspkg` packages, schemas read from the installed game, track files, textures, registry, install |
| `gt-build` | The pipeline both front ends run: `plan()`, `build()`, `generate()`, with progress events and cancelling |
| `gt-cli` | The `groundtruth` command |
| `gt-app` | The desktop app (eframe/egui, walkers for the map) |

## The neutral track

`gt_track::Track` is everything a game needs and nothing game-specific:

- **meshes** tagged by kind (road, verge, terrain, wall, tree, building, roof, barrier), with a
  surface for road meshes, an optional image (an orthophoto), a view distance and a style;
- **images** the meshes refer to;
- **props**: guardrail and wall sections and trees as positions, headings and sizes;
- **variants**, one per direction: the profile in driving order, the layout (grid, hot-lap start,
  start and finish gates), the AI line with speeds, the cameras;
- **meta**: name, place, country, origin, length, widths, road names; the attribution and the
  centreline (ODbL asks for it to travel with derived works).

An exporter only converts: axes (both AC games use x east, y up, z south), names, materials and
file formats. It never needs the network or the source data.

## Adding a game

1. A crate `gt-<game>` that reads a `&Track` and writes the game's files.
2. A `Format` variant and its branch in `gt-build`'s `build()`, with a `Stage` for its events.
3. An option in the CLI's `--format` (automatic, from the enum) and, if it installs, in the app.
4. Its page in this guide and its notes in `docs/research`.

## Conventions

- Rust 1.95, edition 2024, `cargo fmt` and `clippy -D warnings` clean; GPL-3.0-or-later.
- Comments say why, in plain English. Tests sit next to the code they test.
- Downloads go through `gt_geo::http::Client`: a polite user agent, retries, a cache keyed by the
  request, answers validated before caching.
- Writing into a game is always staged and only ever replaces Groundtruth's own files.
