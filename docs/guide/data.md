# Data sources

Groundtruth uses open data only. The full notices are in
[THIRD_PARTY_NOTICES](../../THIRD_PARTY_NOTICES.md); every track carries the ones it needs in
`ATTRIBUTION.txt`, and the OSM centreline it was built from as `centreline.geojson`.

| Data | Source | Where | Licence |
|---|---|---|---|
| Roads, their widths, surfaces, names and line markings; walls and barriers; signs and place names; buildings outside Spain | OpenStreetMap via Overpass | everywhere | ODbL 1.0 |
| Terrain, 5 m | IGN MDT05 (WCS) | Spain, incl. Balearics and Canaries | CC BY 4.0 |
| Terrain, about 5 m | IGN RGE ALTI (Géoplateforme WMS-R, float32) | mainland France and Corsica | Licence Ouverte 2.0 |
| Surface model, ~30 m | Copernicus DEM GLO-30 (COG on AWS) | everywhere | Copernicus licence, with attribution |
| Aerial photo, 0.5 m by default | IGN PNOA (WMS) | Spain | CC BY 4.0 |
| Aerial photo | IGN BD ORTHO (Géoplateforme WMS-R) | France | Licence Ouverte 2.0 |
| Aerial photo | DGT Ortos 2025, 25 cm (WMS) | mainland Portugal | CC BY 4.0 |
| Buildings and floor counts | Catastro INSPIRE WFS | Spain (outside Navarre and the Basque Country) | Catastro's terms, with attribution |
| Land cover (where trees stand) | ESA WorldCover 2021 | everywhere | CC BY 4.0 |
| Map while marking | IGN MTN raster (WMTS) / OpenTopoMap | Spain / elsewhere | CC BY 4.0 / CC-BY-SA |
| Place search | Nominatim | everywhere | ODbL |

## How it's fetched

- Everything goes through one HTTP client with Groundtruth's user agent, retries with backoff and
  an on-disk cache (`~/.cache/groundtruth`, `%LOCALAPPDATA%\groundtruth`). A stage built once can be
  built again offline.
- Answers are checked before caching: an Overpass error page, a truncated grid or a broken image
  is refused and fetched again rather than kept.
- Copernicus tiles are read by range requests: only the blocks a route needs.
- Nominatim is only asked when Enter is pressed, and answers are cached, as its usage policy asks.
- Map tiles are cached per map.

## Limits worth knowing

- OSM is as good as its mappers: a missing `surface` tag means asphalt, a missing `width` a width
  by road class, and one-way is only taken from motorways and trunks.
- Each country's sources are used when the whole route is in it: a stage across a border gets
  Copernicus and no photo.
- France's elevation service serves its finest level at about 5 m (0.0000429° cells); the 1 m
  RGE ALTI exists only as whole-département downloads, not used.
- Portugal's own LiDAR terrain model needs an account to download, so Portugal's ground is
  Copernicus, with the DGT photo on it.
- Elsewhere the ground is the 30 m surface model (tree tops and roofs included), so forest and
  towns look bumpier, and there is no aerial photo.
- Guardrails are rarely mapped, so they are placed where the ground drops.
