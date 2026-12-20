# How a track is made

The build (`crates/gt-build`) runs the same steps for the app and the command line. It has two
halves: `plan()` finds the route and reads its heights, fast enough to run while you mark points;
`build()` makes the geometry and writes each format. Both report progress as events (a stage, a
line of text, an optional step count) and stop between steps when cancelled.

All geometry is in a local metric frame: east, north, up, in metres, with its origin near the middle
of the route (`gt_geo::frame`). Heights are taken relative to the start (`h_ref`), so the track
sits near zero.

## 1. Roads and the route

- **Roads**: every drivable OSM way around the waypoints, from Overpass (several public mirrors,
  with retries and backoff). Answers are checked before they're cached, so an error page is never
  kept as data.
- **Snapping**: each waypoint goes to the nearest point of the nearest road segment, not to the
  nearest node, splitting the segment there.
- **Carriageways**: where two roads are about as near (within 20 m), the one driven in the stage's
  direction wins; at a junction (within 5 m) the one best aligned with the travel; and a dual
  carriageway's other half is looked for up to 60 m away. One-way is only taken from motorways,
  trunks and their links (where it matters and is reliably mapped); if no route exists with it, the
  route is found again without it.
- **Routing**: the shortest drive through the waypoints in order, with small roads (service,
  track) costing more, so the route keeps to the road a driver would take.
- **Widths**: from the way's `width` tag, else `lanes`, else `narrow`, else a width by road class
  (7.5 m primary, 6.5 m secondary, 5.5 m residential...).
- **Surfaces**: from `surface` (asphalt and other sealed kinds; gravel; dirt, earth, sand...), with
  runs shorter than 50 m merged into their neighbours.

A route must be at least 400 m long, and its points can span at most 50 km.

## 2. Elevation

In Spain, the IGN's 5 m terrain model (MDT05) where it has data; elsewhere, and where MDT05 has
none, the Copernicus GLO-30 surface model (about 30 m). Both are read as tiles: MDT05 from the IGN's
WCS as ASCII grids, Copernicus as cloud-optimised GeoTIFFs read by HTTP range requests, so only the
blocks needed are downloaded.

## 3. The road's profile

`gt_mesh::Profile` resamples the route every metre and smooths it: the plan over about 4 m (so
OSM's corners become curves), the width over 20 m and the height over 15 m (so the road doesn't
follow every bump of the ground model). From it come headings, signed curvature and, for each
station, its surface. Everything else is built along this profile.

Bridges and tunnels (OSM's `bridge` and `tunnel` tags) are laid level: the road runs straight from
the ground 6 m before one end to the ground 6 m past the other, then is smoothed with the rest. A
terrain model has no bridge decks (the road would dip into the valley) and no tunnels (it would
climb over the hill).

## 4. Geometry

- **Road**: a crowned carriageway (2% cross-fall sealed, 4.5% unsealed) in 200 m pieces, and 3 m
  grass verges either side.
- **Lines**: painted lines as meshes of their own, 1.5 cm above the asphalt, seen and not solid.
  OSM's `lane_markings=no` leaves a road bare and `overtaking=no` makes its centre line solid. Where
  the tags say nothing: no lines under 4 m wide or on gravel and dirt, edge lines only under 5 m,
  and otherwise edge lines and a centre line, dashed (4 m every 12 m) on the straights and solid
  from 60 m before to 60 m after any bend tighter than 150 m radius, where a driver can't see far
  enough to overtake. An edge line breaks where a side road joins. Across each side road, just
  outside the stage's edge, a stop line (solid, 0.4 m deep) where the map has a stop sign there and
  a give-way line (0.8 m dashes, 0.4 m gaps) elsewhere: only on sealed side roads wide enough for
  paint, of a class that gives way (trunk down to residential, not tracks or service roads), over
  the lane coming up to the stage, or the whole road when it is narrower than 5 m.
- **Terrain**: a 4 m grid out to `reach` metres either side. Under the road and a few metres past
  the verge it is held just below the road, then eases into the elevation model over 40 m, which
  makes cuttings and embankments. The terrain is continuous under the road, so there's nowhere to
  fall through. Under a bridge the valley is left as the model has it; ground that would rise into
  the deck is still held down. Over a tunnel, where the hill stands at least 7 m over the road, the
  ground is left as it is; nearer the mouths the road runs in a cutting, and the ground cells that
  would slope across the tube's opening are left out.
- **Footways**: where OSM maps a `sidewalk` (or `sidewalk:left`, `:right`, `:both`; `separate`
  counts, the footway is still beside the road), a raised kerb 12 cm high at the carriageway's edge
  and a 1.8 m footway on it, concrete and solid, on the side the tags say (turned to the stage's
  direction when it drives the way against its drawing). They stop at junctions and on bridges;
  stretches under 15 m are left out. OSM's `kerb` nodes mark crossings and aren't used.
- **Tunnels**: through the stretches under at least 7 m of hill (closer than 15 m joined, under
  10 m left as cuttings), a concrete tube with walls 0.75 m outside the carriageway, 4.5 m high,
  and a crown 5.6 m over the middle, seen from inside and solid. At each mouth, 5 m out, a portal:
  a facade round the opening, 12 m wider than the road either side and 2 m over the crown, down
  to the ground, and a 14 m block behind it that covers where the ground cells were left out.
- **Bridges**: a concrete deck 1.2 m deep with a 0.9 m parapet each side, 1 m outside the
  carriageway (a footway instead of the verge), and square piers about every 30 m down to the valley
  floor where it is more than 2 m below the deck. Seen and solid; no guardrails on a bridge.
- **Aerial photo** (Spain): PNOA tiles at 0.5 m per pixel by default, draped on the terrain tiles.
- **Trees**: where ESA WorldCover maps tree cover, out to 120 m, about every 7 m, kept off the road
  and out of buildings. In Spain each is as tall as the canopy (surface model minus terrain model);
  elsewhere 12 m. Two crossed sprites each; trees within 20 m of the road get an invisible solid
  trunk.
- **Buildings**: out to 150 m, from the Catastro in Spain (each part with its own floor count) or
  from OSM elsewhere (`building:levels`, `height`, or a default by kind); 3 m a floor, standing on
  the terrain, flat roofs; anything touching the road or its verges is left out.
- **Barriers**: guardrails 0.6 m outside the carriageway wherever the natural ground 8 m beyond the
  edge is more than 2.5 m below the road (runs of at least 24 m, gaps under 16 m filled, clear of
  the gates); walls, retaining walls, fences, hedges and road barriers from OSM, cut back from the
  road and its verges, all solid: dry-stone walls 1.2 m high, fences 1.4 m (posts and wire; wooden
  when `fence_type` is wood, split rail, picket, pole, panel or railing, or `material=wood`, then
  1.2 m), hedges 1.5 m high and 0.8 m thick.
- **Roadside dressing** (props for a game with models of its own, and for AC our own meshes of
  the posts, rocks and shrubs: a 10 cm white post with a black band and a reflector, a lumpy
  18-face rock, two crossed sprites of a bush; none solid):
  - marker posts 1 m outside each edge, every 50 m, every 25 m in bends under 300 m radius and
    every 12.5 m under 120 m (the mean radius over 30 m, so OSM's corner at a junction's node
    doesn't count as a bend); none on bridges, along guardrails or within 12 m of a junction;
  - a convex mirror across the stage from each junction where the stage turns on a radius under
    60 m on average from 30 m before to 30 m after it, on the verge's outer half, facing the side
    road's mouth;
  - street lamps every 30 m on the right wherever buildings stand within 25 m of the centreline
    for 60 m or more, on the footway near its back where there is one;
  - rocks and shrubs beyond the verge, from 1.5 m to 28 m past it, a slot every 6 m a side filled
    about one time in three (the same every time): mostly rocks on ground steeper than 28°, mostly
    shrubs elsewhere, small rocks only within 6 m of the verge, none on side roads, by buildings or
    trunks, or at sea level.
- **Side roads**: every OSM road with a node on the stage's centreline is followed away from it
  (driveways and car parks left out), and its first 40 m built, from just inside the stage's edge:
  level with the stage across the verge, then easing over 15 m onto the ground. Junctions within
  30 m of either end are left out. Trees and buildings keep off side roads, and guardrails stop
  short of their junctions.
- **Signs**: stop, give-way and milestone nodes from OSM within the building reach. A stop or
  give-way within 4 m of a side road stands on that side road's right for drivers coming up to the
  stage, 0.8 m off its edge, facing them; one on no side road is left out (the stage is closed).
  A milestone stands beyond the verge on the side it is mapped, facing along the stage, with its
  whole kilometre on both faces. The faces are their real shapes in the geometry, coloured from an
  atlas our code draws (letters and digits from a small pixel font).
- **Direction signs**: every side road that is a real road (primary to unclassified, not tracks,
  streets or lanes) is named by its OSM `destination` (the first, if several), else by the place
  it heads for: of OSM's cities, towns, villages and hamlets within 40° of its heading, between
  300 m and 15 km away (4 km for a hamlet), the nearest, a town counting 2.5 times nearer than its
  distance and a city 4 times. For each way of driving the stage, an arrow-shaped white plate with
  the name in capitals stands 25 m before the junction on the drivers' right beyond the verge,
  facing them, pointing the way the road leaves. The atlas holds up to 16 plates. Without place
  names (Overpass down), only tagged destinations are signed.
- **Bend warnings**: for each way of driving it, every bend of grade 1 or 2 in the pace notes
  (radius under 25 m) gets a warning triangle with its bend's arrow, 90 m before it on the
  drivers' right beyond the verge, facing them. Only within the timed stage, clear of side roads,
  and at least 150 m after the previous warning, so a run of hairpins gets one.
- **Far ground**: `far_###` tiles about 1 km across from `reach - 40 m` out to 3 km, a 32 m grid
  straight from the DEM (Copernicus out there), 1 m below it so the modelled ground hides it where
  they overlap; photos at 4 m a pixel. Seen only: `FAR_` in AC (no leading digit), no surface in
  EVO, no shadows.
- **Banks**: on photo-draped tiles, the road's own banks (within its held band and ramp) steeper
  than 35°, and natural slopes steeper than 60°, are split off into a mesh of their own without
  the photo (seen from above, a few pixels would be stretched down the whole bank; on the road's
  banks the photo also shows the slope before the road cut it); they take the ground's own
  texture, bare earth in EVO. Mountainsides of 35 to 60° keep their photo, a little stretched.
- **End walls**: invisible walls close the road at both ends.

Besides meshes, the track carries **props**: guardrail and wall sections of about 4 m and every
tree, with position, heading and size, for games that place models of their own (EVO does).

## 5. Layouts

One layout per direction asked for (forward, reverse or both), on the same geometry:

- **Gates**: the start gate 50 m into the road; the finish gate before a run-off of 15% of the
  length (50 to 250 m).
- **Grid**: up to 5 spots behind the start gate; a hot-lap start before it.
- **AI line**: by default a minimum-curvature racing line kept 1 m from each edge, with a speed
  profile from the grip limit for each bend and acceleration and braking passes that allow for the
  grade; or the centreline (`--ai-line centre`).
- **Cameras**: replay cameras every ~220 m, beside the road on the outside of bends, 3.5 m up, aimed
  back at oncoming cars, moved along when a building or tree is in the way.
- **Pace notes**: each bend graded 1 to 6 from the AI line's radius (under 15, 25, 40, 60, 90 and
  140 m), with its side, length and the gap to the next; only those between the gates count. The app
  shows them as the roadbook.

## 6. Writing

The finished neutral track (`gt_track::Track`) goes to each exporter asked for: Assetto Corsa
([page](assetto-corsa.md)), Assetto Corsa EVO ([page](evo.md)) and the neutral glTF + JSON
(`<id>.glb`, which opens in Blender, and `<id>.track.json` with the layouts, AI line and
centreline).
