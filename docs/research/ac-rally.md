# Assetto Corsa Rally

Research notes, 2026-12-18; checked against the installed game on 2026-12-19 (below). Nothing
has been built or loaded in the game yet.

## The game and modding

- Kunos / Supernova, early access. **Unreal Engine 5.6.1**, IoStore containers (unencrypted,
  Oodle-compressed), unversioned properties.
- Official community tools so far: liveries only (update 0.6). No stage SDK, and no known Kunos
  statement on stage mods.
- Community stages install as **`~mods` pak mods** in `acr\Content\Paks\~mods`: each a triplet
  `zz_<name>_P.{pak,utoc,ucas}` with an empty `.pak` stub. Base `pakchunk*` files are never touched;
  Steam's file check ignores `~mods`.
- Stages appear through the game's **menu DataTables**. The game loads one menu registry at a time,
  so packs from different authors overwrite each other's menus unless a tool merges the registries.
- Packs are built against one game build and **break on updates** (acr-extrastages tags releases
  `b<build>-<version>` and rebuilds after each patch).

## Checked on the installed game (2026-12-19)

Steam app 3917090, build 26756580, 28 GB, installed under Proton. Only the plain-text manifests,
the containers' headers and the program's strings were read; no asset was extracted.

- **Containers**: every `pakchunk*.utoc` has container flags 9 (compressed, indexed): **not
  encrypted, not signed**, with an all-zero encryption key GUID. `pakchunk0` also has a legacy
  `.pak` (83 MB). So `~mods` containers aren't blocked by signing.
- **Stages** (`Manifest_UFSFiles_Win64.txt`): ten stage levels in five rallies, each a `.umap`
  under `acr/Content/Levels/` with a World Partition `_Generated_` folder of streaming cells and
  a `…BakedOcclusionTextures` folder: Alsace (Munster, Saverne), Greece (Elatia, Loutraki),
  Monte Carlo (Bollène, Sisteron), Sweden (Vårgåsen, Fredriksberg), Wales (Hafren North, Hafren
  South); plus a service park per rally, an ice driving school (Livigno), the Wales menu level and
  an empty one for dedicated servers.
- **Menu pictures**: `acr/Content/Data/UITextures/Tracks/Tracks/<Rally>/<Stage>/`.
- **The program** names stage configuration in its strings: `ConfigureStageVariants`,
  `AutoFixStageConfigs`, `GetRallyWeekendStagesInfos`, `MaxStagesPerEvent`, and
  `CareerGeneratedStage`. The engine version isn't in its plain strings (5.6.1 above is from the
  community's notes).
- **Pace notes** are FMOD banks (`FMB_Pacenotes.bank`) for the voice, and tables for the notes.

What's still unknown can only be found by building a minimal pak and loading it: whether it
needs a stage slot, how the menu registry merges, and how the game runs under Proton here.

## Anatomy of a stage

From [acr-extrastages `docs/acr-stage-anatomy.md`](https://github.com/cherrymcgerry/acr-extrastages/blob/main/docs/acr-stage-anatomy.md)
(MIT / Apache-2.0), on Wales "Hafren South":

- **Registration chain** (under `/Game/Data/Database/Main/`): `DT_TracksLocations` (a rally:
  country, surface, list of tracks) → `DT_Tracks` (name, map images, level, variants) →
  `DT_Levels` (path to the `.umap`) and `DT_TracksVariants` (forward/reverse: names, surface,
  length, elevation, start location, sector list, AI car data, weather) → `DT_DataLayers`.
  Pace notes are `DT_Pacenote<Stage><Direction>` tables.
- **Level**: World Partition (`MainGrid` cell 35,000 uu), one persistent package plus streaming
  cells and HLODs. Physics goes through a `TrackAvatar` actor (`dmphysics`) with baked data and a
  physical-material mapping.
- **Gameplay cells** per variant: a `SplinesActor` with `IdealSpline`, `CenterSpline`,
  `LeftBorder`, `RightBorder`, `Contour`, in world-space centimetres; start/sector/finish actors;
  start and end sequence triggers; a pace-note setup actor; respawn planes; marshals.

That maps well onto what our neutral core already produces: centreline, borders, an ideal line,
gate distances, a forward variant (reverse to add).

## Open tools

| Tool | Licence | Use to us |
|---|---|---|
| [cherrymcgerry/acr-extrastages](https://github.com/cherrymcgerry/acr-extrastages) | MIT / Apache-2.0 | Converts DiRT Rally 2.0 stages (from the user's own copy) into ACR stages, on the user's PC. Its docs (stage anatomy, validation, load proofs, updating after a patch) are the main reference. Uses CUE4Parse (Apache-2.0) to read the game and retoc to pack |
| [trumank/retoc](https://github.com/trumank/retoc) | MIT | Rust. Converts between IoStore containers and legacy packages |

Oodle is proprietary (RAD/Epic): tools fetch it on the user's machine and never redistribute it.

## Two ways to build a stage

1. **Templates, no editor** (acr-extrastages' way): read the game's own cooked assets, replace
   geometry, splines and table rows, repack with retoc. Light and fully automatable, but tied to
   the game build.
2. **Unreal Editor 5.6 mod kit**: a project that mirrors the game's classes, import meshes,
   cook, package. Closer to how the game itself is made, but a ~100 GB editor and slow cooks.

Chosen: try 1 first, with a minimal stage.

## Open questions

- Does a pak with only a new level and new table rows load, or must it replace a stage slot?
- How big can geometry be before streaming cells are required?
- Can Oodle run on Linux for packing (it has Linux builds; to check), and does ACR run under Proton?
