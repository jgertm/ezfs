# Vought F4U-1D Corsair

Press L to open the aircraft menu. Select **Vought F4U-1D Corsair**.
Use `?aircraft=f4u` for a direct start. The tailwheel gives the cockpit a high nose angle on the ground.

## Reference aircraft

The [Massey Air Museum](https://www.masseyaero.org/projects/corsair/) gives the span, empty weight, fuel capacity, engine rating and propeller diameter.
The [Navy data sheet](https://www.wwiiaircraftperformance.org/f4u/f4u-1d-acp.pdf) gives the wing area, wing sections, mean chord, propeller gear ratio and three-view drawing.
[NACA RM A7C05](https://ntrs.nasa.gov/citations/20050081862) gives the control travel, tail incidence, fin offset and stability of the F4U-4.
The model assumes that the F4U-1D has the same values.

The propeller hub is the origin. Stations increase aft in metres.
The fuselage, the wing and the tail use the same tables for the pictures and for the flight model.
The pictures add ribs at each round tip. One aerodynamic strip covers each tip.

The aircraft has the six 0.50-inch machine guns of the F4U-1D, or the four 20 mm cannon of the F4U-1C.
The Navy data sheet gives their mass. The machine guns with their ammunition have a mass of 573 kg, and the cannon 707 kg.
The drag is the same with each. The Navy data sheet shows a difference of 2 mph at sea level, which the model does not include.
No source for the lateral position of the machine guns was found. The position is an estimate.
The guns fire in [Air Combat](../../../combat/README.md).

## Geometry checks

The outlines come from the level views on printed page 7 of the Navy data sheet.
One pixel of the scan is 28 mm. The scan makes the plan view 1.3% too short along the fuselage.
Use the published length to find the scale of each view before you compare it with the model.
The outlines of the model are within about 0.02 m of the drawing, except at the trailing edge of the wing.
The plan view shows a root chord of 2.625 m, but the published chord is 105 inches (2.667 m).
The model uses the published chord, which also agrees with the side view and with the published wing area.
The build checks the span, length, tailplane span, wheel track, propeller diameter and wing area against published values.
The renders show the aircraft on its wheels, with the nose up. Do not compare them with a plan view.

## Flight checks

The [March 1945 pilot’s handbook](https://www.vmfa251.org/pdffiles/Corsair%20Manual.pdf), pages 39–40, gives idle stalls at 11,300 lb.
Page 45 gives the correction for position error. The clean correction stops at 90 KIAS, so the check holds that value at 87 KIAS.
The simulation uses equivalent airspeed, which is almost equal to calibrated airspeed at these speeds.

The Navy data sheet gives sea-level performance at 12,175 lb with military and normal power.
The climb check uses the handbook climb speed of 125 KIAS.
The Navy loading includes capped pylons and a rack. The model does not include their drag.

The take-off check follows the handbook, page 35: full flaps, the tail up, and lift-off at about 70 KIAS.
The pilot of the check puts in right rudder with the power. The heading must stay within 5 degrees.
The [trials of the FG-1A](https://www.wwiiaircraftperformance.org/f4u/FG-1A_14575.pdf) give a measured run, a lift-off speed and the pitch range of the propeller.
The handbook chart on page 60 gives the runs with 30° of flap at 0 °C.

1. Run `bazelisk run //assets/aircraft/f4u:flight_fit -- --report` to compare.
2. Run `bazelisk run //assets/aircraft/f4u:flight_fit` to fit the parameters again.

The fit changes five parameters. It does not use the 20° and 30° stalls, which are independent checks.
The figures at 5,400 and 30,000 ft, the times, the ceiling, the take-off, the range and the fuel flow are also independent.

| Condition | Reference | Simulated | Tolerance |
|---|---:|---:|---:|
| Clean stall, KCAS | 85.0 | 83.2 | 5% |
| 20° stall, KCAS | 76.9 | 77.1 | 5% |
| 30° stall, KCAS | 74.7 | 76.0 | 5% |
| 50° stall, KCAS | 72.5 | 74.6 | 5% |
| Military level, sea level, KTAS | 298 | 296 | 4% |
| Military level, 5,400 ft, KTAS | 298 | 305 | 5% |
| Military level, 15,700 ft, KTAS | 335 | 331 | 5% |
| Military level, 23,900 ft, KTAS | 344 | 347 | 5% |
| Military level, 30,000 ft, KTAS | 330 | 326 | 5% |
| Military climb, sea level, ft/min | 2,930 | 2,980 | 10% |
| Military climb, 5,400 ft, ft/min | 2,400 | 2,680 | 20% |
| Military climb, 15,700 ft, ft/min | 2,250 | 2,600 | 20% |
| Military climb, 23,900 ft, ft/min | 1,650 | 1,810 | 20% |
| Military climb, 30,000 ft, ft/min | 1,000 | 890 | 20% |
| Climb to 20,000 ft, min | 8.3 | 7.6 | 10% |
| Service ceiling, ft | 39,800 | 35,800 | 12% |
| Normal level, sea level, KTAS | 279 | 281 | 4% |
| Normal climb, sea level, ft/min | 2,280 | 2,500 | 10% |
| Take-off run, 50° flap, no wind, ft | 653 | 646 | 15% |
| Take-off run, 50° flap, 15 kt wind, ft | 412 | 427 | 15% |
| Take-off run, 50° flap, 25 kt wind, ft | 282 | 305 | 15% |
| Take-off run in the Navy trials, ft | 720 | 624 | 15% |
| Take-off run, 30° flap, 11,700 lb, sea level, ft | 680 | 662 | 15% |
| Take-off run, 30° flap, 11,700 lb, 6,000 ft, ft | 1,020 | 1,009 | 15% |
| Take-off run, 30° flap, 13,100 lb, 6,000 ft, ft | 1,370 | 1,376 | 15% |
| Fuel flow at 2,000 / 1,070 / 570 hp, US gal/h | 290 / 83 / 42 | 290 / 84 / 45 | 10% |
| Longest range, miles for each US gallon | 4.1 | 3.0 | 35% |

Three parameters are at the end of their ranges.
Flap effectiveness stops at 1.0, the limit for a slotted flap. A larger value changes the full-flap stall by about 1 knot.
Wing drag rise stops at 0.035. It includes the drag of the open cowl flaps in a climb, which the model does not calculate separately.
Propeller drag stops at 0.021, the value of the PC-21. A larger value makes the climbs agree better, but no other blade supports it.

## Control checks

NACA RM A7C05 gives the stick force per g in steady turns and the roll rate for a lateral force of 30 lbf.
The pilot of the model applies up to 45 lbf to the side, as in the fastest rolls of the report.
The hinge moments of the elevator and the ailerons are fitted to these values.
The [control tests](controls_test.rs) compare the model with the [reference data](reference/handling.toml).

| Condition at 8,500 ft | Reference | Simulated |
|---|---:|---:|
| Force per g, 3 g, 300 mph, 28.1% chord, lbf | 15.5 | 14.6 |
| Force per g, 3 g, 300 mph, 31.7% chord, lbf | 8.5 | 7.7 |
| Force per g, 3 g, 200 mph, 28.2% chord, lbf | 11.0 | 15.0 |
| Force per g, 3 g, 200 mph, 32.0% chord, lbf | 5.2 | 7.9 |
| Elevator tab at 200 mph, lbf for each inch of mercury and degree | 3.1 | 3.1 |
| Elevator tab at 300 mph, lbf for each inch of mercury and degree | 3.2 | 3.2 |
| Roll helix angle pb/2V, 197 mph | 0.064 | 0.072 |
| Roll helix angle pb/2V, 305 mph, 30 lbf | 0.035 | 0.034 |
| Roll helix angle pb/2V, 305 mph, 45 lbf | 0.050 | 0.051 |
| Time to full aileron, 140 mph, s | 0.22 | 0.26 |

## Spins

The pilot's handbook (AN 01-45HA-1, paragraph 17) prohibits deliberate spins. It gives this recovery:

1. Push the pedal fully against the spin.
2. Push the stick fully forward, and fully to the side against the spin.
3. Hold the controls until the rotation stops.
4. Pull out of the dive slowly.

Close the throttle first. The propeller at full power holds the nose up in a spin to the left. The handbook gives 1½ turns on average after four turns, and does not give the power. The [spin test](../../../session/tests/spin.rs) flies these spins.
After four turns at idle power, the model needs 1 turn on average. After a spin at full power, nine of ten recoveries need less than 600 m. The longest of 96 needed 9 turns and 1,440 m.

## Estimates and limits

- The balance arms, inertia, wing twist and unfitted coefficients are estimates. The reference centre of gravity is at 27.6% of the mean chord.
- The neutral point is about 6% of the mean chord aft of the flight test. The model is thus more stable in pitch than the aircraft.
- The stick is up to 5 lbf per g too heavy at 200 mph. It is up to 5 lbf per g too light at 2 g and 300 mph.
- The elevator trim moves slower above 140 knots, as the pilot turns its wheel less. The speed limit is an estimate.
- With the rudder trim at zero, the tab holds the fin offset in fast level flight. Use the rudder and aileron trims at other speeds.
- The aircraft starts with flaps 20 and the tabs of the handbook for the take-off. At full power the tabs balance at 80 knots, near the lift-off.
- At higher speeds these tabs are too strong. At 120 knots with the controls free, the aircraft rolls right at 7° per second. Trim again in the climb.
- At full power with the flaps down, the ailerons need up to 7.4° more to the right than the F4U-4 (NACA RM A7C05, figure 23(e)).
- The fuselage decreases the dihedral effect by 1.5 times the value of the DATCOM formula. The formula is for a straight wing. No measured value was found.
- The travel of the rudder and aileron tabs is published. The effect of each tab on its surface is an estimate.
- At full power the rudder is within 2° of the F4U-4 above 110 knots (NACA RM A7C05, figure 23). At 81 knots it is approximately 3° too small.
- The pictures do not show the rudder and aileron tabs.
- The thickness of the propeller blades is an estimate. It sets the drag of the shocks at the tips.
- The supercharger is always in the gear that gives the most power. The pilot has no lever for it. There is no water injection.
- The pilot has no propeller lever. The engine turns at 2,700 RPM in a cruise. The range is 27% too short.
- The service ceiling is 4,000 ft too low, and the climb at 15,700 ft is 16% too fast. The cause is not known.
- The propeller efficiency is 0.68 at 298 knots and 0.74 in the climb. Shocks at the tips take 17% of the thrust at 298 knots and 5% in the climb.
- The shock drag agrees with NACA Report 639 in the climb range to about 3%. At high speed it takes too much thrust.
  In [NACA flight tests of a YP-39](https://ntrs.nasa.gov/citations/20150011182), the working part of the blade had almost no loss up to Mach 1.05 at the tips.
  This excess is the likely cause of the low parasite drag scale.
- The RPM indication uses the propeller shaft speed, which is half of the engine speed.
- The model omits the wheel well doors, the wing fold and the arresting hook.
- The livery, cockpit instruments and dive limit are illustrative.
