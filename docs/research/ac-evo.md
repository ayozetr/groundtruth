# Assetto Corsa EVO

Research notes, 2026-12-18.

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
