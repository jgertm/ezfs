# Pilatus PC-21

A tandem-seat turboprop trainer: PT6A-68B of 1600 SHP, five-blade
propeller, retractable tricycle gear, hydraulic ailerons with roll
spoilers, a ventral airbrake, a side-opening canopy. Modelled clean (no
pylons), exterior only, in a plain generic livery.

    bazelisk build //assets/aircraft/pc21                     # pc21.glb
    bazelisk build //assets/aircraft/pc21:pc21_four_view      # side, top, front, quarter on one sheet
    bazelisk build //assets/aircraft/pc21:pc21_preview_deflected
    bazelisk build //assets/aircraft/pc21:pc21_preview_gear_up
    bazelisk test //assets/aircraft/pc21:all

## Sources

The flight manual (Pilatus report 02255) and maintenance manual are not
public. What is:

| Key | Document | What it gives |
|---|---|---|
| `tcds` | FOCA type certificate data sheet F 56-35, issue 9 (2026) | Engine and propeller, limitations, weights, centre of gravity limits in percent MAC, every control surface travel, the datum |
| `tcds_uk` | UK CAA data sheet FA 80, issue 2 (2020) | Span, length, height, wing area, the mean aerodynamic chord (1.785 m), the canopy hinged on the right |
| `plan` | Pilatus's PC-21 model building plan, with tool drawing 5061021030 at 1:20 | Almost all geometry: frame stations from the firewall, heights from the fuselage reference plane, sections of wing, tail and fuselage, thrust line, dihedral, gear at empty weight |
| `factsheet`, `brochure`, web page | Pilatus marketing | Wheel base and track, fuselage width, headline performance |

`reference/documents.toml` has the URLs and SHA-256 of the copies used.

## Frame

Millimetres and kilograms, as Pilatus publishes. FS 0 is the type
certificate's datum, 3000 mm ahead of the firewall; the drawing's frame
stations are dimensioned from frame 10, which is the firewall, so a
drawing station x is FS 3000 + x. That frame 10 is the firewall is read
from the drawing (it is the origin of the dimensions, with the engine
frames ahead of it and the windscreen starting on it); it is confirmed by
the baggage arm, 7100 mm in the data sheet, landing on the baggage door
the drawing shows between frames 26 and 28. WL 0 is the drawing's
fuselage reference plane (FRP).

## Exact, measured, estimated

Published and matched by the model test: span 9108, length 11233, tail
span 4000, fuselage width 1000, propeller diameter 2388, wheel base 2410,
track 2740, height 3749, firewall at FS 3000, every control surface
travel the data sheet gives.

Measured off the 1:20 drawing, good to about 10 mm where the drawing is
dimensioned nearby and perhaps 30 mm elsewhere: fuselage outline and
sections, wing and tail planforms, aerofoil thickness, dihedral plane
height, flap, spoiler, aileron, elevator, tab and rudder outlines, hinge
lines (the 88 percent wing line and the elevator hinge are dimensioned),
the thrust line and spinner, wheel positions and tyre diameters, airbrake
hinge and size, ventral strake, exhaust stubs. The scan's scale was
checked against fourteen dimensioned frame stations (all within 5 mm) and
two dimensioned heights (within 10 mm).

**Estimated** (`basis = "estimated"` in `airframe.toml`), to be corrected
when a source turns up:

- the aerofoil: a NACA four-digit section of the measured thickness with
  1.5 percent camber
- where the mean aerodynamic chord lies (`mac.position`, derived from the
  measured planform) and so the reference centre of gravity station; its
  height (WL 200)
- the reference loading itself: 3100 kg at 26 percent MAC
- which way the Flettner elevator tabs move with the elevator (taken as
  with it, from the ratio of the published travels)
- that the spoilers rise with the up-going aileron and reach full travel
  at full aileron; their travel is the middle of the published 38.5 to 42
- the canopy's opening angle (70); the right-hand hinge is published
- the propeller's direction of rotation (clockwise from the cockpit, as
  PT6A installations generally) and its blade shape
- the landing gear's retraction: the main legs fold inwards (the wheel
  wells on the underside drawing put the wheels there, so this is close to
  measured), 88 degrees; the nose leg folding aft, 100 degrees
- the nose bay doors, the main leg fairings, the leg and strut sizes, tyre
  widths, the further compression of the struts
- the tailplane's incidence (zero), fin and tail thickness, the livery

Not modelled: nose wheel steering (the angle is not published), the main
wheel well doors, the aileron tabs as moving parts (they are fixed at 0
by the mandatory Service Bulletin 27-015), the flap fairings' exact
shape, antennas, lights other than the navigation and tail lights,
interior.

## Things a reader would otherwise get wrong

- **The airframe stands nose up.** The drawing dash-dots the ground line
  at empty weight: the nose tyre touches it 89 mm lower (in the airframe's
  frame) than the mains, so on level ground the FRP is pitched 2.1
  degrees nose up. The model's wheels are at that stance, and the root
  record carries `ground_pitch`. The published 3.749 m "typical" height is
  measured in it; the drawing's 3.763 m is with the struts fully extended.
- **The thrust line is tilted** 4 degrees nose down and 3.5 degrees to the
  right (written on the drawing). The propeller hub is on the centreline,
  the spinner tip 42 mm to the right of it.
- **The right elevator tab carries three motions** (trim, Flettner
  gearing, and 1.75 degrees up with the airbrake out), so it is three
  nested nodes on one hinge line: `elevator_tab_right_trim` (no geometry)
  holds `elevator_tab_right_airbrake` (no geometry) holds
  `elevator_tab_right`.
- The documents disagree with each other: length 11.233 m (data sheet) or
  11.22 m (web page, brochure); track 2.74 or 2.73 m; take-off and landing
  distances, climb rate and maximum speed differ between brochure,
  factsheet and web page (see `reference/performance.toml`). The data
  sheet itself prints 3620 kg as 7964 lb. Each is transcribed as printed.
- The rudder travel (28 degrees each way) is not said to be measured
  square to the hinge or parallel to the waterline; it is taken as square
  to the hinge, which leans back 10 degrees.

## Reference data

`reference/` has the limitations from the data sheet (airspeeds, load
factors, weights, engine and propeller, every control surface travel,
centre of gravity limits for the clean aircraft) and Pilatus's published
performance: headline figures from the factsheet, brochure and web page,
and the brochure's climb rate, time to climb, maximum level speed and
sustained load factor by altitude. Every pair of units a document prints
for one figure is checked against the other. There are no take-off,
climb or cruise charts: those are in the flight manual.

## What the flight model cannot express

`flight.toml` follows the schema of `../light_single.toml` as it is. The
PC-21 needs, and the schema has no place for:

1. **Retractable gear.** Contacts are always there; no gear drag, no
   gear-up landing, no 180 KEAS gear limit.
2. **Flaps.** No lift, drag or pitching moment from 20 or 34 degrees of
   flap, so no flapped stall (81 KCAS) or approach.
3. **Spoilers and the airbrake.** Roll from spoilers, drag from the
   airbrake, and the automatic elevator tab deflection that goes with it.
4. **Unequal travel.** One number per surface: the mean of 23 up and 16
   down, of 17.5 up and 14 down.
5. **Trim tabs and the automatic yaw compensation** that drives the rudder
   tab.
6. **The turboprop.** The model is a constant power falling with air
   density. The PT6A-68B is flat-rated (power held to altitude), limited
   by airspeed (1080 SHP at low speed rising to 1600 at high), and has a
   constant-speed propeller with a minimum pitch of 12 and feather at 86
   degrees, no reverse. None of that, nor engine response time or torque
   and temperature limits, can be stated.
7. **The thrust line.** Thrust acts along the body x axis through the
   centre of gravity; here it is 4 degrees down and 3.5 degrees right of
   it, which gives pitch and yaw moments that change with power.
8. **Propeller effects**: torque, slipstream and P-factor, which the
   canted thrust line is there to balance.
9. **Mach effects.** Mmo is 0.72 and Md 0.77; there is no Mach number in
   the aerodynamics (no drag rise, no compressibility on lift slope or
   pitching moment).
10. **Speed-dependent control power and limits**: Vo of 220 KEAS for
    elevator and rudder, powered (hydraulic) ailerons.
11. **The stall** has one angle for every configuration and no load factor
    or wing-drop behaviour; 8 g aerobatics are flown with a linear model.
12. **Mass and balance that change in flight**: 544 kg of fuel in the
    wings, a centre of gravity range in percent MAC.

The aerodynamic derivatives other than lift slope, zero-lift drag and
induced drag are carried over from the light single; they are not PC-21
data. The schema's numbers that *are* sourced are held to `airframe.toml`
by `:flight_consistency_test`.
