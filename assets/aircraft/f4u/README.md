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

1. Run `bazelisk run //assets/aircraft/f4u:flight_fit -- --report` to compare.
2. Run `bazelisk run //assets/aircraft/f4u:flight_fit` to fit the parameters again.

The fit changes four parameters. It does not use the 20° and 30° stalls, which are independent checks.
Four fits from different starts give the same performance.

| Condition | Reference | Simulated | Tolerance |
|---|---:|---:|---:|
| Clean stall, KCAS | 85.0 | 83.1 | 5% |
| 20° stall, KCAS | 76.9 | 77.0 | 5% |
| 30° stall, KCAS | 74.7 | 75.9 | 5% |
| 50° stall, KCAS | 72.5 | 74.4 | 5% |
| Military level, KTAS | 298.1 | 297.9 | 4% |
| Military climb, ft/min | 2,930 | 3,020 | 10% |
| Normal level, KTAS | 278.9 | 275.8 | 4% |
| Normal climb, ft/min | 2,280 | 2,386 | 10% |

Two parameters are at the end of their ranges.
Flap effectiveness stops at 1.0, the limit for a slotted flap. A larger value changes the full-flap stall by about 1 knot.
Wing drag rise stops at 0.035. It includes the drag of the open cowl flaps in a climb, which the model does not calculate separately.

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
| Roll helix angle pb/2V, 197 mph | 0.064 | 0.068 |
| Roll helix angle pb/2V, 305 mph, 30 lbf | 0.035 | 0.034 |
| Roll helix angle pb/2V, 305 mph, 45 lbf | 0.050 | 0.052 |
| Time to full aileron, 140 mph, s | 0.22 | 0.26 |

## Estimates and limits

- The balance arms, inertia, wing twist and unfitted coefficients are estimates. The reference centre of gravity is at 27.6% of the mean chord.
- The neutral point is about 6% of the mean chord aft of the flight test. The model is thus more stable in pitch than the aircraft.
- The stick is up to 5 lbf per g too heavy at 200 mph. It is up to 5 lbf per g too light at 2 g and 300 mph.
- The elevator trim tab is approximately twice as effective as in the flight tests (fig. 20 of the report).
- With the rudder trim at zero, the tab holds the fin offset in fast level flight. Use the rudder and aileron trims at other speeds.
- The travel of the rudder and aileron tabs is published. The effect of each tab on its surface is an estimate.
- The model needs too little right rudder at low speed with full power. At 125 knots it needs 1° left. The F4U-4 needs approximately 5° right (NACA RM A7C05, figure 23).
- The pictures do not show the rudder and aileron tabs.
- The propeller section has no drag rise near the speed of sound. A constant drag value replaces it at the blade tips.
- The engine model has no supercharger stages or water injection. Expect less power at altitude.
- The RPM indication uses the propeller shaft speed, which is half of the engine speed.
- The model omits the wheel well doors, the wing fold and the arresting hook.
- The livery, cockpit instruments and dive limit are illustrative.
