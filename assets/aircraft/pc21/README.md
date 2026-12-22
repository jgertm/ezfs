# Pilatus PC-21

The model represents the tandem-seat trainer with its PT6A-68B engine and five-blade constant-speed propeller.
It has retractable tricycle gear, roll spoilers, and a ventral airbrake. The model uses a clean configuration and generic livery.
Select the aircraft from the pause menu or use `aircraft=pc21` in the address.

| Task | Command |
|---|---|
| Build the aircraft | `bazelisk build //assets/aircraft/pc21:all` |
| Draw the standard views | `bazelisk build --config=rbe //assets/aircraft/pc21:pc21_comparison` |
| Inspect surface travel and extended gear | `bazelisk build //assets/aircraft/pc21:pc21_preview_deflected //assets/aircraft/pc21:pc21_preview_extended` |
| Compare published performance | `bazelisk run //assets/aircraft/pc21:flight_fit -- --report` |
| Run the checks | `bazelisk test //assets/aircraft/pc21:all` |

## Sources and coordinates

The [source register](reference/documents.toml) identifies the type certificates, engine data, manufacturer's drawings, and published performance figures.
The airframe uses millimetres and kilograms. Fuselage station zero is 3,000 mm ahead of the firewall.
Add 3,000 mm to a drawing station measured from frame 10. Waterline zero is the drawing's fuselage reference plane.

The [airframe data](airframe.toml) identifies measured, published, and estimated values.
The drawing gives profiles, frame locations, thrust line, dihedral, and gear stance.
The public performance references do not include the complete flight manual or climb and cruise charts.

## Speeds for the pilot

The [limitations](reference/limitations.toml) and [performance data](reference/performance.toml) keep published values and conditions.
The [handbook checks](handbook.rs) specify comparisons and tolerances. Several sources give different take-off figures or omit the technique.
The fitted model can overestimate the ground roll and high-altitude climb rate. Its landing roll can be too short.

## Flight model limits

- The propeller tips can exceed their critical Mach number. Missing wave drag makes the propeller too efficient.
- The sections omit high-speed drag rise and shock effects. Published aircraft Mach limits exceed the validated subsonic range.
- The engine uses estimated ground idle and fine pitch. The model omits pilot-controlled beta, reverse, and automatic feather.
- A fitted airspeed schedule limits power. The model omits separate climb ratings, torque limits, turbine temperature limits, and gas-generator limits.
- Fuel use does not change the load or centre of gravity. Wheel load selects ground idle.
- The gear and doors use approximate drag during travel. The flap has a fixed chord and an estimated effectiveness.
- The model uses an estimated roll booster, tab gearing, and automatic yaw compensation. The actual control law is unavailable.
- The [rigging program](rigging.rs) sets the reference trim. The [flight data](flight.toml) identifies additional estimated parameters.

See the [aircraft format](../README.md) for common inputs and the [flight model limits](../../../sim/README.md) for shared assumptions.
