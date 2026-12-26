# Ground covers

People cover the ground of a town with gardens, asphalt, and concrete. This directory puts these covers on the terrain tiles.
The renderer draws each cover over the [colour of the land](../land/src/lib.rs).

## The scale

A terrain tile holds one number for each sample, `terrain::Tile::ground`. The number is a position on a scale.

| Position | Cover |
|---|---|
| 0 | The land without a cover, in the colour of the month |
| 1/3 | Garden |
| 2/3 | Asphalt |
| 1 | Concrete |

A mixture of covers has the position with the nearest colour. `ramp.rs` contains the colours and their sources.
A sample with water has no cover. The renderer keeps the water and the cover in one channel of the tile surface.
Thus the covers use no texture, no texture read, and no GPU memory of their own.

## The build

`drawn_terrain` copies a set of terrain tiles and adds the covers. The page draws the copy.
Buildings, roads, and landmarks use the original set. A change to a cover does not build them again.

1. `paint map` reads the areas and the roads from OpenStreetMap.
2. `paint paint` finds the cover at each sample of a block.
3. It calculates each coarser level from the finer level.

These rules give the cover at a location:

- The smallest map area at the location gives the cover, such as a car park, a lawn, or a natural area.
- An area of homes, shops, or works gets the mixture for that land use.
- Without a map area, the building footprints near the location show the land use and the building density.
- Streets are asphalt. Their footpaths are concrete.
- An apron, a taxiway and a taxilane are asphalt, or concrete if the map says so. An unpaved one has no cover.
- The [`noise`](../noise/README.md) stream `GROUND_COVER` makes one cover of the mixture stronger in each sample.

Two tile levels above the finest level, half of the roof colour is in the cover. All of it is in the coarser levels.
Thus a distant town keeps its colour where the renderer does not draw its buildings.

## Regions

[`styles.json`](../assets/ground/styles.json) gives the mixture for each land use in each region. It names the sources.
To add a region, put it before the last region and give its `area`.

## Limits

- The samples are approximately 10 m apart. A narrow footpath or a small garden is not visible as an object.
- The covers do not change with the season. The land without a cover does.
- One mixture applies to all regions, because `styles.json` has one region. Its sources are surveys of Sacramento and Houston.
- Only regional terrain has covers. The world terrain has samples 600 m apart and has none.
- Where OpenStreetMap has no land use and no buildings are known, a town has no cover.
- The fine ground pattern lies on the plane of the starting airport. It stretches with distance: 1.3 times at 4,000 km.
