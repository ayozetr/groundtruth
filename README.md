# Groundtruth

[![CI](https://github.com/ayozetr/groundtruth/actions/workflows/ci.yml/badge.svg)](https://github.com/ayozetr/groundtruth/actions/workflows/ci.yml)
[![Release builds](https://github.com/ayozetr/groundtruth/actions/workflows/release.yml/badge.svg)](https://github.com/ayozetr/groundtruth/actions/workflows/release.yml)
[![Licence: GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-blue)](LICENSE)
[![Rust 1.95+](https://img.shields.io/badge/rust-1.95%2B-orange?logo=rust)](https://www.rust-lang.org/)
[![Linux | Windows](https://img.shields.io/badge/platforms-Linux%20%7C%20Windows-informational)](docs/guide/using.md)
[![Ko-fi](https://img.shields.io/badge/Ko--fi-support-FF5E5B?logo=ko-fi&logoColor=white)](https://ko-fi.com/ayozetr)

Build drivable tracks from real roads, for Assetto Corsa and Assetto Corsa EVO. Mark two points on
a map: Groundtruth follows the roads between them, lays them over the real terrain with its aerial
photo, trees, buildings and guardrails, and installs the track in the game.

> **Status: early development.** The app and the command line work end to end and check their own
> output. Assetto Corsa tracks are being tried in the game; the EVO export is experimental.

## Getting it

- **Builds** for Windows and Linux come from the [Release workflow](https://github.com/ayozetr/groundtruth/actions/workflows/release.yml)
  (each archive has the app, `groundtruth-app`, and the command, `groundtruth`).
- **From source**, with Rust 1.95 or newer:

  ```sh
  git clone https://github.com/ayozetr/groundtruth.git
  cd groundtruth
  cargo build --release
  ```

You need Assetto Corsa or Assetto Corsa EVO from Steam to drive the tracks, and the internet the
first time an area is built (downloads are cached).

## Quick start

Open `groundtruth-app`, start a new stage, click the map where it starts and where it ends, and
press **Build the stage**; then **Install in Assetto Corsa** (or **in EVO**).

Or from the command line:

```sh
groundtruth generate --from 28.42629,-16.38519 --to 28.37923,-16.45917 --install
```

## Documentation

- [What a track has](docs/guide/features.md)
- [Using the app and the command line](docs/guide/using.md)
- [How a track is made](docs/guide/pipeline.md), [architecture](docs/guide/architecture.md)
- [Assetto Corsa](docs/guide/assetto-corsa.md) and [Assetto Corsa EVO](docs/guide/evo.md) exporters
- [Data sources](docs/guide/data.md), [testing](docs/guide/testing.md), [troubleshooting](docs/guide/troubleshooting.md)
- [Changelog](CHANGELOG.md) and [roadmap](ROADMAP.md)

## Data and licence

Groundtruth uses open data only: OpenStreetMap; the elevation models and aerial photos of Spain's
and France's IGN, Portugal's DGT photos and Spain's Catastro; Copernicus GLO-30 and ESA
WorldCover. Every track carries the attribution it
needs; see [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES.md).

The code is under the GNU General Public License v3.0 or later ([LICENSE](LICENSE)).

## Support

If Groundtruth is useful to you, you can support it on [Ko-fi](https://ko-fi.com/ayozetr).
