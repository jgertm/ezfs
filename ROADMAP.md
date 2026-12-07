# Simulator development plan

The visual target is a recognizable place from the ground, on approach, and at cruise altitude.
Evaluate the same route by day and at night. Use the actual simulator camera and renderer.
Record frame time, memory, and download cost on the target device.

## World and image

| Area | Objective | Acceptance evidence |
|---|---|---|
| Light and sky | Use measured sunlight, atmospheric scattering, exposure, and surface reflectance. | Compare clear sky, haze, dawn, dusk, and night with independent references. |
| Terrain | Preserve relief, shores, land cover, and regional colour at each useful scale. | Compare the coast, slopes, settlements, and fields from several heights. |
| Water | Represent wind, water type, shallow areas, and reflections. | Check ocean, bay, and inland water from the air and near the shore. |
| Vegetation | Use surveyed trunks and canopy where available. Use documented regional estimates elsewhere. | Check crown shape, ground contact, density, and level-of-detail transitions on a repeatable route. |
| Built areas | Combine mapped footprints, surveyed heights, architectural details, roads, and lights. | Identify each site on approach without a label. Check close views against source images. |
| Weather | Connect cloud structure, light, visibility, and aircraft response. | Compare instruments and the view in the same conditions. |
| Aircraft | Match exterior shape, moving parts, cockpit geometry, and instrument behaviour. | Compare each aircraft with its handbook and drawings. |
| Image stability | Control flicker, aliasing, and visible detail changes during motion. | Use clips and frame sequences with fixed input. |
| World coverage | Support regional sources, datums, styles, and data budgets. | Test more than one region with independent reference data. |

## Add a place

1. Identify the features a pilot uses to recognize the place.
2. Select source data with suitable accuracy and distribution terms.
3. Record the coordinate frame and vertical datum.
4. Add reusable generators for each feature type.
5. Put regional style parameters beside the regional data.
6. Give each local correction a source and a reason.
7. Check the generated geometry against measurements.
8. Inspect a repeatable flight through the place.
9. Record remaining limits in the appropriate reference.

Prefer measured positions, then measured coverage, then documented estimates.
Keep those levels distinct in vegetation and building data.
Place fine detail near the aircraft. Use coarser geometry at a distance.
Measure the memory and transfer cost of both representations.

## Flight and controls

Validate flight dynamics against handbook tables and independent flight measurements.
Use the source conditions for mass, balance, atmosphere, power, and aircraft configuration.
Document the range of validity for each aircraft and flight regime.

Support different gamepads, mice, keyboards, and touch devices.
Check force, trim, camera motion, and menu access during a complete flight.
For virtual reality, evaluate head motion, stereo geometry, frame time, and cockpit scale on actual hardware.

Data access, distribution terms, survey coverage, and target hardware limit achievable detail.
Use the [World limits](README.md#what-is-still-simplified) for the current model.
