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
Two flight tests give the power schedule and the speeds a pilot uses: Flight International (2008) and Skies (2019).
The public references do not include the flight manual or charts of climb and cruise.

## Geometry checks

Pilatus tool drawing 5061021030 gives the outlines, the frame sections, the aerofoil sections, and the gear.
The table gives the root mean square distance between the model and the drawing, in millimetres.

| Part | Side | Plan | Front |
|---|---:|---:|---:|
| Fuselage and canopy | 8 | 9 | 15 |
| Wing | 19 | 7 | 9 |
| Tailplane | 4 | 10 | 14 |
| Fin | 13 | 8 | 10 |
| Spinner | 12 | 12 | – |
| Exhaust stacks | 29 | 27 | 29 |

- The skin of the fuselage is a curve fit to the drawing. It does not follow the scatter of the trace, which shows as waves. The fit is 1 to 8 mm from the frame sections.
- The canopy is a different surface that starts at the sill. The fuselage continues below it.
- The fillet of the wing root follows its two edges on the drawing. It is tangent to the fuselage and to the wing.
- The two exhaust stacks on the drawing are different. The model uses their mean on each side.
- The cowl on the drawing turns with the thrust line. The model omits that turn, which moves the cowl by up to 17 mm.
- The published track is 2,740 mm, but the drawing shows 2,680 mm. The model uses the published value.
- The published wheel base, 2,410 mm, applies with the struts extended. Under load, the trailing arms move the main wheels aft by about 100 mm.
- The drawing gives one angle for the propeller blade, 39 degrees. The model uses the twist of a constant pitch at that angle.
- The nose wheel of the model does not turn with the pedals.

## Flight checks

The [limitations](reference/limitations.toml) and [performance data](reference/performance.toml) keep published values and conditions.
The [handbook checks](handbook.rs) specify comparisons and tolerances. Several sources give different take-off figures or omit the technique.

| Check | Published | Simulated | Tolerance |
|---|---:|---:|---:|
| Stall speed, flaps and gear up | 92.0 KCAS | 89.7 | 4.6 |
| Stall speed, landing flap and gear down | 81.0 KCAS | 83.0 | 4.0 |
| Best rate of climb, sea level | 4,091 ft/min | 4,391 | 409 |
| Best rate of climb, 10000 ft | 3,325 ft/min | 3,617 | 332 |
| Best rate of climb, 20000 ft | 2,125 ft/min | 2,234 | 212 |
| Time to climb to 10000 ft | 155 s | 155 | 23 |
| Time to climb to 20000 ft | 380 s | 383 | 57 |
| Maximum level speed, 0 ft | 323 KTAS | 319 | 13 |
| Maximum level speed, 10000 ft | 337 KTAS | 335 | 13 |
| Maximum level speed, 20000 ft | 331 KTAS | 331 | 13 |
| Sustained load factor, 0 ft | 3.40 g | 3.59 | 0.34 |
| Sustained load factor, 10000 ft | 2.70 g | 2.86 | 0.27 |
| Sustained load factor, 20000 ft | 1.90 g | 2.07 | 0.19 |
| Steady roll rate, 250 KEAS, 10000 ft | 200 °/s | 192 | 20 |
| Take-off over 50 ft, sea level | 798 m | 766 | 120 |
| Take-off ground roll, sea level | 490 m | 575 | 98 |
| Time from brake release to rotation, sea level | 13 s | 13 | 2 |
| Landing over 50 ft, sea level | 1,031 m | 1,007 | 155 |
| Landing ground roll, sea level | 600 m | 530 | 120 |

The climb checks use the climb rating of the type certificate, 1,425 shp. The brochure gives only "maximum power available".
The time to rotation is not in the fit. It checks the thrust and the drag of the ground roll independently.
Four fits from different start values agree. Their sums of squares are 2.1 to 2.4, in squared tolerances. The file has the one that keeps the largest margins.
The fit takes the flap and aileron effectiveness to their upper limits and the brake friction to its lower limit. The [flight data](flight.toml) gives the reasons.

For entries from 1.2 to 1.45 times the stall speed, the stall speed changes by 0.5 knots clean and by 1.6 knots with landing flap.
At 2,450 kg, the stall speeds agree with the square root of the weight ratio to 2 knots.
The neutral point with fixed controls is near 55 percent of the mean aerodynamic chord. The aft limit is 28 percent.
On the take-off roll at full power, the rudder needs approximately 100 N at the pedals. The elevator trim holds all speeds from 1.4 times the stall speed.

## Flight model limits

- The pitch trim moves slower above 220 knots, as the dynamic pressure increases. The speed limit is an estimate.
- The fin meets half of the slipstream rotation. This agrees with one pilot's report of the take-off, not with a measurement.
- The take-off trims are computed for the least pilot force with flaps 20. The settings of the real aircraft are not published. When the flaps are up, trim the ailerons again.
- The propeller tips can exceed their critical Mach number. Without wave drag, a constant blade drag replaces it.
- The sections omit high-speed drag rise and shock effects. Published aircraft Mach limits exceed the validated subsonic range.
- The engine uses estimated ground idle and fine pitch. The model omits pilot-controlled beta, reverse, and automatic feather.
- The published airspeed schedule limits power. The lever does not have a climb rating. The model omits torque, temperature, and gas-generator limits.
- Wheel load selects ground idle.
- The gear and doors use approximate drag during travel. The flap has a fixed chord and an estimated effectiveness.
- The model uses an estimated roll booster and tab gearing. The stick force is 5.1 to 7.3 lbf per g. A test pilot estimated 10 lbf per g.
- The yaw compensation uses torque and airspeed. That of the aircraft also uses angle of attack and load factor.
- With the flaps up, the elevator trim does not hold speeds below approximately 120 knots. The tailplane angle and the tab travel are published values.
- With the flaps at 34 degrees, the elevator trim does not hold speeds above approximately 140 knots in level flight. The flap limit is 180 knots.
- A spring of the flight model moves straight up. The main wheels of the aircraft also move aft.
- The [rigging program](rigging.rs) sets the reference trim. The [flight data](flight.toml) identifies additional estimated parameters.

See the [aircraft format](../README.md) for common inputs and the [flight model limits](../../../sim/README.md) for shared assumptions.
