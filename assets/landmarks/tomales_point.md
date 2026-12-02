Tomales Point is the northern end of the Point Reyes peninsula, separating
Tomales Bay from the Pacific. Its recognizable aerial features are the
narrow grassy ridge, exposed coastal granite and isolated Bird Rock to the
west. The NPS map, USGS offshore geology publication and CDFW coastal response
site record are linked in `tomales_point.json` and delivered as landmark credits.
No source photographs are bundled.

The simulator already has the cape and offshore rock in its USGS 3DEP elevation
tiles, with OpenStreetMap defining water. The build reads those same level-13
samples rather than approximating a second peninsula. It adds a matte stone
surface to steep dry cells within four terrain samples of water, and a pale
upper surface on Bird Rock around CDFW's published location
(38.230129 N, 122.994193 W). Each quad uses the terrain renderer's southwest to
northeast diagonal. Vertices sit 0.25 m above the existing surface to avoid
coincident depth values; no terrain heights or water masks are modified.

The ridge retains its seasonal land colour. The material treatment is schematic:
it does not map individual granite outcrops, seabird guano or vegetation from
imagery. The terrain's approximately 10 m samples limit the detail of the rock
and cliffs; at distances where the terrain simplifies, small parts of this
surface treatment can be hidden by the coarser terrain. The single 2,828-triangle
mesh avoids a second, differently simplified coastal silhouette.

`//assets/landmarks:tomales_point_test` checks the actual delivered mesh against
the built terrain, dry land, geographic bounds, island/mainland coverage and the
water gap. `//gallery:tomales-point` renders the offshore approach with Bird Rock
and the cape in context.
