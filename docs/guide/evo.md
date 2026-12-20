# Assetto Corsa EVO

`crates/gt-evo` writes a mod package of the kind EVO loads since 0.10. It is **experimental**: the
files are checked against the game's own schemas, but tracks are still being tried in the game.
How the formats were worked out is in [`docs/research/ac-evo.md`](../research/ac-evo.md).

## What it needs

EVO installed (from Steam), and ideally the free EVO SDK (Steam → Library → Tools). EVO's data
files are Protobuf messages whose schemas are compiled into the SDK editor and the game. Groundtruth
reads them from the installed program each time (`gt_evo::schema`, which finds the embedded file
descriptors) and never ships them. Every file is built as JSON and checked against those schemas,
so a misspelt field is an error at build time rather than a broken track in the game.

## The package

A `.kspkg` is a set of files followed by a 64 MiB file table (`gt_evo::kspkg`):

- file contents one after another, each XOR-ed with the format's 8-byte key except `.texturemips`
  (stored raw, so the game can stream it), the whole padded to 1 MiB;
- then 262,144 table slots of 256 bytes, XOR-ed too: path, folder and encryption flags, path
  length, a 64-bit FNV-1a hash of the lower-cased path (as UTF-16), size and offset; sorted by
  hash, folders included.

## What is in a track

Under `content\tracks\<id>\`:

| File | Message | What |
|---|---|---|
| `<id>.track` | `TrackData` | Altitude and dynamic-track grip |
| `<id>.scene` | `SceneData` | The main scene: every mesh as a static-mesh actor (with a collider and surface where solid), the surface definitions, track info, an irradiance volume, the game's props as instance sets, the arches, and containers for each layout |
| `static_mesh\*.mesh` | `MeshData` | Our meshes in the game's axes, with normals, tangents, colours and UVs |
| `materials\*.material` | `MaterialData` | Thin materials standing on the game's shared ones |
| `textures\ortho_nnn.texture` + `.texturemips` | `TextureMetadata` | The orthophotos |
| `containers\layout_<dir>.scene` | `SceneData` | Splines the game looks up by name: `track_limits_left`, `track_limits_right`, `track_center_spline`, `ideal_line` |
| `containers\spawnpoints_<dir>.scene` | `SceneData` | Grid, pit and box spots (a stage has no pit lane) and the hot-lap start |
| `containers\timelines_<dir>.scene` | `SceneData` | Start and finish as timing lines (thin quads across the road) |
| `containers\atob_<dir>.scene` | `SceneData` | The same as A-to-B start (`Start_A`) and finish (`Finish_B`) zones |
| `layouts\layout_<dir>.ideal_line.aisplinedata` | `AISplineData` | The AI line: points, lengths, and per point speed, radius, sides, walls, direction, gas, brake, grade (also given as the pit lane) |

## Looks: the game's own

- **Materials**: road, grass and gravel stand on the game's shared world-projected materials
  (`asphalt_old`, `grass`, `sand`), so they need no textures of ours. The asphalt is a whole copy
  of `asphalt_old` with its green layer off: that layer lays old tyre marks and dirt along a second
  set of UVs our roads don't have, and our vertex colours (all white) show every layer at full
  strength, so it likely made the reddish-brown patches. The painted lines are meshes of their own
  on a plain off-white material.
- **Bridges, tunnels and footways** are the game's sand projected from the world, as the banks
  are, in a concrete grey. A thin material of ours on the game's own `concrete_base` (a
  `DynamicTrack` material) hung the game while it loaded, before its first frame (its resource
  thread spinning, nothing read from disk), so every material of ours stands on a world-projected
  one (`UberBiplanarMaterial`).
- **Orthophotos**: each a BC1 texture in the game's tiled form (every mip cut into 64 KiB tiles
  of 512 × 256 texels, row by row), with a material standing on a plain textured one of the game's,
  our image as its colour and its other maps off.
- **Props**: the game's metal guardrail and its posts, its stone wall (cut down to 1.2 m), its
  wooden fence and its post-and-wire fence (each cut to the section and to our height), its
  clipped hedge, and its
  trees are placed as instances where our props stand, grouped by 250 m square. The trees follow
  the region and the height above the sea (`gt_mesh::flora`): in the Canaries, palms by the coast
  thinning out by 600 m and pines above; in Mediterranean Iberia, southern France and Corsica,
  Aleppo and stone pines with a few cypresses, pines only above 1300 m; elsewhere broadleaf trees
  (beech, plane, birch, poplar, maple), giving way to spruce between 1000 and 1600 m. Our own
  barrier meshes and tree trunks stay, unseen, for collision.
- **Roadside dressing**, the game's models too: its marker post, its convex mirror on a pole, its
  street lamp (arm over the road), five rocks and boulders (the nearest in size, scaled to the size
  asked) and shrubs by region: dry scrub, saltbush, yucca and dwarf palms in the Canaries, forest
  shrubs and bushes elsewhere. Not solid.
- **Menus and minimap**: for each layout, a minimap texture (the road in white on a clear square),
  the outline the track menus draw (an SVG) and a card picture (the stage in 3D: the light preview
  model with the far ground and the sea, from high up to the south-west, drawn by our own
  rasteriser; the game's own cards are pictures of their tracks, 3840 by 2160, and the menus draw
  the minimap over them, so a route drawn on the card showed twice), under
  `uiresources\images\trackmaps` and `uiresources\images\tracks`, named `<track>-<layout>` from
  the names shown (lower case, spaces as underscores) as the game's own are. Every event row
  carries the `layout_image` numbers that place cars on the minimap: a point (x, z) lands at
  `(x - min_x) * (2048 - 2 * margin) / k_multiplier + margin + offset_x` (z alike) on a 2048 px
  square, north up; `k_multiplier` is the long side of the road's box in metres and the offsets
  centre the short side. Checked by laying Oulton Park Fosters' centreline over the game's own
  minimap.
  The images' names come from the track's and layout's names in plain ASCII (ñ becomes n, accents
  go): a path in the package with an ñ in it hung the game while it loaded, before its first
  frame. The names shown in the menus keep their ñ and accents.
- **Photos** go in whole (all their mip levels, untiled), not streamed in tiles. On the ground they
  are the base colour of the game's own sand material, whose world-projected gravel layer lies
  over them, modulated by them: the detail stays sharp up close and takes the photo's colours (a
  photo alone, seen nearly edge-on from the driver's seat, looks smeared). Read from the user's
  game at build time, never shipped.
- **Banks** too steep for the photo are the same sand projected from the world on every side
  (through the UVs, draped from above, it streaked down the slopes), tinted with the photo's mean
  colour there; one material per colour, rounded to 16 levels a channel.
- **Buildings**: facades in three plain colours and grey roofs, each a small texture of our own
  on the same material as the photos.
- **Cameras in the menus**: every event adds the game's own camera sequence around the car (as
  its base layouts do); without one the camera sat at the world's origin, under the ground.
- **Textures** are marked high priority, as the game's own close-up track textures, so they stream
  in at full detail.
- **Signs**: stops, give-ways and bend warnings are the game's own signs (its German bend
  warnings, 103-10 and 103-20), turned to face the way ours do;
  milestones are our meshes with the sign atlas as a texture.
- **Arches**: the game's inflatable arch over each start and finish line, as at its rally events.

Nothing of the game's is copied: the package refers to its assets by path.

## Surfaces

Defined in the main scene: `tarmac` (grip 0.98), `gravel` and `dirt` (sand-type, lower grip, more
wear and bumps), `side` and `side_unsealed` for side roads (not valid track), `grass` (0.55) and
`wall`. Visible-only meshes (roofs, props) have no collider.

## In the menus

The game lists tracks from three tables in its own package (`system\tracks.table`,
`track_containers.table`, `track_layouts.table`), and it **doesn't take them from mod packages**
(checked in 0.10.2: a mod that renamed Oulton Park left the menu unchanged). A package in the mods
folder can add files, not replace the game's.

It reads a track's own files from there neither: a track listed that way found none of its spawn
points and the game stopped. So installing in EVO **changes the game's `content.kspkg`**, and the
app asks first:

- Every file of every installed Groundtruth track, and the three tables (the game's own as shipped
  plus those tracks), are written at the end of `content.kspkg`, followed by a new file table: the
  original's entries byte for byte, the three tables pointing at the new data, and entries for the
  tracks' files and folders, in hash order. Nothing of the game's moves; the original file table
  stays where it was. A track whose files would land on one of the game's own isn't installed.
- `Saved Games\ACE\groundtruth` keeps each installed package, its registration and
  `content_patch.json`, the file's length before and after. Each install starts again from the
  original, so nothing is listed twice; with no Groundtruth track left, the file is cut back to its
  original length, byte for byte the same.
- Steam's "Verify integrity of game files", or a game update, puts the original back; install
  again afterwards.

Each direction gets a base layout and five events: **A to B**, **Time Attack**, **Hot lap**,
**Race** and **Hot Stint**, the last two because the game's own tracks all have them.

## Install

`gt_evo::game` finds EVO and its SDK in Steam's libraries, and the mods folder: `Saved Games\ACE\mods`
on Windows (the shell's Saved Games folder, even if moved) or the same inside the game's Proton
prefix. Before touching anything it checks that the game isn't holding the package or the registry
(close EVO first), copies beside the destination and renames, refuses to replace a package it
didn't make, and rebuilds the registry.

## Studying the game's files

`cargo run --release -p gt-evo --example evo_dump -- <program> ...` prints any file of a package as
JSON with the schemas of an installed program, lists a package, writes a file out as stored
(`--raw`), prints a message's schema, or lists
which materials a track's meshes use. It is how the game's own tracks were studied; what it prints
is the game's and stays on your machine.
