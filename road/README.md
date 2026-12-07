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
| Lighting | The build uses one jurisdiction per extract. Paint has no retroreflection. Vehicles have no headlights. |
| Bridges | Regional spans use design rules where surveys give no dimensions. Individual landmark models supply detail for selected bridges. |

See the [tile format](src/tile.rs) and the [road rules](src/rules.rs).
