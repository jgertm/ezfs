# Moving map

The pause menu and the left display of the PC-21 show a moving map (`draw` in [lib.rs](src/lib.rs)).
The map is a pure function: a view, the map data, and a style go in, and a display list comes out.
The page draws the display list with the [user interface frame](../render/src/ui.rs). [map.rs](../app/src/map.rs) collects the data and the ground.

## Styles

A style is plain data ([style.rs](src/style.rs)). It gives the colours, the layers, what is up, the place of the aircraft, the range marks, and the names.
`Style::MENU` is the map of the pause menu. `Style::PC21` is the map of the [PC-21](../app/src/instruments.md#pc-21).

To give a different aircraft a map:

1. Add a style.
2. Give the rectangle of the display in `Panel::map` and the style in `cockpit_map::style`.
3. Call the `map` argument of `instruments::draw` from the panel, and draw the figures of its `Page`.

## Cockpit display

[cockpit_map.rs](../app/src/cockpit_map.rs) keeps the ground, the roads, the airspace, and the runways as a sheet with north up.
The sheet has square blocks (`Style::sheet`). A block is made one time, and again when more scenery comes.
Each frame turns and moves the sheet on the GPU. The rose, the route, and the names are drawn each frame (`Style::over`).
A display that is not in the picture does no work.

## What the map of the pause menu shows

The map has the symbology of an FAA VFR chart, adapted to the dark menu panels.

| Item | How the map shows it | Source |
|---|---|---|
| Ground | Four bands of height with hillshade. A thin line shows each band edge. | Terrain tiles, EGM2008 for mean sea level |
| Water | One tone. A blue line shows the shore. Water narrower than approximately 300 m is not shown. | Water in the terrain tiles |
| Built-up land | A yellow tone with a smooth, definite edge. Small areas are not shown. | Night lights in the road tiles |
| Roads | Motorways and trunk roads. Ticks show the ends of a bridge longer than 500 m. | Road tiles and bridge ways (OpenStreetMap) |
| Airspace | Class B and D in blue, class C in magenta, with the ceiling and floor | FAA class airspace (NASR) |
| Airports | The chart symbols of the FAA Chart Users' Guide, with the ICAO code | FAA airports (NASR) |
| Checkpoints | A flag and the name, in a quieter magenta than airspace | [checkpoints.json](checkpoints.json), read from the FAA San Francisco TAC |
| Towns | A dot and the name. A wider range shows only the larger towns. | Places in the northern California OpenStreetMap extract |

The aircraft is a gold symbol below the centre. A dashed range ring and its distance in NM go around it. A mark shows north.

A view can have a different place in its middle (`View::at`) and a width from 1 NM to 80 NM ([moved.rs](src/moved.rs)).
The place under the pointer or between two fingers stays there when the map zooms.

## Airport symbols

The symbols agree with the FAA Chart Users' Guide, effective 9 July 2026, VFR Terms and Symbols, Airports.

1. A field with a hard runway of 1,500 ft to 8,069 ft is a filled disc. The runways are cut out of the disc in their true directions.
2. A field with a runway longer than 8,069 ft shows its runways as outlines, to scale.
   A map that is close enough shows the runways of each field to scale, with their numbers.
3. A field with no hard runway is an open circle.
4. A heliport has an H in the circle. A private field has an R. A seaplane base has an anchor.
5. Four ticks around the symbol show fuel. A star on top shows a rotating beacon.
6. The symbol is blue at a field with a control tower and magenta at other fields.

## Labels

In the pause menu, each label goes beside its item, in the first free position (`place::Placer`).
The order sets the priority: airports, checkpoints, towns, then airspace limits.
A label does not touch another label, a symbol, the aircraft, or the north mark.
An item that has no free position for its label is not shown.

On a map that turns in flight, a name stays right of its symbol (`Names::Steady`).
A name that can touch a more important name at some heading is not shown at any heading. Thus a turn does not add or remove names.
A name fades near a figure of the rose, the aircraft, or a box of the display.

## Checkpoints

[checkpoints.json](checkpoints.json) has the named VFR checkpoints, read from the chart raster.
It gives the chart edition and the position of the foot of each flag, in NAD 83.
A checkpoint with a VFR waypoint ident uses the position of that waypoint in NASR.
The build stops when such a flag is more than 1 km from its waypoint (`NEAR` in [main.rs](tool/main.rs)).
The map does not show VFR waypoints that have no name.

## Bridges

The road tiles do not contain bridge ways, because the bridge models draw the bridges.
The chart tool reads the motorway and trunk bridge ways from OpenStreetMap and adds them to the chart roads.
`BRIDGES` in [main.rs](tool/main.rs) lists the bridges that must cross the bay.
The build stops if a listed bridge is missing.
The build also stops if a bridge end is more than 60 m from a road (`JOINED`).

## Chart tiles

The chart tiles are on level 9 of the terrain quadtree. [tile.rs](src/tile.rs) gives the file format.
`//assets/chart` makes the tiles with [the tool](tool/main.rs). The page loads the tiles within 40 km of the aircraft, and within 160 km for a cockpit display with a long range.
Beyond them, the airports come from the airport index.

## Glossary

| Term | Meaning |
|---|---|
| Checkpoint | A named landmark on a VFR chart, shown by a flag |
| Display list | The lines, filled shapes, and labels that make one map |
| Rose | The compass ring around the aircraft. Its radius is the range. |
| Sheet | The part of a cockpit map that lies on the ground, with north up |
| Style | The data that tells `draw` how a map looks |
| NASR | The FAA National Airspace System Resources data |
| TAC | Terminal Area Chart, a VFR chart at 1:250,000 |
| VFR waypoint | A NASR fix for VFR use, with an ident that starts with VP |
