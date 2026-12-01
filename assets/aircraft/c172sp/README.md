# Cessna 172S Skyhawk SP

The 180 hp, 2550 lb Skyhawk SP with conventional instruments, exterior
only, at one level of detail (about 18,000 triangles).

    bazelisk build //assets/aircraft/c172sp:all
    bazelisk test //assets/aircraft/c172sp:all

builds `c172sp.glb` and the previews under `bazel-bin/assets/aircraft/
c172sp/`. File formats, frames, the articulation convention and what a
new aircraft directory must contain are in `../README.md`.

## Sources

| Key | Document |
|---|---|
| `poh` | Cessna 172S Information Manual, 172SIM, Revision 5 (19 July 2004), a duplicate of POH/AFM 172SPHUS05 |
| `mm` | Cessna Model 172 Maintenance Manual (172R/172S, 1996 and on), chapter 6 |
| `tcds` | EASA TCDS IM.A.051 Issue 11, which reproduces FAA type certificate data sheet 3A12 |

The FAA's own copy of 3A12 was not retrieved; the control travels were
read from the EASA sheet and agree with the maintenance manual.

## What is exact and what is not

Published, and held by the model test to half an inch: length 27 ft 2 in,
span 36 ft 1 in with strobe lights, tail span 11 ft 4 in, track
8 ft 4 1/2 in, wheel base 65 in, propeller 76 in, and every control
travel. Wing stations (root 23.62, break 100.5, tip 208), fuselage
stations and the mean aerodynamic chord's position are published too.

Scaled off the handbook's three-view (Figure 1-1), good to about two
inches: the fuselage outline, tail planforms, flap and aileron chords,
gear and strut positions. That drawing is not dimensionally exact along
the fuselage, so its longitudinal positions were pinned to the published
stations and only heights and widths taken from its scale.

Not in any document we hold, and marked `estimated` in `airframe.toml`:
the wing section (NACA 2412), incidence and dihedral, which are the
figures usually quoted for the type; tyre outside diameters; the flap's
virtual hinge; nose strut extension; main gear flex; the vertical
position of the centre of gravity.

Three things worth knowing:

- **Height.** The published 8 ft 11 in is a maximum, with the nose gear
  depressed. Standing normally, as modelled, the beacon is 94.5 in above
  the ground; the three-view agrees.
- **Ground attitude.** The three-view is drawn in the normal ground
  attitude. The model takes that attitude as level (waterlines parallel
  to the ground). No source gives the angle.
- **Waterline zero** is read off Figure 6-1's scale as 4 in below the
  propeller axis, to about 2 in.

## Moving parts

| Node | Kind | Travel | Source |
|---|---|---|---|
| `aileron_left`, `aileron_right` | hinge | 20 up, 15 down | TCDS, MM |
| `flap_left`, `flap_right` | hinge | 0 to 30 | TCDS, MM |
| `elevator` | hinge | 28 up, 23 down | TCDS, MM |
| `elevator_tab` (right elevator) | hinge | 22 up, 19 down | TCDS, MM |
| `rudder` | hinge | 17 deg 44 min each way about the hinge | TCDS, MM |
| `propeller` | spin | | |
| `nose_gear_steering` | hinge | 30 each way; 10 through the pedals | POH 7-12 |
| `nose_strut` | slide | 2 in compression, 3 in extension | POH 1-3; extension estimated |
| `nose_wheel`, `main_wheel_left`, `main_wheel_right` | spin | | |
| `main_gear_leg_left`, `main_gear_leg_right` | hinge | 2 down, 6 up | estimated |

The rudder hinge is swept 25 degrees, which follows from the two
published rudder travels (16 deg 10 min measured parallel to the
waterline, 17 deg 44 min perpendicular to the hinge). Wheel fairings are
separate nodes (`nose_wheel_fairing`, `main_wheel_fairing_*`) so they can
be left off.

## Speeds for the pilot

From the handbook (`[speeds]` in `airframe.toml`): rotate 55 KIAS (normal
take-off, page 4-15), best rate of climb 74 KIAS at sea level and normal
approach with flaps 30 at 60 to 70 KIAS (page 4-5), cruise 124 KTAS at
75 % power at 8,500 ft (page iii), never exceed 163 KIAS (figure 2-1).
Against the flight model (`//assets:aircraft_speeds_test`), at 1157 kg:

- The model climbs fastest at 79 KEAS, the handbook's Vy 73 KCAS: 8 %
  faster, within the 10 % held to. The top of the curve is flat; the
  handbook's own climb figures are flown at its speed and met
  (`handbook.rs`). At sea level, standard day, the model climbs
  790 ft/min at 73 KEAS and 802 at 79: the handbook's speed costs
  1.5 %, less than the scatter of a sawtooth climb. Higher up the two
  agree: 74 KEAS at 8000 ft (handbook 72 KIAS), 72 at 12000 ft (72).
  `bazelisk run //flightlab:climb_sweep -- --altitude 0` prints the
  curve, the propeller's efficiency and the drag behind it.
- The 79 is what a flight-tested 172 gives. Lowry's Bootstrap data
  plate for a 160 hp 172 (AVweb, "The Bootstrap Approach to Aircraft
  Performance, Part One", 1999, Tables 3, 5 and 6: CD0 0.037, e 0.72
  from sawtooth climbs and glides, full-throttle thrust 424 lb at 40
  KCAS and 353 at 80 at 5000 ft) climbs fastest at 74.2 KCAS at
  2000 lb; at 2550 lb the same polar and thrust give 76.9 KCAS, and
  with the thrust scaled for 180 hp 78.8 KCAS and 792 ft/min. No
  plausible drag moves the model's Vy far: 20 % more parasite drag
  takes it to 76 KEAS, 30 % less drag growth with lift to 78; the
  propeller's pitch and chord leave it at 79. The handbook's 74 KIAS
  reads as a schedule at the flat top of the curve rather than the
  optimum: the 172R, the same airframe with 160 hp at 2450 lb, is
  published with a Vy of 79 KIAS, where more power and weight should
  make the 172S's faster, not slower.
- It stalls at 52 KEAS flaps up (handbook 53 KCAS) and 50 KEAS with full
  flap (handbook 48 KCAS): Vr is 1.13 times the first, the approach 1.26
  to 1.43 times the second.
- At full throttle at 8,500 ft it flies 122 KTAS, 2 % short of the
  handbook's 124 at 75 % power.
- Its top speed level at sea level is 130 KEAS, well under Vne, 160 KCAS.
  The model has no structure, so nothing else holds it to Vne.

## Reference data

`reference/` has the handbook's Section 5 tables (airspeed calibration,
stall speeds, short field takeoff at three weights, rate of climb, time
fuel and distance to climb, cruise, short field landing), the maximum
glide line, airspeed limitations, weights, loading arms and centre of
gravity limits: 443 rows. The range and endurance profiles (Figures 5-9
and 5-10) are charts and were not digitised.

The tables came from the text layer of the PDF, which is a clean digital
original. They pass 28 cross-checks against figures the handbook quotes
elsewhere: its specification page and its worked examples.

The handbook's sample loading problem prints a baggage moment that fits
an arm of 82 in, not the 95 in of its own loading diagram; it is
transcribed as printed, with a note.

## Flight model

`flight.json` is built from `[aero]` in `airframe.toml` (16 wing strips,
8 on the tailplane, 4 on the fin, the fuselage, gear and struts as
bodies, the propeller) and from `flight.toml`. What the model is, and
its limits, are in the repository's README and `sim/src/aero.rs`.

Estimated in `[aero]`, in no source we hold: the tailplane's incidence
(-3 degrees), the propeller blade's planform, the fin's effective aspect
ratio.

    bazelisk run //assets/aircraft/c172sp:flight_fit -- --report   # every check, as below
    bazelisk run //assets/aircraft/c172sp:flight_fit               # fit again

### Fitted to the handbook

Thirteen parameters of `flight.toml` are fitted to 51 of the handbook's
figures, and the result is tested against 299 (`handbook.rs`). The sum of
squared mismatches, counted in tolerances, went from 220 to 5.

| Parameter | Start | Fitted | Range |
|---|---|---|---|
| Wing section: angle at which half the flow has separated, rad | 0.30 | 0.316 | 0.27 to 0.34 |
| Flap effectiveness, of thin-aerofoil theory | 1.0 | 0.79 | 0.7 to 1.3 |
| Flap: shift of the stall per shift of zero lift | 0.4 | 0.10 | 0.1 to 0.7 (**at the end**) |
| Drag of bodies, scale | 1.0 | 1.10 | 0.7 to 2.0 |
| Wing section: growth of drag with lift | 0.0055 | 0.033 | 0.003 to 0.035 |
| Propeller: pitch line to zero-lift line, rad | 0.06 | 0.088 | 0 to 0.14 |
| Propeller: chord scale | 1.0 | 0.99 | 0.7 to 1.4 |
| Propeller section: minimum drag | 0.008 | 0.013 | 0.006 to 0.025 |
| Engine: friction fraction | 0.14 | 0.08 | 0.08 to 0.22 (**at the end**) |
| Engine: temperature exponent | 0.75 | 0.68 | 0.5 to 1.2 |
| Engine: ram recovery | 0.6 | 0.2 | 0.2 to 1.0 (**at the end**) |
| Engine: fuel per indicated work, kg/J | 6.5e-8 | 6.98e-8 | 5.5e-8 to 8e-8 |
| Main wheel brake friction | 0.4 | 0.40 | 0.25 to 0.7 |

A sample of the outcome:

| Figure | Handbook | Simulated | Tolerance |
|---|---|---|---|
| Static RPM at full throttle | 2300 to 2400 | 2349 | the range |
| Stall, flaps up, C.G. forward / aft, KCAS | 53 / 53 | 52.6 / 51.3 | 2.65 |
| Stall, flaps 10 | 51 / 50 | 51.4 / 50.5 | 2.5 |
| Stall, flaps 30 | 48 / 48 | 48.8 / 48.4 | 2.4 |
| Rate of climb, sea level, 20 C, ft/min | 710 | 756 | 71 |
| Rate of climb, 8000 ft, 20 C | 345 | 329 | 40 |
| Rate of climb, 12000 ft, 20 C | 135 | 126 | 40 |
| Cruise, 2000 ft, 2400 RPM: KTAS / % BHP / gal/h | 110 / 64 / 9.0 | 108.7 / 63.8 / 8.94 | 4.4 / 5 / 0.72 |
| Cruise, 8000 ft, 2500 RPM | 112 / 61 / 8.6 | 112.5 / 61.9 / 8.69 | 4.5 / 5 / 0.69 |
| Cruise, 12000 ft, 2400 RPM | 102 / 49 / 7.1 | 103.4 / 51.2 / 7.30 | 4.1 / 5 / 0.57 |
| Maximum speed at sea level, KTAS | 126 | 129.6 | 5.0 |
| Glide ratio at 68 KIAS, engine dead | 9.1 | 10.2 | 1.4 (finding) |
| Take-off, 2550 lb, sea level, 20 C: roll / over 50 ft, ft | 995 / 1690 | 1026 / 1611 | 149 / 169 |
| Take-off, 2550 lb, 8000 ft, 20 C | 2120 / 3880 | 2588 / 3563 | 636 (finding) / 388 |
| Take-off, 2200 lb, sea level, 20 C | 705 / 1205 | 693 / 1207 | 106 / 121 |
| Landing, sea level, 20 C: roll / over 50 ft, ft | 585 / 1350 | 619 / 1275 | 88 / 135 |
| Landing, 8000 ft, 20 C | 790 / 1670 | 862 / 1490 | 119 / 251 (finding) |

### Findings

Where the fitted model cannot meet the handbook within the tolerances
first set, or a parameter ends at the end of its range. Each is marked
FINDING in `handbook.rs` with the tolerance it is held to instead.

- **Take-off ground roll at 8000 ft** is up to 27 % long at 2550 and
  2400 lb (held to 30 %), though the distance over the obstacle is
  within 10 %. The model has too little thrust at low speed in thin air.
- **Landing distance over 50 ft at 4000 ft and above** is up to 13 %
  short (held to 15 %): the flare is flown shorter than the handbook's.
- **The glide** with the engine dead is 12 % flatter than the handbook's
  (held to 15 %) and flattest 6 knots faster (held to 12 %), with the
  section's drag growth near the top of its range, which is a span
  efficiency of about 0.65. Either the windmilling propeller drags more
  than the model's or the airframe's drag at lift is higher still.
- **Cruise at 10000 ft and 2700 RPM** on a cold day: the engine is up to
  100 RPM and 6 points of power short of the handbook's (held to 7).
- **Engine friction and ram recovery end at the bottom of their ranges**:
  the handbook's power holds up with altitude better than the engine
  model's, the same thing the first and fourth findings say.
- **The flap's stall shift ends at the bottom of its range**: the flaps
  add most of their lift increment as maximum lift.
- **Lift-off speed.** The handbook lifts off at 51 KIAS (57.6 KCAS) at
  2550 lb. The model's tail skid touches at 8.2 degrees of pitch, where
  it flies off at about 60 KCAS. Either the real aircraft has more tail
  clearance than `airframe.toml`'s three-view measurements give, or
  more lift at that attitude. The ground roll comes out right all the
  same: flown from the keyboard with the handbook's technique
  (`//session:takeoff_test`, rotating at 53.6 KCAS to 8 degrees), the
  model rolls 943 ft against the handbook's 960 and lifts off at 61.9
  KCAS (about 57 KIAS), 7.6 degrees nose up.
- **The elevator is half again as powerful as the published
  derivatives** (`handling_test.rs`). It has to be to stall the aircraft
  with full flap at the forward limit, as the real one can. A tailplane
  set at more negative incidence than the -3 degrees assumed would do
  the same with a weaker elevator; no source we hold gives the setting.
- **With the fuel cut off and the throttle closed the propeller stops**
  at glide speed in the model; real ones usually keep turning. The glide
  check is flown with the throttle open, where it windmills at about
  980 RPM.

### Handling

`handling_test.rs`. Each set of derivatives is compared at its own
centre of gravity, measured stick fixed with power on.

- **Against flight.** Clarke and Shane identified the longitudinal
  derivatives of a 172M from flight (University of Kansas, KU-FRL-407-7,
  1982, table 6.3; NASA Langley's own flight figures on the same lines
  in its figure 6.17). At their 2158 lb and 24.3 % MAC, in cruise:
  CL_alpha 5.43 against 4.48 measured, within 30 %. FINDING: Cm_alpha
  -1.55 against -0.51 (+203 %), Cm_elevator -2.04 against -0.985
  (+107 %), Cm_q -14.5 against -18.5 (-21 %). The tail is three times
  as stiff in pitch as the real one, its elevator twice as strong,
  though its pitch damping is a little weak: the tail's lift follows the
  aircraft's angle of attack too closely, not its own too strongly.
- **Against handbook estimates.** The LaRCsim Cessna 172 linear model
  (Scott and Selig, UIUC; Roskam's figures, for 25 % MAC): ten of
  sixteen within 30 %. FINDING: Cm_alpha +74 %, CL_elevator +62 %,
  Cm_elevator +60 %, and the fin's side force (+39 %), weathercock
  stability (+68 %) and rudder power (+53 %).

Where the pitch gap is, at Langley's loading (838 kg, 28.8 % MAC,
cruise), Cm_alpha per radian taken apart (`//flightlab:derivatives`,
stick fixed), beside a handbook build-up and the full-scale tunnel test
of a high-wing single of the same kind (Greer, Shivers, Fink and Carter,
NASA TN D-7149, 1973: a heavier airplane, not a 172):

| | flight (Langley) | tunnel (TN D-7149) | handbook | model |
|---|---|---|---|---|
| wing | | | +0.18 (ac at 25 %) | +0.04 (ac 28.0 %, its lift tilting at the high wing's metre of height) |
| fuselage and bodies | | | +0.18 (Multhopp) | +0.39 (Munk) |
| wing and body | | +0.46 (tail off, ac 18 %) | +0.36 | +0.43 |
| tail | | about -1.47 (q_t/q 1.0, dε/dα 0.18) | -1.56 (a_t 3.47, dε/dα 0.31) | -1.69 (a_t 3.83, dε/dα 0.32) |
| total | -0.678 (np 42 %) | about -1.0 (np 51 %) | -1.20 (np 51 %) | -1.26 (np 52 %) |
| Cm_elevator | -1.18 | -1.72 | | -2.00 |

The model is the handbook's within 5 % and the tunnel's within a
quarter; flight is the outlier, its neutral point 9 % of the chord ahead
of both (and Clarke and Shane's 15 %). No term of the model differs
from its handbook value enough to explain flight, and the model's
departures from the handbook partly cancel; making them the handbook's
would stiffen it. What flight has that these do not: cruise power,
Cm_alpha_dot held at -4 in the fit, the alpha vane's upwash correction,
and a tailcone that bends.

Each finding is held at the gap it had when found, so that it cannot
grow unseen. Before they were compared at their own centres of gravity,
these were taken at the reference loading, 30.8 % MAC, against figures
for 25 %, which hid most of the pitch gap.

No flight-test measurement of the 172's modes was
found, so these are checked against textbook approximations and are
unverified against the aircraft: short period dead beat; phugoid 31 s
with a damping ratio of 0.10 (Lanchester: 26 s and 0.08); Dutch roll
1.9 s and 0.25; a full turn of the wheel's roll 63 degrees a second at 110 knots
(p b / 2V = 0.106); spiral doubling in about 100 s. A power-off stall
breaks at 18 degrees of angle of attack with the stick short of its stop,
and recovers in under half a second with the stick forward; held in, a
wing drops. Crossed controls in a turn roll it over into the start of a
spin, which opposite rudder and forward stick stop.

### Controls

`controls_test.rs`; `[controls]` in `flight.toml` (`sim/src/controls.rs`
has the model). Cables, a push-pull tube and bell cranks from a control
wheel and pedals, all reversible, with balance weights on the elevators
and no bobweight or downspring (the maintenance manual, 27-30-00). The
pilot applies at most 75 lbf of pull, 50 to turn the wheel and 150 on a
pedal (14 CFR 23.143(c), a wheel with both hands).

| | Published | Estimated |
|---|---|---|
| Elevator | Ch_alpha -0.295, Ch_delta -0.59 (Nurohman, Arifianto and Barecasco, 2018, table 1, the 172S's reference data; their own Roskam-method figures -0.283 and -0.566); travel 28 up, 23 down | the tab's Ch_tab; the wheel's travel, 13 in, the middle of the 12 to 14 owners measure on Cessna singles (no document gives it: the maintenance manual sets the elevator's stops and keeps the yoke off the panel and the firewall) |
| Ailerons | Ch_alpha -0.05, Ch_delta -0.1 (the same table); travel 20 up, 15 down | the wheel's turn, 0.13 m at the rim |
| Rudder | travel | Ch_alpha -0.15, Ch_delta -0.35; the pedals' 0.09 m |

Before these were found the elevator's Ch_alpha was -0.0584, a fifth of
the real one, and the wheel's travel had been stretched to 0.38 m to make
up for it.

**Finding.** With these, a pull takes 17 lbf a g at the manoeuvring speed
and 15 at 120 KEAS: more than the 9.1 lbf/g 23.155 asks, less than
Kolano's "more than 20" for the 172 (AOPA, 1999) and the 19 to 35 NASA
measured on other light aircraft with wheels (TN D-3726). The force side
is published or measured; what is not is the elevator's power, half
again as strong as published (Handling, below), so a g takes less of the
elevator and less force. With the published power it would be about 25.
A full pull reaches 3.7 g at the manoeuvring speed, where the wing stalls
at the limit load, and 5.5 g at Vne, where without the forces it reached
8 g at 140 KEAS. A full turn of the wheel takes the ailerons to their
stops at any speed: 33 degrees a second at 60 KEAS, 60 at 100, 95 at Vne.
A full pedal holds 13 degrees of sideslip at 60 KEAS and 12 at Vne.
Trimmed at 100 KEAS it takes 4.1 lbf of pull to fly at 80 and 5.5 of
push at 125, as 14 CFR 23.173 asks; a pull held and trimmed out, the
stick let go, it holds its speed.

### Rigging

`lateral_test.rs`, `rigging.rs`. Built straight, the airplane needed
right rudder and a little aileron in every condition, as an unrigged one
would: in cruise at 6000 ft and 2600 RPM, with the controls centred and
no sideslip, the engine's torque rolls it left by 357 N m, the
slipstream's swirl rolls it back right by 227 N m (an upwash on the left
wing, a downwash on the right) and yaws it left by 851 N m on the fin,
the P-factor yaws it left by 31 N m, and the elevator tab on the right
side only rolls and yaws it a little to the right. The yaw made a
sideslip, the dihedral turned that into a roll to the left, and the
spiral took it from there: hands off it was at 50 degrees of bank within
a minute. A 172 is rigged for that with the ground adjustable tab on the
rudder, and a wing heavy with the eccentric bushings at the wings' rear
spars. `flight_rig` sets them for no force on the wheel or pedals: the
tab 1.9 degrees trailing edge left and the right wing's incidence 0.08
degrees above the left's (each 0.04 degrees); after it, the airplane at
the rigging condition holds its wings within a degree and its heading
within five for five minutes, hands off. At full power at 74 KIAS it wants 2.3 degrees of right rudder,
and without it rolls left at about 2 degrees a second.

### Gear

The gear springs start where the model's wheels hang with no weight on
them (`[gear.unloaded]` in `airframe.toml`: the nose strut 3 in out, the
main legs 2 degrees down) and are as stiff as it takes to carry 2550 lb
at the drawn height, which makes 32.7 kN/m at the nose and 134 kN/m at
each main wheel. Both extension limits are estimates, so the stiffnesses
are too; what is exact is that the parked aircraft stands level on the
three-view's ground line, which `flight_test.rs` checks against the built
model.

The pilot's eye point (`[cabin.pilot_eye]`) is an estimate: the front
seat's published arm, with a typical height and offset. The model has no
cabin interior.
