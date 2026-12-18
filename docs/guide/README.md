# Groundtruth guide

How Groundtruth works, from a route on a map to a track in the game, and how to use, build, test and
extend it.

| Page | What's in it |
|---|---|
| [What a track has](features.md) | Everything a track carries today |
| [Using it](using.md) | The app and the command line, on Linux and Windows: marking a stage, building, installing, removing |
| [How a track is made](pipeline.md) | Every step from waypoints to geometry: route, elevation, road, terrain, photos, trees, buildings, barriers, layout, AI line, cameras, pace notes |
| [Architecture](architecture.md) | The crates, the game-neutral track, and how a game exporter plugs in |
| [Assetto Corsa](assetto-corsa.md) | The AC exporter: the track folder, KN5, materials, surfaces, AI, validation, install |
| [Assetto Corsa EVO](evo.md) | The EVO exporter: packages, schemas read from the game, scenes, events, the game's own props, textures, registry, install |
| [Data sources](data.md) | Where every piece of data comes from, its licence, caching and the attribution a track carries |
| [Testing](testing.md) | Unit, app, layout and start-up tests, CI, the release builds and the optional checks against real files |
| [Troubleshooting](troubleshooting.md) | What to do when a route isn't found, a download fails, an install is refused or a track doesn't show |

The repository's [README](../../README.md) is the short version, the [changelog](../../CHANGELOG.md)
says what changed and the [roadmap](../../ROADMAP.md) what comes next; the research notes in
[`docs/research`](../research) record how each game's formats were worked out.
