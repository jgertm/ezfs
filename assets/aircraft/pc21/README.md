# Pilatus PC-21

A tandem-seat turboprop trainer: a PT6A-68B of 1194 kW (1600 SHP), a
five-blade constant-speed propeller, retractable tricycle gear,
hydraulic ailerons with roll spoilers, a ventral airbrake and a canopy
hinged on the right. Modelled clean (no pylons or stores), exterior only,
in a plain generic livery.

    bazelisk build //assets/aircraft/pc21:all
    bazelisk build //assets/aircraft/pc21:pc21_four_view          # side, top, front, quarter
    bazelisk build //assets/aircraft/pc21:pc21_preview_gear_up    # gear up, from five sides with below
    bazelisk build //assets/aircraft/pc21:pc21_preview_deflected  # every surface, the canopy and airbrake open
    bazelisk run //assets/aircraft/pc21:flight_fit                # fit flight.toml to the published figures
    bazelisk test //assets/aircraft/pc21:all

The page flies it with `aircraft=pc21`, or from the aircraft menu (L).
File formats and the contract are in `../README.md`.

## Sources

The flight manual (Pilatus report 02255) and the maintenance manual are
not public. What is:

| Key | Document | What it gives |
|---|---|---|
| `tcds` | FOCA type certificate data sheet F 56-35, issue 9 (2026) | Engine and propeller ratings, limitations, weights, centre of gravity limits in percent MAC, every control surface travel, the datum |
| `tcds_uk` | UK CAA data sheet FA 80, issue 2 (2020) | Span, length, height, wing area, the mean aerodynamic chord (1.785 m), the canopy hinged on the right |
| `engine` | EASA engine data sheet IM.E.38, PT6A-68 series (2016), which reproduces Transport Canada's E-24 | The PT6A-68B's 1194 kW and 1014 N of jet thrust, its flat-rating temperature (30.8 C), 100 % propeller speed (1995 rev/min) |
| `plan` | Pilatus's PC-21 model building plan, with tool drawing 5061021030 at 1:20 | Almost all geometry: frame stations from the firewall, heights from the fuselage reference plane, sections of wing, tail and fuselage, the thrust line, dihedral, the gear at its empty-weight stance; and, on its sticker page, the struts' two-stage charge pressures |
| `factsheet`, `brochure`, web page | Pilatus marketing | Wheel base and track, fuselage width, headline performance |

`reference/documents.toml` has the URLs and SHA-256 of the copies used.

## Frame

Millimetres and kilograms, as Pilatus publishes. FS 0 is the type
certificate's datum, 3000 mm ahead of the firewall; the drawing's frame
stations are dimensioned from frame 10, the firewall, so a drawing
station x is FS 3000 + x. WL 0 is the drawing's fuselage reference plane.

## Checklist

The points of `../README.md`'s checklist, answered.

**Sources**

- *A dimensioned manufacturer's drawing:* Pilatus's tool drawing
  5061021030, 1:20, two A0 sheets, published as the model building plan.
  Nothing was read by eye off a brochure.
- *More than one authority's data sheet:* FOCA (every control travel,
  weights, centre of gravity limits, the datum) and the UK CAA (the
  overall dimensions, the mean aerodynamic chord, the canopy's hinge
  side), and EASA's for the engine.
- *The drawing's scale against its own dimensions:* 0.3445 px/mm, 1:20
  at 175 dpi. Fourteen dimensioned frame stations fall within 5 mm of
  their printed values, the dimensioned heights VF 1 (1130) and VF 2
  (2588) within 10 mm.
- *The datum pinned and confirmed:* frame 10 is the firewall (the origin
  of the station dimensions, the engine frames ahead, the windscreen on
  it); the data sheet's baggage arm, 7100 mm, lands on the baggage door
  the drawing shows between frames 26 and 28.
- *The planform's area:* the measured wing as the flight model has it,
  integrated, is 15.21 m2 against the published 15.221; its mean
  aerodynamic chord 1771 mm against the published 1785.
- *Disagreements and misprints:* length 11.233 m (data sheets) or 11.22
  (brochure, web page; the data sheets' is used); track 2.74 or 2.73 m
  (2.74); take-off and landing distances, climb and top speeds that
  differ between brochure, factsheet and web page (each check in
  `handbook.rs` names the one it uses and why); the data sheet prints
  3620 kg as 7964 lb, which is 7981 lb (noted, not corrected).

**Shape**

- *Fuselage lofted from the drawn sections* at their stations, tops and
  bottoms from the side view, widths from the plan view, the height of
  greatest width and the squareness from the frame sections. Its width,
  1000 mm, is published and checked.
- *The canopy* is the fuselage's own section above the sill line, cut
  from the same loft, so it follows and fairs into the fuselage; under it
  a dark deck closes the cockpit.
- *Fin, tailplane and wing outlines* are the drawn ones. The tailplane's
  height is the side view's, and its leading edge, tip and elevator horn
  are the plan view's; the fin's leading edge and rounded top, the
  rudder's lean and its horn are the side view's. The wing-to-fuselage
  fillet is not modelled.
- *Facets:* curved outlines have enough sections that none show at the
  previews' size; the spinner has 28 segments.
- *Recognisable features:* the exhaust stubs, the five scimitar blades,
  the ventral strake, the dorsal fin, the flap hinge brackets and their
  fairings, the leg fairings, the navigation and tail lights. Not
  modelled: the chin intake's lip (it is in the fuselage's sections, not
  as an opening), antennas, the stall strips.
- *Doors follow the skin:* the main wheel-well doors are plates that
  follow the wing's lower surface; the nose doors close flush with the
  belly. The skin is not cut under them: the doors are drawn on it.
- *Ground attitude and height:* the drawing dash-dots the ground line at
  empty weight; the model stands on it, 2.1 degrees nose up, and its fin
  top is then 3749 mm above the ground, the published "typical" height
  (the drawing's 3763 is with the struts fully extended). Checked.
- *The thrust line* is tilted as drawn: 4 degrees nose down and 3.5
  degrees to the right; the flight model's propeller has the same axis.

**Moving parts**

- *Every published travel has a part:* ailerons, spoilers, flaps,
  elevator, both elevator tabs, rudder, rudder trim tab, airbrake. The
  aileron Flettner tabs are fixed at 0 by the mandatory Service Bulletin
  27-015 and are modelled as part of the aileron.
- *Several motions on one hinge:* the right elevator tab trims, is
  geared to the elevator and moves with the airbrake: three nested nodes
  on one hinge line.
- *Retracted wheels inside their wells and behind their doors:* held by
  `[[checks.hidden]]` from below for all three wheels, with the doors
  among what hides them; `:pc21_preview_gear_up` shows it from below.
- *Not modelled, and why:* nose wheel steering as a moving part (its
  angle is not published), the canopy's opening angle and the gear's
  retraction angles are estimates (below).

**Checking**

- *A dimension check for every published overall dimension:* span,
  length, height, tail span, fuselage width, propeller diameter (about
  its tilted axis), wheel base, track, the firewall's station, the
  spinner tip, the elevator hinge.
- *Broken on purpose:* a canopy hinge direction, the span and the ground
  attitude each fail the model test for the right reason; a main gear
  retracted only 40 degrees fails the hidden check with 419 points of
  each main wheel in view.
- *Four-view, gear up from below, deflected:* compared with the drawing
  and the photographs of the plan's detail page. Differences left: the
  wing has no fillet into the fuselage; the exhausts are simple bent
  tubes; the main wheel wells are not cut into the skin.
- *Joints close up:* `:pc21_detail_main_gear`, `_nose_gear`, `_tail`,
  `_flap`, `_canopy`.
- *Elevator nose:* the inboard moving leading edge is rounded about the
  published hinge, inside a recessed stabilizer lip, as seen in the
  model building plan's "TAIL & ANTENNA" photograph (PDF page 4).
  The lip setback (3 mm) and radial clearance (2 mm, eased into the
  elevator skin over 25 mm) are visual estimates, not maintenance
  dimensions. The horn retains the drawing's outline. The joint was
  checked above and below on both sides at neutral, 23 degrees up and
  16 degrees down; sampled sections clear the lip throughout that travel.

**Flight model**

- *Nothing carried over from another aircraft:* every number in
  `flight.toml` says where it is from: published (power, speeds,
  temperatures, jet thrust, travels), derived from this aircraft's
  geometry (spring stiffnesses, inertia), estimated for its kind
  (section data, blade inertia, spool time, the gear's timings), or
  fitted within a stated range.
- *What the flight test shows:* `flight_test.rs` stands it on its
  wheels as drawn, idles it, takes off and raises the gear; it shows that
  these work, not how well. Performance is `performance_test.rs`'s, held
  to the published figures.
- *What the schema cannot express:* listed below, item by item.

## Exact, measured, estimated

Published and matched by the model test: span 9108, length 11233, tail
span 4000, fuselage width 1000, propeller diameter 2388, wheel base 2410,
track 2740, height 3749, firewall at FS 3000, every control travel.

Measured off the 1:20 drawing, good to about 10 mm where the drawing is
dimensioned nearby and perhaps 30 mm elsewhere: the fuselage, wing and
tail outlines and sections, the dihedral plane's height, flap, spoiler,
aileron, elevator, tab and rudder outlines and hinge lines, the thrust
line and spinner, wheel positions and tyre diameters, the strut travel
from the empty-weight stance, airbrake hinge and size, ventral strake,
exhaust stubs.

**Estimated** (`basis = "estimated"` in `airframe.toml`), to be
corrected when a source turns up:

- the aerofoil: a NACA four-digit section of the measured thickness with
  1.5 percent camber; the tailplane's incidence, -2.5 degrees, the
  setting at which the trim tab's small published travel trims the
  aircraft over its speed range (zero could not trim it below 140 kt)
- where the mean aerodynamic chord lies (derived from the measured
  planform), so the reference centre of gravity's station (26 % MAC at
  3100 kg) and the envelope's stations; the reference's height (WL 200)
- the empty weight's arm (derived so that the reference loading is
  `[cg.reference]`), the seats' and the fuel's arms
- which way the Flettner tabs move with the elevator; that the spoilers
  rise with the up-going aileron and reach full travel at full aileron
- the canopy's opening angle (70); the propeller's direction of rotation
  and blade planform; the gear's retraction angles (main 95 inwards,
  close to measured from the wells; nose 100 aft); the doors, leg
  fairings and leg sizes; the struts' further compression and where
  their second stage begins
- tail and fin thickness, the livery

## Speeds for the pilot

The flight manual is not public (`[speeds]` in `airframe.toml`):

- **Rotate, 92 KIAS, `report`.** Flight International's flight test
  (Peter Collins, "Fast learner", 2 December 2008) rotated with take-off
  flap at 92 KIAS. It weighed 3,043 kg, at 13 C, at Buochs.
- **Best climb, 187 KEAS, `model`.** No source gives a speed of best rate
  of climb. This is the flight model's, at full power, flaps and gear up,
  sea level, ISA and 3,100 kg, where it climbs at 4,114 ft/min. Skies
  Magazine's pilot report (Robert Erdos, 2020) climbed at the scheduled
  190 KIAS at 3,900 ft/min, and the factsheet gives 4,091 ft/min: the
  test holds the model's Vy to 5 % of 190.
- **Approach, 110 KIAS, `report`.** The same flight test's final
  approach, with flap LAND at 8 units of angle of attack. That is 1.36
  times the factsheet's 81 KCAS stall with flaps and gear down, above the
  1.3 that 14 CFR 23.73 asks of a reference approach speed.
- **Cruise, 335 KTAS at 10,000 ft.** The web page's cruise speed, which
  the brochure gives as the greatest level speed at that height.
- **Never exceed.** The data sheet's Vmo of 370 KEAS and Mmo of 0.72.

Against the flight model (`//assets:aircraft_speeds_test`), at 3100 kg:

- The model stalls at 83.2 KEAS with take-off flap, so the reported Vr
  is 1.11 times VS1: about the lift-off 14 CFR 23.51 implies.
- The approach is 1.36 times its 81.2 KEAS stall with full flap.
- It flies 336 KTAS at full throttle at 10,000 ft.
- Its top speed in level flight at sea level is 325 KEAS, under Vmo. The
  model has no structure, so nothing else holds it to Vmo or Mmo.

## Reference data

`reference/` has the limitations from the data sheets (airspeeds, load
factors, weights, engine and propeller, every control surface travel,
centre of gravity limits for the clean aircraft) and Pilatus's published
performance: headline figures from the factsheet, brochure and web page,
and the brochure's climb rate, time to climb, maximum level speed and
sustained load factor by altitude. Every pair of units a document prints
for one figure is checked against the other. There are no take-off,
climb or cruise charts: those are in the flight manual.

## Flight model

Built by the build from `airframe.toml`'s `[aero]` and `flight.toml`:
the wing, tailplane and fin cut into 28 strips, the fuselage, the gear
legs (which retract) and the airbrake (which deploys) as drag bodies,
and the five-blade propeller on its tilted shaft, governed at 1995
rev/min between the low pitch stop (12 degrees at the 30 in station) and
feather (86), on the PT6A-68B as a turboprop (`sim/src/propulsion.rs`).
Spoilers are their own input, worked by the ailerons.

### Fitted to the published figures

`bazelisk run //assets/aircraft/pc21:flight_fit -- --rounds 24` adjusts
13 parameters within their stated ranges to 13 of the 18 checks; the
tests hold the built model to all 18, flown. It needs 24 rounds, not
the default 12: the flown take-offs and landings make the fit's
landscape rough, and with 12 it stopped in a worse basin (sum of squares
4.5 and five checks out, against 1.97 and none). As fitted
(`flight.toml`'s `[fit.record]`):

| Check | Published | Simulated | Tolerance | Source |
|---|---|---|---|---|
| stall speed, flaps and gear up | 92 KCAS | 91.7 | 5 % | factsheet |
| stall speed, landing flap and gear down | 81 KCAS | 81.5 | 5 % | factsheet |
| best rate of climb, sea level | 4091 ft/min | 4284 | 10 % | factsheet |
| best rate of climb, 10000 ft | 3325 ft/min | 3694 | 12 %, FINDING | brochure |
| best rate of climb, 20000 ft | 2125 ft/min | 2220 | 10 % | brochure |
| time to climb to 10000 ft | 155 s | 152 | 15 % | brochure |
| time to climb to 20000 ft | 380 s | 370 | 15 % | brochure |
| maximum level speed, sea level | 323 KTAS | 323.2 | 4 % | factsheet |
| maximum level speed, 10000 ft | 337 KTAS | 334.8 | 4 % | factsheet |
| maximum level speed, 20000 ft | 331 KTAS | 324.8 | 4 % | brochure |
| sustained load factor, sea level | 3.4 g | 3.60 | 10 % | brochure |
| sustained load factor, 10000 ft | 2.7 g | 2.88 | 10 % | brochure |
| sustained load factor, 20000 ft | 1.9 g | 2.02 | 10 % | brochure |
| steady roll rate, 250 KEAS, 10000 ft | 200 deg/s | 200.2 | 10 % | brochure |
| take-off over 50 ft, sea level | 798 m | 724 | 15 % | factsheet |
| take-off ground roll, sea level | 490 m | 555 | 20 % | brochure |
| landing over 50 ft, sea level | 1031 m | 983 | 15 % | factsheet |
| landing ground roll, sea level | 600 m | 534 | 20 % | brochure |

`handbook.rs` says for each why that figure and that tolerance. The
techniques Pilatus does not publish (lift-off at 95 KEAS, take-off flap
and gear down to 50 ft; landing flap, 105 KEAS down a 3 degree slope
with power, closed in the flare) are estimates. The sustained load
factor is measured as the weight at which full power just holds level
flight, which leaves out the turn's rates. The range (720 nm) is not
checked: fuel burnt does not lighten the aircraft. The +8 / -4 g and Vmo
are structural limits, not checked.

The fitted values: wing stall angle 0.296 rad; flap effectiveness 1.115
and stall shift 0.10 (the end of its range); parasite scale 1.48; the
wing's lift-dependent profile drag 0.0143; propeller pitch offset 0.093
rad, chord scale 0.74, blade section drag 0.025 (the end of its range);
the thermodynamic lapse exponent -0.41; the 1080 SHP limit holding to 89
KEAS and lifting to the full rating by 262 KEAS; aileron effectiveness
0.99; brake friction 0.25 (the end of its range).

### Controls

`controls_test.rs`; `[controls]` in `flight.toml` (`sim/src/controls.rs`
has the model). What is published of the PC-21's controls is their
travel (the data sheet) and their kind: Pilatus's "hydraulically
assisted ailerons and roll spoilers" (brochure), and Flight
International's flight test, "Controls are manual with servo tabs, but
the ailerons are hydraulically boosted with interconnected spoilers"
(P. Collins, "Fast learner", 2 December 2008). So: a centre stick and
pedals; the elevator and rudder reversible, worked by the pilot, the
elevator lightened by its tabs; the ailerons reversible with a booster.
The pilot applies at most 60 lbf of pull, 30 sideways and 150 on a
pedal (14 CFR 23.143(c), a stick).

Everything else is estimated: the stick's and pedals' travel (0.10 m
forward, 0.13 back, 0.10 either side; 0.09 m), every hinge moment
coefficient (elevator Ch_alpha -0.1, Ch_delta -0.4, its tab's -1.21 on
the strips that carry it; ailerons -0.1 and -0.3; rudder -0.1 and
-0.4), the servo tabs' share (the pilot carries 1 / 3.6 of the
elevator's hinge moment), and the booster's ratio (3) and the most it
holds (400 N m). They are held to what the PC-21 was certified to: a
stick force per g between 5.0 and 8.6 lbf/g, so that a pilot can reach
+8 g with between 35 lbf (23.155(a)) and 60 (23.143(c)), at every
loading the data sheet allows: it gives 5.5 lbf/g at the light aft
corner (2450 kg, 28 % MAC), 6.5 to 7.7 at 3100 kg from 28 % to 24 %,
much the same at any speed. Full aileron is reached to Vmo, as the data sheet allows
(manoeuvring speed for the ailerons 370 KEAS), and the published roll
rate at 250 KEAS with it. A full pull gives 8.2 g at 250 KEAS and 12.0
at Vmo, where without the forces it gave 15 at 320: past
the +8 g limit, as a strong pull can be, but by the force a g, not the
elevator's stop. Full pedal holds 16 degrees of sideslip at 150 KEAS,
5.5 at 250 and 1 at Vmo. Trimmed, it takes
a pull to fly slower and a push to fly faster, as 14 CFR 23.173 asks,
but only about 2 lbf 40 knots off a 250 KEAS trim: at 7 lbf/g, the
static part of that gradient (about twice the force per g over the
speed) can be no more. Let go after trimming at 200 KEAS it drifts 15
knots in 20 s, within the 10 % 23.173(b) allows.

Roll sensitivity, the bank one second after a step of lateral force
per pound of it (MIL-F-8785C 3.3.4.1.3; `bazelisk run
//flightlab:roll_sensitivity`), is 28, 25, 22 and 19 degrees per lbf
at 120, 160, 200 and 250 KEAS at 10,000 ft for forces of a pound or
two. The specification, which a trainer for high-manoeuvrability
aircraft (its Class IV) would be flown to, asks no more than 15 for
Level 1 and 25 for Level 2 in Category A; the PC-21 was certified to
CS-23, which has no such limit, and its own figure is not published.
With a booster in proportion to the pilot's force, as modelled, the
sensitivity goes as one over the speed, and no ratio holds 15 at 120
KEAS while the full 30 lbf still reaches full aileron at Vmo, as the
data sheet allows: a real stick does it with breakout, feel springs
and non-linear gearing, of which nothing is published. So it is left
as estimated; a pad's angular deadzone (README, Controls, "Sticks")
keeps the thumb's sideways wander off it.

In a steady turn, stick held, the bank holds (`//flightlab:turn_survey`,
`//session:high_g_turn_test`): the Dutch roll has a period of 1.2 to
1.5 s and a damping ratio of 0.19 to 0.27 at 1 to 4 g, 250 and 300
KEAS, which is MIL-F-8785C's Level 1 for Category A (table VI: 0.19,
and 0.35 rad/s for the product with the frequency); the turn overbanks
slowly, as the outer wing's speed asks, and a pilot holds it with a
little opposite stick. Held at a fixed pull, the turn bleeds speed at
full power and the load factor stays, so the angle of attack rises
until the wing stalls: the flow first separates at 14 to 15 degrees,
at a load factor of 0.93 to 1.0 times (V / Vs)^2 with Vs the 91.7
KEAS of the 1 g stall (4 g at 185 KEAS, 6 g at 225), and the
aircraft then rocks and rolls off, as an accelerated stall does.

### Rigging

`lateral_test.rs`, `rigging.rs`. The engine is canted 3.5 degrees right
and 4 down (the drawing); with the rudder tab at zero that over-corrects
in a fast cruise (the thrust line yaws it right by 3750 N m at 270 KTAS,
the swirl on the fin left by 2050), and the engine's torque, 2400 N m at
60 % power, rolls it left. `flight_rig` sets the rudder tab's rigging
(2.2 degrees trailing edge right), the gain of the automatic yaw
compensation (0.0124 rad of tab per m^3 of torque over dynamic pressure)
and the ailerons' neutral (1.0 degree, right aileron up) so that it
flies with no force on the stick or pedals at 270 KTAS and 15 000 ft,
with 2.0 degrees of sideslip: hands off, the rudder floats with the
flow across the fin; it then
holds its wings within a degree and its heading within five for five
minutes. At full power the compensation keeps the pedals free from 100
to 170 KEAS, where without it the rudder wanted goes from 0.5
to 1.4 degrees right of the cruise's, and the torque rolls it left at
6 degrees a second at 170 KEAS until the aileron trim, a quarter of its
estimated travel, takes it out. How the real compensation works and
the travel of the aileron trim are not published (flight.toml,
`[lateral_trim]`).

### Findings

- **The propeller is too efficient** (blade section drag at the top of
  its range, the wing's lift-dependent drag near it, and the climb at
  10000 ft 11 % high, held to 12 %). The PC-21's tips are at Mach
  0.74 standing and about 0.85 at its top speed, where a real blade has
  wave drag the section model does not; so its propeller gives too much
  thrust for its power, and the fit takes it back where it can. The cure
  is compressibility in the blade sections, not a wider range.
- **The flap does better than a hinged flap of its chord** (effectiveness
  1.115, above the 0.7 to 1 a slotted hinged flap reaches, and its stall
  shift at the bottom of its range): the published 81-knot Vso asks for
  it. The PC-21's flap opens a slot as it goes down
  (drawing, section FF 1) and may move aft; the model's flap keeps its
  chord.
- **The landing roll is short with the brakes at their weakest** (brake
  friction at the bottom of its range): with weight on the wheels and the
  lever at idle the propeller goes to its ground stop, where windmilling
  it brakes the aircraft hard. Either Pilatus's figure is with lighter
  braking, or the estimated ground stop is finer than the real one; it
  cannot be much coarser, or the aircraft creeps at idle.
- **The take-off ground roll is 13 % long against the brochure** but the
  distance over 50 ft is 9 % short against the factsheet: the two
  documents disagree (the brochure's own total is 725 m, the
  factsheet's 798), and the technique is not published.
- **The simulation had no ground idle or beta range:** at flight idle
  on its low pitch stop the aircraft crept along the runway with the
  brakes off, and the page never settled; at any idle power a 2.4 m
  propeller on that stop out-pulls the tyres' rolling resistance. The
  turboprop now has a ground idle and the governor a ground stop, both
  selected by weight on the wheels with the lever at idle (estimated, 15
  kW and 15 degrees finer than the flight stop); `flight_test.rs` holds it still for half a
  minute without brakes.
- The parked stance first came out 0.8 degrees off the drawing: the
  simulation's standing solve was a small-angle one, wrong for an
  aircraft that stands pitched. Fixed in `sim/src/state.rs`, not here.

### What the flight model cannot express

What the PC-21 has that the simulation leaves out:

1. **Propeller tips past their critical Mach number.** The tips run at
   Mach 0.74 static and about 0.85 at the top speed; the section model
   has no wave drag there, so the propeller is too efficient, which the
   fit makes up for with blade drag and lift-dependent drag at the ends
   of their ranges (Findings).
2. **Mach effects on the airframe** beyond the sections' Prandtl-Glauert
   factor: no drag rise, no shock-induced change of the pitching moment,
   short of the published Mmo of 0.72 and Md of 0.77.
3. **The engine's beta range and reverse:** on the ground at idle the
   blades go to one estimated ground stop at one estimated ground idle
   power, selected by weight on the wheels; there is no lever-controlled
   beta and no reverse.
4. **The power management's real schedule:** the 1080 SHP limit is a
   straight line in equivalent airspeed between two fitted speeds; the
   climb rating (1425 and 962 SHP) is not separate from take-off; no
   torque, ITT or gas generator speed limits, no surges.
5. **Engine start, shutdown and auto-feather:** with the fuel cut the
   gas generator runs down and the governor keeps the blades where
   they are, so the propeller windmills instead of feathering.
6. **Fuel burn:** fuel does not lighten the aircraft or move its centre
   of gravity (544 kg in the wing tanks).
7. **The gear's and doors' own drag in transit,** and the doors at all:
   the gear's drag goes in proportion to its position.
8. **The airbrake's pitching moment and its automatic elevator tab
   deflection,** and the Flettner tabs' gearing as tabs of their own:
   they are flown as the servo tabs' share of the elevator's hinge
   moment. The automatic yaw compensation is a law of our own.
9. **Flaps that move aft:** the flap is a hinged flap of fixed chord;
   reaching the published Vso takes a flap that does better (Findings).
10. **Struts as gas springs:** a linear spring with a stiffer second
    stage stands in for each two-stage oleo.
11. **Structure:** the +8 / -4 g limits and Vmo are not limits the
    simulation enforces or checks.
12. **The controls' details:** their friction and breakout, the
    surfaces' inertia, the booster's rate, the spoilers' hinge moments,
    and the stick's, pedals' and hinge moments' real values (Controls).