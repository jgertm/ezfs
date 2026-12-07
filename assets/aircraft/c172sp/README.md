# Cessna 172S Skyhawk SP

The model represents the 180 hp, 2,550 lb Skyhawk SP with conventional instruments.
Select the aircraft from the pause menu or use `aircraft=c172sp` in the address.

| Task | Command |
|---|---|
| Build the model and previews | `bazelisk build //assets/aircraft/c172sp:all` |
| Run the aircraft checks | `bazelisk test //assets/aircraft/c172sp:all` |
| Print the handbook comparison | `bazelisk run //assets/aircraft/c172sp:flight_fit -- --report` |

## Geometry and sources

The model uses the Cessna 172S Information Manual, the maintenance manual, and EASA type certificate IM.A.051.
The [source register](reference/documents.toml) identifies the documents. The [airframe data](airframe.toml) gives the dimensions and their sources.

Published dimensions set the overall length, span, gear track, wheelbase, propeller diameter, and control travels.
The three-view gives widths and heights. Published stations constrain longitudinal positions.
The outlines, flap and aileron chords, gear positions, and strut positions have approximately two inches of uncertainty.

## Speeds for the pilot

The [speed tables](reference/speeds.toml) preserve the handbook units, weights, and flap settings.
Use the handbook airspeed calibration for comparisons with the simulator.
The model can require a higher lift-off speed than the handbook at maximum mass. Tail clearance limits its ground pitch.

## Performance and handling

The [handbook checks](handbook.rs) give each test condition, reference, and tolerance.
The model can overestimate the take-off roll at 8,000 ft and underestimate landing distance over a 50 ft obstacle at higher airports.
The power-off glide is too flat. Best glide occurs too fast. The propeller can stop with the throttle closed.
At high altitude on a cold day, the model can underestimate engine speed and power.

The tail has excessive pitch and yaw stiffness. The elevator has excessive authority. The fin supplies too little side force.
The [handling tests](handling_test.rs) identify the independent flight data and hold the discrepancies to their limits.
The control model estimates several hinge coefficients, linkage ratios, and tail incidence.
The [rigging program](rigging.rs) defines the reference condition for trim.

See the [shared aircraft format](../README.md) for units, axes, articulation, and loading.
See the [flight model limits](../../../sim/README.md) for engine, gear, and control assumptions.
