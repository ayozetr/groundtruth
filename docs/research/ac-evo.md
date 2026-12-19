# Assetto Corsa EVO

Research notes, 2026-12-18 (updated the same day for 0.10).

- Kunos, early access, at 0.9.1 at the time of writing. Kunos' own engine; content in `.kspkg`
  packages.
- **Official SDK**: shipped in 0.7 (June 2026), **cars only**. Kunos said custom liveries and
  "eventually tracks" would follow; no date. Multiplayer for user cars reportedly came in 0.8.
  The SDK is installable from Steam (the maintainer sees it in their library).
- Nenkai's ACEvo.Package: an unpacker for `content.kspkg` (whether that's permitted is unclear).
- No public description of the track format, physics surfaces, AI line or spawn data.

## The official SDK, as installed (2026-12-18)

Steam tool "Assetto Corsa EVO SDK", 647 MB: `AssettoCorsaEVOEditor.exe` (131 MB), `sdk.kspkg`
(476 MB) and runtime DLLs (FBX SDK, FMOD, DirectStorage, Coherent UI). No documentation files.

- `sdk.kspkg` has no readable header: encrypted or obfuscated. Not opened.
- The editor's text strings (read with `strings`, the program wasn't run) show **track editing
  code inside it**: `track_layouts.table`, `track_containers.table`, "Track Layouts > Container
  naming > Fix track", "Generate grids", "Update DRS signs", spline tools (join, ground, bake,
  markers), `UpdateMergedPitlaneSplineCommand`, `DynamicTrack` presets, race timing splits, and
  messages addressed to "track artists". Kunos' own track editor is in the SDK, apparently not
  exposed in the public release yet.
- So an EVO track is at least: layouts and containers declared in `.table` files, splines (road,
  pit lane, markers), grids, timing splits.

## Next steps

1. Read the official SDK once installed: documentation, tools, the formats it writes for cars
   (materials, LODs, packages). Only reading, nothing run.
2. Look for any track-related pieces in it.
3. Decide between waiting for official track tools and studying the format ourselves.

Sources: [overtake.gg on 0.7](https://www.overtake.gg/news/assetto-corsa-evo-opens-the-gates-to-modding-with-new-sdk-toolset.4550/),
[simracingcockpit.gg](https://simracingcockpit.gg/assetto-corsa-evo-mods/),
[assettocorsamods.net thread](https://assettocorsamods.net/threads/assetto-corsa-evo-modding.3444/).

## 0.10: official mod packages (2026-12-18)

The installed game is **0.10.1** (`Build release 0.10.1+release.112`, from its log). Since 0.10 the
game loads **mod packages** in `.kspkg` form from `%USERPROFILE%\Saved Games\ACE\mods` (under
Proton: the prefix's `Saved Games/ACE`). The game's own content is one 105 GB `content.kspkg`.

From the game's log, a track is loaded as `content\tracks\<name>\<name>.scene`; the game mode
looks for collections of scene actors with splines (`track_limits_left`...), spawn points
(`StartingPositionType_OnTrack`) and TV cameras.

### The `.kspkg` container

Described in [ArakiW/ac2evo-converter](https://github.com/ArakiW/ac2evo-converter) (MIT), an AC1 to
EVO converter, and **checked by us against the installed `sdk.kspkg`** with a reader of our own
(2,425 entries, every path hash matching):

- File payloads one after another from offset 0, zero-padded so they end on a 1 MiB boundary.
- Payloads are XOR-ed from their first byte with the little-endian 64-bit key
  `0x9F9721A97D1135C1`, except `.texturemips` (stored raw for DirectStorage).
- At the end, a fixed 64 MiB file table (262,144 slots of 256 bytes), XOR-ed with the same key.
  Each entry: path (UTF-8, backslashes, up to 227 bytes, zero-padded), is-directory byte (228),
  is-encrypted byte (229), path length u16 (230), FNV-1a 64 of the lower-cased path as UTF-16LE
  (232), size u64 (240), offset u64 (248). Directories are entries too (size and offset 0).
  Entries are sorted by hash.

### Data formats

The data files (`.track`, `.scene`, `.mesh`, `.table`...) are **Protobuf messages**. Their schemas
are compiled into the SDK editor (and the game) as standard embedded `FileDescriptorProto`s and
can be read from the installed executable. Groundtruth will read them from the user's own SDK at
run time and never ship them.

Per the converter's README, a track package holds `.track` and `.scene` files, chunked static
meshes, physics colliders with surface definitions, starting grids, pit boxes, hot-lap spawns,
timing gates, AI splines (fast lane and pit lane) and track maps; tracks are registered through a
separate small package rather than by editing `content.kspkg`.

`sdk.kspkg` holds `system\tracks.table` (the track registry) and shared track assets
(`content\tracks\common_assets`: post-processing, curves, sky, overrides).

### What an official track is made of

Read from `content.kspkg`'s file table only (151,853 entries; 20 tracks, from about 2,300 files
for Oulton Park and Laguna Seca to 24,650 for Eifel). Oulton Park, two layouts:

| File | Size | What it seems to be |
|---|---|---|
| `oulton_park.track` | 99 B | The track's descriptor |
| `oulton_park.scene` | 41 MB | The main scene: meshes and their placement |
| `containers/layout_<l>.scene` + `.splinedata.json` | 0.2-0.9 MB | The layout's splines (centre, limits) |
| `containers/spawnpoints_{grid,hotlap,pitlane,rolling_start_<l>}.scene` | 0.1-34 KB | Spawn points |
| `containers/timelines_<l>.scene` | <1 KB | Timing lines |
| `containers/tv2_cameras_<l>.scene`, `tvcam_<l>_set1.scene` | 3-6 KB | Replay cameras |
| `containers/pitlane_{race,zones}.scene`, `marshalls_<l>.scene`, `big_screens.scene`, `fmod_*.scene` | | Pit lane, marshals, screens, sound |
| `layouts/layout_<l>.ideal_line.aisplinedata`, `.pitlane.aisplinedata` | 0.4-1.2 MB | AI lines |
| `layouts/layout_<l>.trackcontrolpoints` | 4-5 KB | Control points along the layout |
| `dynamic_track/<l>.dynamictrackpresetcompressed` | 11 MB | Rubber/grip evolution (perhaps optional) |
| `meshes/`, `materials/`, `textures/` (`.texture` + `.texturemips`), `irradiance_volumes/` | | Assets |

Much of this maps onto the neutral track: layout splines, AI line, grid, hot-lap spawn, timing
lines (gates), TV cameras. A point-to-point stage has no pit lane; what the game needs instead
is the next thing to learn.

### What we learnt from the game's own files (2026-12-18)

Read with the schemas from the SDK editor (2,342 messages):

- **Registry.** `system\tracks.table` (track: name, folders, scene, `.track`, nation, coordinates),
  `system\track_containers.table` (one row per event: layout, flags such as `is_base_layout`,
  `is_time_attack`, `is_hotlap`, `is_instant_race`, `is_a_to_b`, and the container scenes the
  event adds) and `system\track_layouts.table` (per layout: low-drag sections, rolling start).
- **`.track`** is small: altitude and dynamic-track grip.
- **Main scene**: static-mesh actors (mesh path, `surface_id`, a collider), one surface-definition
  actor (grip, rain, vibration and a surface type per id), track info, a macro irradiance volume,
  probes, lights, decals, and container actors pointing at the other scenes.
- **Layout scene**: spline actors named `track_limits_left`, `track_limits_right`,
  `track_center_spline` and `ideal_line` (the game looks them up by name).
- **Timing**: zone actors whose geometry is a thin quad across the road; a `timelines` instance
  makes them timing lines. An `a_to_b` instance (`Start_A`, `Finish_B`) makes them the start and
  finish of an A-to-B event, as the game's own academy events do.
- **Spawn points**: starting-position actors with types (Grid, Pit, Box, OnTrack) and slots.
  Headings are rotations about y of atan2(x, z) of the forward vector, in degrees.
- **AI line**: `AISplineData`, points with lengths and a payload per point (speed, radius, sides,
  walls, forward vector, gas, brake, grade).
- **Meshes**: `MeshData` with LODs of flat float arrays (positions, normals, tangents with
  handedness, colours, two UV sets) and batches naming a material. Axes as AC's (x east, y up,
  z south), counter-clockwise from the front.
- **Materials**: a track's materials usually stand on a shared one
  (`baseMaterialPath` in `content\tracks\common_assets\materials`) with a few overrides. Several
  shared ones (`asphalt_old`, `grass`, `sand`) are `UberBiplanarMaterial`: projected in world space,
  so they need no UVs of ours. The `TerrainNew` ones belong to terrain actors, not meshes.
- **Shared props**: the game has metal guardrails (4.3 m sections and posts), a stone wall (4.4 m),
  Aleppo and stone pines, palms, rocks and a rally start kit (inflatable arch, lights, marshals) in
  `common_assets`, which a track can place as instances without copying them.

### Plan

1. Done: `gt-evo` reads and writes `.kspkg`, tested on our own packages and on `sdk.kspkg`.
2. Done: schemas from the installed SDK at run time; messages built from JSON and checked against
   them.
3. Done: one official track's files studied with those schemas.
4. Done, untested in game: `--format evo` writes geometry, surfaces, splines, spawn points,
   timing and A-to-B lines, AI line and registry rows, and `--install` puts them in `mods`.
5. Done, untested in game: the game's own guardrails (with posts), stone walls and pines as
   instance sets by 250 m square, from neutral props (`gt_mesh::props`).
6. Done, untested in game: orthophotos as BC1 textures, each with a material standing on the
   game's plain `UberMaterial` (tyre barriers) with our image for colour and its other maps off.
7. Next: a test in the game.

### Textures

Read from the game's own: `.texture` is a `TextureMetadata` (size, mips down to 1 x 1, pixel
format, `isTiled`, tiling info); `.texturemips` holds every mip cut into 64 KiB tiles, row-major,
each tile's rows linear (BC1: 512 x 256 texels, 1,024-byte rows; BC7: 256 x 256). A mip smaller
than a tile takes a whole tile, filled from its top-left. A 4096 x 2048 BC1 texture: 13 mips in
94 tiles (64, 16, 4, then one each), exactly its `.texturemips` size.

## Track tables from mods don't load (2026-12-19, game 0.10.2)

Tested in the game: `groundtruth_tracks_registry.kspkg` in `Saved Games\ACE\mods` held the three
track tables with our track added, and decoded correctly. The track didn't appear in the track
selection. To tell "our rows are wrong" from "the tables aren't read", the registry's copy of
Oulton Park was renamed "Oulton Park GT" in all three tables, consistently; after a restart that
began after the change, the menu still said "Oulton Park". So the game reads `system\*.table` only
from `content.kspkg`: mod packages can add files but not replace the game's.

Other findings on the way:

- The program's strings show mods in `<Documents>\mods`, Documents being `Saved Games\ACE` (the
  log's "Documents Path"), and name only car mods (`ModdedCarContentData`); car mods carry a
  `<id>.json` (a `ListCarsResponse`) beside the package.
- The menus look for `/images/tracks/<id>.texture` and `/images/trackmaps/<id>.svg`, `<id>` being
  `<name>-<layout>` with dashes in the name turned to `_`, spaces to `_`, lower case
  (`ksUI.getTrackId` in `uiresources\js\components.js`).
- Every official track has Race and Hot Stint events; `timezone` is absent from some rows (the
  enum's default, UTC).

Ways left: wait for Kunos to open tracks to mods (the SDK only does cars so far), or patch the
tables inside the user's own `content.kspkg` (Steam's file check would undo it, and every game
update too).

