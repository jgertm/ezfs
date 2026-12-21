# Road and railway limits

Roads follow OpenStreetMap lines and the terrain surface.
A road on a hillside has the slope of the hillside. The flight model has no road vehicles or road collision surface.

| Feature | Limit |
|---|---|
| Width | Most widths come from road class and lane count. Parallel carriageways can overlap. |
| Markings | Class rules set paint and lane widths. They omit turn lanes, tapers, crossings, arrows, raised markers, and kerbs. |
| Junctions | Roads keep their width. A divided road uses the terrain between its mapped lines. Road areas and raceways are absent. |
| Position | Source errors can put a road in water. The renderer clips it at the shore. |
| Distance | Minor roads disappear at coarse detail levels. Near the horizon, an area fraction represents each road. |
| Railways | One mapped way gives one ballasted track. The model omits sleepers, points, street trams, and cable cars. |
| Lighting | The build uses one jurisdiction per extract. Paint has no retroreflection. |
| Traffic | Vehicles are flat shapes on the road surface. They have no height, except for their shadows. Bridge decks and tunnels show no vehicles. |
| Traffic flow | A vehicle keeps its lane and its speed. Vehicles do not stop at junctions or signals. The model has no queues or groups of vehicles. |
| Traffic data | Each volume is the United States mean for its road class in urban or rural land, not a local count. The hour profile is the weekday profile of one state. Only motorways, trunk roads, primary roads, and their ramps have vehicles. |
| Traffic volume | Ramps and links use the volume of a principal arterial. A road is urban when built-up land is within 805 m. Vehicles can appear or disappear where a volume changes. A route that widens, as at a toll plaza, shares its volume among its lanes. A route that narrows keeps the volume of one lane in each lane. The ways of a bundle share the vehicles that arrive at it ([flow](../paver/src/flow.rs)). A way of a bundle carries no more than its own volume, so a bundle of narrow ways can lose vehicles. An exit keeps its own volume, so more vehicles can leave a junction than arrive. |
| Traffic lamps | A lamp is a point. Its light in one pixel is at most four times the exposure, so that red lamps stay red. A pixel longer than four slots shows the mean light of the lanes, not points. That mean gives each lamp the light of its point. Near the horizon, a lamp aims along its road, so a road seen across shows few lamps (`traffic::lamp_table`). |
| Traffic distance | A pixel that is longer than a slot shows lamps, not bodies. At night in the far field, the vehicles of each cell light one straight strip along their roads. A cell with many roads lights a strip as wide as their spread. The strip spreads its lamps evenly, so a dense part of a cell gives light to the remainder. The lamps take the cell's directions as an even arc, in steps of about 2.5 degrees. |
| Bridges | Regional spans use design rules where surveys give no dimensions. Individual landmark models supply detail for selected bridges. |

See the [tile format](src/tile.rs), the [road rules](src/rules.rs), and the [traffic rule](src/traffic.rs).

## Glossary

| Term | Meaning |
|---|---|
| Bundle | The parallel ways between a split of a carriageway and the next node where two of them join again within 4 km, as at a toll plaza. |
| Hour share | The part of the vehicles of one day that use a road in one hour, by local mean solar time. |
| Odometer | The distance that vehicles of one speed class move in simulation time, from a fixed epoch. |
| Route | A road that the build follows through its junctions. Each point of a route has a distance along it. |
| Slot | An 8 m part of a lane that moves with the traffic. It holds one vehicle or none. |
| Super-slot | A group of slots that one pixel shows as one light. |
| Volume | The number of vehicles that use one lane in one day. |
