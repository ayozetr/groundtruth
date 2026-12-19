# What a track has

Everything a Groundtruth track carries today, wherever the data allows. How each part is made is in
[How a track is made](pipeline.md).

- The road as OSM maps it, smoothed into a real alignment, with its width from the OSM tags.
- Painted lines where the road would have them: edge lines, and a centre line that is solid through
  blind bends and where OSM bans overtaking, dashed elsewhere; none on narrow lanes or unsealed
  roads, and broken where a side road joins. Stop and give-way lines across the side roads.
- Its surface from OSM: asphalt, gravel or dirt, each with its own grip, sound, texture and camber.
  On unsealed roads the AI is told to slow down, and the track is tagged `gravel` (and `rally` when
  more than half is unsealed).
- Footways with raised kerbs through villages, where OSM maps them.
- Bridges from OSM: the road crosses level on a concrete deck with parapets and piers, over the
  valley as it is. Tunnels laid level through the hill, in a concrete tube with a portal at each
  mouth, the hill left as it is over them.
- Grass verges, and the ground out to 250 m either side shaped from the DEM, with cuttings and
  embankments where the road meets it. In Spain, France and Portugal the ground carries the real
  aerial photo (PNOA, BD ORTHO, DGT; 0.5 m per pixel by default), and in Spain and France it is
  shaped from a 5 m terrain model; elsewhere a generic ground texture on the 30 m model.
- Trees where ESA WorldCover maps forest, out to 120 m from the road: crossed sprites of a pine
  drawn by our own code, as tall as the canopy measured in Spain and France (surface model minus
  terrain model), 12 m elsewhere; culled beyond 1.2 km. Trees within 20 m of the road have an invisible
  solid trunk.
- Buildings out to 150 m: in Spain from the Catastro, each part raised to its own floor count;
  elsewhere from OSM (`building:levels` or `height` where mapped, else a default by kind). 3 m a
  floor, standing on the terrain, a window-bay facade in one of three colours (whitewash, cream,
  ochre), flat roof, solid walls. Buildings touching the road or its verges are left out.
- Guardrails where the ground drops more than 2.5 m beside the road (a galvanised rail on posts,
  solid), and walls, fences, hedges and road barriers from OpenStreetMap out to 150 m (dry-stone
  walls, wire or wooden fences and clipped hedges, cut back from the road and its verges).
- The first 40 m of every road meeting the stage, so a junction looks like one: level with the
  stage across its verge, then down onto the ground; drivable, but off the track. Trees and
  buildings keep off them, and guardrails leave the junctions clear.
- The ground beyond the modelled strip out to 3 km, from the elevation model on a 32 m grid with
  aerial photos at 4 m a pixel: seen, not solid, casting no shadows, so the sky doesn't show past
  the edge and the sea shows beside a coast road.
- Road signs from OSM: stops and give-ways on the side roads where they are mapped, on the right
  of drivers coming up to the stage and facing them; milestones beside the stage with their
  kilometre on both faces. Drawn by our own code in AC; the game's own stop and give-way signs in
  EVO.
- Direction signs before the junctions, for each way of driving: the side road's destination
  from OSM, or the town or village it heads for, on an arrow pointing the way it leaves.
- Bend warnings: a warning triangle 90 m before every hairpin and very tight bend, each way the
  stage is driven, from the road's own shape (no map data needed).
- TV replay cameras every ~220 m: beside the road on the outside of the bends, 3.5 m up, aimed
  back at the oncoming cars, kept out of buildings and trees.
- Textures in DXT1 (AC); in EVO, the game's own materials and models (see [Assetto Corsa EVO](evo.md)).
- In EVO, the roadside dressed with the game's own models: marker posts, a convex mirror at blind
  junctions, street lamps through villages, and rocks and shrubs of the region beyond the verge.
  In AC, the same marker posts, rocks and shrubs drawn by our own code.
- A start grid (up to 5 cars), timing gates, a hot-lap start, invisible walls at both ends.
- An AI racing line (minimum curvature, 1 m clear of each edge) with a speed profile, and pace
  hints that stop the AI after the finish.
- `map.png`, the UI images and `ui_track.json` for the game and Content Manager.

- One direction or both, each a layout of its own with its grid, gates, AI line and cameras, and a
  roadbook of graded bends (in the app).
- In EVO, each direction as an A-to-B event, a time attack, a hot lap, a race and a hot stint,
  with the game's own guardrails, stone walls, start and finish arches and trees of the region (palms, pines, cypresses, broadleaves or spruces by place and height), and the game's
  own ground detail over the aerial photos.

What's next is in the [roadmap](../../ROADMAP.md).
