# Coordinates and heights

The simulator uses Earth-centred, Earth-fixed coordinates (ECEF). Positions use ITRF2014 at epoch 2010.0.
Heights use the WGS 84 ellipsoid. Altitude above mean sea level uses the EGM2008 geoid.

| Input | Build conversion |
|---|---|
| USGS 3DEP position | Transform NAD 83(2011) to ITRF2014. |
| USGS 3DEP elevation | Add the GEOID18 separation to the NAVD 88 elevation before the frame transformation. |
| NOAA lidar | Reverse the UTM projection. Apply the height and frame conversions for the survey datum. |
| ETOPO relief | Add the EGM2008 separation to the source height. |
| OpenStreetMap position | Use the WGS 84 coordinates. The source has no coordinate epoch. |
| National Bridge Inventory position | Use the position to identify the bridge. Use survey data to place the model. |

The [frame transformations](src/frames.rs) and [projections](src/projection.rs) give the methods and reference values.
At Pacific coast airports, the difference between NAVD 88 and EGM2008 can affect the indicated field elevation.
