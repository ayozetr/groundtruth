# Testing

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Tests that need the network are `#[ignore]`d; everything else runs offline, on Linux and Windows.

## What is covered

- **Geography**: routing (snapping to the nearest road, carriageways, junctions, dead ends), the
  parsers for Overpass, MDT05, GeoTIFF, Catastro, WorldCover and Nominatim answers, including
  malformed and oversized ones, and the cache.
- **Geometry**: the profile, road, terrain (the road always sits on it), trees, buildings,
  barriers, props.
- **The neutral track**: layouts in both directions, the AI line (the racing line opens the bends,
  keeps off the edges and runs outside-inside-outside), speeds, cameras, pace notes, glTF.
- **Assetto Corsa**: KN5, DDS and `fast_lane.ai` written and read back, a whole track written and
  validated, install (replacing our own, refusing others' and links, nothing left behind).
- **EVO**: packages written and read back, schemas found in a program, BC1 tiling against the
  game's own numbers, headings, registry rows, install refusing others' packages.
- **The build**: ids that could leave the output folder or are Windows device names are refused.
- **The app**, headless with `egui_kittest`, as a user would: it opens on the stages with the
  version and links; a new stage opens the editor and its legend (the EVO option only with EVO);
  a saved stage is listed, opened and deleted after confirming; the result offers each install and
  says when AC is missing; cancelling a build returns to the route; undo. They use a data folder
  of their own and no network.
- **Layout**: every screen at 960 × 640 (the smallest window), 1280 × 800, 1920 × 1080 and
  2560 × 1440; no control may run off the window sideways or sit on another.

## Continuous integration

GitHub Actions (`.github/workflows/ci.yml`) on every push to `main` and every pull request, on
`ubuntu-latest` and `windows-latest`:

- formatting, clippy and the tests;
- **the app opens**: a real window (Xvfb with software rendering on Linux, the runner's desktop on
  Windows). `GROUNDTRUTH_SMOKE=1` makes the app draw its home screen and the editor, close itself
  and print `smoke ok`; anything less fails the job.

The Release workflow (`.github/workflows/release.yml`) builds both programs for Windows and Linux:
as artifacts when run by hand, and as a draft release on a `v*` tag.

## Checks against real files

Set these to also check against real downloads or installs:

| Variable | Points at | Checks |
|---|---|---|
| `GT_TEST_DEM` | a Copernicus tile (`Copernicus_DSM_COG_10_N28_00_W017_00_DEM.tif`) | DEM reading against Teide's summit |
| `GT_TEST_MDT` | a saved MDT05 answer for Lat(28.41,28.42) Long(-16.40,-16.39) | MDT05 reading |
| `GT_TEST_PNOA` | a saved 512 × 512 PNOA JPEG | photo decoding |
| `GT_TEST_EVO_SDK` | EVO's `sdk.kspkg` | package reading: every path hash matches, the track registry reads |
| `GT_TEST_EVO_EDITOR` | `AssettoCorsaEVOEditor.exe` | the schemas the exporter needs are found |

## By hand

- Build a stage with `--format ac,gltf` and open the `.glb` in Blender for a look.
- `groundtruth validate <folder>` on any built AC track.
- In the game: AC, and EVO with `--format evo --install`.
