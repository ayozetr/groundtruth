# Assetto Corsa (2014) SDK

Steam tool "Assetto Corsa Editor", 79 MB, installed 2026-12-18. It's ksEditor (Windows, .NET) with
its runtime, shaders and a few sample objects. No written track guide.

## What's useful

- **Official shader documentation**, `system/shaders/html/<shader>/<shader>.html`, one page per
  shader. `ksPerPixel` takes `ksAmbient`, `ksDiffuse`, `ksSpecular` (each "light multiplier,
  range [0, +inf)"), `ksSpecularEXP`, `ksEmissive`, `ksAlphaRef`, and one texture `txDiffuse`:
  exactly what Groundtruth writes. Other track shaders worth a look later: `ksMultilayer` (blended
  ground), `ksPerPixelMultiMap` (normal/detail maps), `ksGrass`, `ksTree`.
- **KN5 files made by Kunos**, `content/objects3D/`:
  - `sphere.kn5`: **version 5**. Our reader parses it completely: one `GL` material, an `FBX: sphere.FBX` dummy holding a `Sphere001` dummy holding the mesh
    (151 vertices, 224 triangles). Confirms the material and node layout, nested nodes included.
  - `axis.kn5` and `__axis.kn5`: **version 4**, an older layout: materials have no depth-mode
    field (blend and alpha-test bytes are followed straight by the property count). Our reader
    refuses it with an error; we only write version 6, as current AC tracks use, so nothing to
    change. A note for anyone reading old files.
- ksEditor itself (to open our KN5s and see whether it complains) needs Windows or Proton; not
  tried.
