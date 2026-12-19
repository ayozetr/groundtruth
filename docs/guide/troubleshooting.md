# Troubleshooting

## Marking a route

- **"A point is N m from the nearest road. Move it within M m of one."** A waypoint must be near
  a drivable OSM road. Zoom in and click on the road.
- **The route takes a detour.** Add a via on the road you want; the route goes through vias in
  order. On dual carriageways, put the points on the half you'll drive.
- **"The route is N m long and a track needs at least 400."** Move the finish further.
- **"The points are N km apart; a stage can span at most 50 km."** Split it into two stages.
- **The map stays blank.** The map tiles need the internet; they are cached once seen.

## Building

- **Overpass is busy.** Groundtruth tries several public servers with backoff. If all fail, try
  again in a few minutes; whatever was fetched stays cached.
- **No aerial photo or 5 m elevation.** Both are Spain only; elsewhere the ground uses the 30 m
  model and a generic texture.
- **Cancel** stops at the next step; nothing half-written is installed.

## Installing in Assetto Corsa

- **"Assetto Corsa isn't in any of your Steam libraries."** Type AC's folder (the one with
  `content\tracks`) in the result screen, or pass `--ac-dir`. Quotes around a pasted path are fine.
- **"… exists and wasn't made by Groundtruth."** A track folder of the same name belongs to
  something else; pick another `--id` or name.
- **"Replacing … (is Assetto Corsa running?)"** Close AC and install again; the old track was
  left as it was.

## Installing in EVO

- **"… is in use: close Assetto Corsa EVO first."** EVO keeps its packages open while it runs.
- **"Assetto Corsa EVO wasn't found."** EVO must be installed through Steam. The SDK (Steam →
  Library → Tools) is preferred for the schemas; without it the game's own program is used.
- **The track isn't in the menus.** Check that `Saved Games\ACE\groundtruth` holds `<id>.kspkg`
  and `<id>.groundtruth.json`. If Steam verified the game's files or the game updated since,
  `content.kspkg` is back to the original: install again. Another tool that also edits the game's
  track tables would undo ours, and ours theirs. The game's log in `Saved Games\ACE\Logs` (under
  Proton, inside the prefix) says what it loaded.
- **After a game update** a track may need building again if the game's formats changed.

## The app

- **It opens in English, or in Spanish.** It follows the system's language.
- **Stages are gone after moving to another PC.** They live in the data folder (see
  [Using it](using.md)); copy `stages/` across.
