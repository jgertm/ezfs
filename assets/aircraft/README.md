# Aircraft

Each directory defines one aircraft. Bazel builds its geometry, flight model, previews, and validation tests from the files below.
The [fleet target](BUILD.bazel) `//assets/aircraft:aircraft` lists the aircraft that the build offers. Its first aircraft is the default.
Each aircraft directory has a README. Use one as an example.

| File | Contents |
|---|---|
| `airframe.toml` | Source dimensions, coordinate system, loading stations, parts, limits, checks, and aerodynamic geometry |
| `model.py` | The `build(airframe)` function for the visual model |
| `flight.toml` | Mass properties, aerodynamic coefficients, engine, gear, and permitted fit ranges |
| `reference/*.toml` | Published values, source units, conditions, and citations |
| `recordings.toml` | Times in public recordings for the [sound comparison](../../sound/README.md) |
| `handbook.rs` | Scripted measurements, independent references, and tolerances |
| `BUILD.bazel` | Targets for the model, reference data, flight data, previews, and tests |

## Frames and units

| Frame | Positive axes | Origin | Units |
|---|---|---|---|
| Station | Aft, right, up | Manufacturer's datum | Published units |
| Model | Right, up, aft | Manufacturer's datum | Metres and radians |
| Body | Forward, right, down | Reference centre of gravity | Metres and radians |

FS is fuselage station. BL is butt line. WL is waterline.
After conversion to metres, the model position is `(BL, WL, FS)`.
For a centre of gravity on the centreline, the body position is `(FS_cg - FS, BL, WL_cg - WL)`.
The model datum stays fixed when the aircraft load changes.

## Model file

The output is one binary glTF 2.0 file. The root node has the aircraft identifier.
Its `extras.aircraft` record gives the coordinate system, reference mass and centre of gravity, ground height, and ground pitch.
Use the [Blender description format](../../tools/blender/ezfs_blender/description.py) for mesh and articulation records.

Give each moving part a named node and a pivot. Parent related parts to preserve their relative motion.
The names of the nodes also tell the simulator which node breaks off with which part. For the names, see [breaking.rs](../../app/src/breaking.rs).
Put a marking on the wing in the node of the wing. If it is in the fuselage, it stays in the air when the wing breaks off.
Give each articulation an input, axis, limits, and units. Use the manufacturer's published travel.
A node with an unknown input stays in its model pose.
The [pose implementation](../../model/src/lib.rs) and the [model check](../../tools/aircraft/check_model.py) specify the supported representations.

### Moving parts

- Positive elevator and elevator trim move the trailing edge down. Positive aileron gives right roll. Positive rudder moves the trailing edge left.
- Flap travel runs from zero to one. Spoilers use the signed roll input with one-sided travel.
- Gear uses zero for down and locked and one for up. Doors close at both ends of the gear travel.
- A slat uses zero for retracted and one for extended. Its `moves` starts with `forward`.
- A radiator flap uses zero for shut and one for open.
- An airbrake uses zero for retracted and one for extended. The nose wheel uses a fraction of its steering travel.
- Propeller and wheel inputs use radians. Wheel radius, ground height, and ground pitch determine the rotation for a distance travelled.

## Type designators

Put the type designator of ICAO Doc 8643 in `icao_type`. The menu shows it, and a recorded flight finds its aircraft by it.
Put the designators of other variants of the same aircraft in `icao_types_like`. Do not list a different aircraft there.

## Speeds for the pilot

Put speed values, units, configuration, conditions, and sources in the airframe speed records.
Keep indicated, calibrated, and equivalent airspeed distinct. Use the aircraft's calibration table when a reference needs a conversion.
Declare independent comparisons in the records. Identify estimates and explain their basis.
The [speed checks](../../tools/aircraft/model_speeds.rs) compare the displayed values with the flight model.

## Cockpit panel

The `[panel]` record of the airframe file places the cockpit panel that the [overlay](../../app/src/instruments.rs) draws.
The build copies these records into the [list of aircraft](../../tools/aircraft/manifest.py). An aircraft without the record has no drawn panel.

| Field | Contents |
|---|---|
| `kind` | A `PanelKind` of the overlay in snake case. It selects the instruments. |
| `size` | Width and height in panel pixels |
| `centre` | The panel centre in the model frame, in metres |
| `scale` | Metres for each panel pixel |
| `attitude.eye` | The pilot eye point in the model frame, in metres. The model check compares it with the model. |
| `attitude.centre`, `attitude.radius` | The attitude indicator face in panel pixels |
| `transport` | The marks of the kind `transport`: the greatest `airspeed` in knots and `mach`, the `fan` speed in percent at the rated speed, its `fan_limit`, and the capacity of the left, centre, and right `tanks` in kilograms |
| `helicopter`, `metric_fighter` | The marks of the kind with the same name, by the names in `MARKS` of [manifest.py](../../tools/aircraft/manifest.py) |
| `airspeed.white`, `airspeed.green` | The flap range and the normal range of a `six_pack` or a `light_glass` in KIAS. The dial of a `six_pack` ends at 200. |
| `airspeed.red` | The never-exceed speed of the same kinds in KIAS. The yellow arc goes from the green arc to it. |

Each kind has fixed dial ranges. All markings except those of the records above are also fixed.
Use a kind again only if its ranges and markings agree with the aircraft.
Add a `PanelKind` and its draw code for a new set of instruments. A kind without an attitude indicator needs a record in `MARKS`.

## Airframe records

| Record | Required information |
|---|---|
| `home_airport` | The airport where the aircraft starts if the player chooses none, by its location indicator. Without it, the aircraft starts at Palo Alto. |
| `[loading]` | Source, basis, named balance envelopes, and one reference load per station |
| `[loading.empty]` | Empty weight, longitudinal moment, and waterline with unusable fuel and oil |
| `[[loading.station]]` | Name, FS, WL, load limit, and optional unit conversion. Use BL for paired stations. Use `tank` for a fuel tank: its `engine` and its `low` warning. Use `sides` to name a tank in each wing. |
| `[[loading.limit]]` | Combined weight limit for named stations |
| `[parts.<node>]` | One record per moving node. Set the kind, control, sign, positive motion, travel, and source. |
| `[checks.ground]` | Waterline, ground-contact nodes, and optional station and pitch for the ground plane |
| `[[checks.dimension]]` | Measured nodes, axis or plane, measurement, and expected value or range |
| `[[checks.hidden]]` | Pose, viewer side, and groups of inner and outer nodes |
| `[[checks.covers]]` | Nodes for each surface, axis, side, and minimum margin |
| `[[flight_check]]` | A value in the flight model and its independent airframe reference |
| `[[aero.surface]]` | Section key, span axis, stations, strips, controls, and symmetry |
| `[[aero.body]]` | Cross-sections or projected areas for a drag body. Identify retractable parts. |
| `[aero.propeller]` | Hub, diameter, blade count, pitch, rotation, section geometry, and shaft angles. Omit it for a jet. |
| `[aero.helicopter]` | The records `main` and `tail`: hub, diameter, blade count, blade chords, and twist. Omit the propeller and the jets. |
| `[[aero.jet]]` | Intake, nozzle, and engine angles. Use `mirror` for a pair. The flight model gives the engine in `[jet]`. |

Give the published limits of the airframe in the `[structure]` record of `flight.toml`. See [`Structure`](../../sim/src/structure.rs).
Without it, no load breaks the aircraft.

Give in `[pilot] bears` how much more load the pilot bears than a relaxed person, g: for a g-suit and for the straining manoeuvre.
See [the pilot's eyes](../../session/README.md#the-pilots-eyes). Without it, the pilot is relaxed.

Give each position of the flap lever in `[[flap_positions]]`, with the name from the handbook. [The test](../../session/tests/flaps.rs) lists them for the fleet.

The loading record supports up to eight stations. Its reference mass must match within 0.05 kg.
The reference centre of gravity must match within 1 mm.
Give envelope points in order of increasing weight. The last point sets the category weight limit.

Use `hinge`, `slide`, or `spin` for the part kind. The rest position must lie between the travel limits.
Give the travel in degrees for a `hinge` and in metres for a `slide`.
Describe motion with a point and a direction. For example, `["aft", "down"]` means that the trailing edge moves down.
Define the pivot and axis in the geometry. Check the resulting motion against the part record.

Each lifting-surface station gives leading-edge FS, BL, WL, chord, and incidence.
Use degrees for station incidence. Order stations from root to tip.
Use `mirror` for a symmetric surface. Align strip boundaries with control boundaries where possible.
Use a maximum of 32 strips for the aircraft and three controls for each strip.
Make each strip at least a third of its chord wide. Narrower strips make the lifting line unsteady.
Use almost equal strip widths on the two sides of each flap end. A narrow strip there stalls abruptly.
Specify propeller rotation as seen from behind. Use radius and chord fractions for blade sections.
Give a variable-pitch blade the `pitch` for which it is twisted.
Then use `turn` for the angle in degrees from there to the low pitch stop.

Fit the `[jet]` record to published thrust at several speeds and temperatures, and to the fuel flow. See [the cycle](../../sim/src/jet.rs).
The thrust of an installed engine is less than its rating on a test bed. Fit the intake loss to the difference.

Give a turbofan in `[turbofan]` instead. Fit it to the certified thrust and fuel flow. See [its cycle](../../sim/src/turbofan.rs).

### Slats that the air opens

- Use the `slat` input as for a transport aircraft. Give `[free_slats]` in place of `slats`.
- Give the angles at the nose where a slat leaves the wing and where it is fully out. See [`FreeSlats`](../../sim/src/aircraft.rs).
- Fit these angles to the published speed at which the slats open. Keep a second speed out of the fit, with the flaps down.
- Give ailerons that go down with the flaps an `aileron_droop`, rad, with the flaps up and down.

### Radiator flaps

- Give a radiator body a `cooling` record. See [`Cooling`](../../sim/src/aircraft.rs).
- Give the dynamic pressure at which the rated power needs the open flap, the opening when shut, and the drag that the open flap adds.
- Fit the drag to the climb and to the level speed together.

### Transport aircraft

- Give the slats for each flap position in `slats`.
- Use the `slat` input for a leading-edge device. Give its delay of the stall as `stall_delay` in `[flaps.slat]`.
- Give the chord that a slat or a flap adds, and the deflection where it is all out, as `area`.
- Use `flight_spoiler` for the panels that also roll the aircraft, and `ground_spoiler` for the others. Give `airbrake_flight`.
- For a stabiliser that moves for trim, use the `elevator_trim` input with a chord fraction of one.
- Give the decelerations of the autobrake in `autobrake`, the nose wheel's `tiller`, and the `landing_mass` in `[structure]`.

### Helicopters

The simulation reads the records of [helicopter.rs](../../sim/src/helicopter.rs). No code names a type.

- Give the blade angles at the stops of each control in `[rotor.rigging]` and `[tail_rotor]`. Give the angle at which the hub meets the mast in `[rotor.stop]`.
- Give the gears between the engine and the rotors in `[drive]`.
- Give the sections, the inertias, the rotor speed limits, the governor, and the correlator in the `[helicopter]` records of `flight.toml`.
- Give each skid two `[[contacts]]` with `skid = true`.
- Give the marks of the dials in `[panel.helicopter]`, and use the panel kind `helicopter`.
- Give each rotor a record in the `rotors` list of `[sound]`.
- Set `pilot_gaze` in the model record if the pilot must look below the nose to see the panel.

A tandem, a coaxial rotor, a turbine engine, and a hub without a hinge at the shaft need new code.

### Fast aircraft

Use a section with `model = "transonic"` for an aircraft that flies above Mach 0.6. See [the section models](../../sim/src/section.rs).
Give the stall angles at four Mach numbers in `stall_mach`. Take them from the buffet limit in the flight manual.
Give the drag of the sections and the fuselage for a Reynolds number of 10 million. The model scales the friction from there.
Give the fuselage a `wave` record in `[bodies]` for the wave drag of the complete aircraft. See [`Wave`](../../sim/src/aircraft.rs).
Give a control its `reversal` pressure in `[flaps]` if the elastic wing decreases its effect at high speed.
Use the `powered` drive for hydraulic controls. Give the spring, the trim, and the bobweight. See [`Powered`](../../sim/src/controls.rs).
Compare the lateral derivatives with wind-tunnel data if a report exists. Set `sidewash` in `[aero]` only from such data.

## Armaments

An armament is one of the sets of weapons that an aircraft can carry. The aircraft carries one at a time.
The first in the airframe file is the default. In Air Combat, the first with guns is the default. The Aircraft menu shows a row for the armament if there is more than one.
An aircraft with no guns in any armament cannot play [Air Combat](../../combat/README.md).
[armament.rs](../../sim/src/armament.rs) gives the units and the meaning of each value.

| Record | File | Required information |
|---|---|---|
| `[[armament]]` | `airframe.toml` | `id`, name on the display, mass with ammunition, its position, and the position of each muzzle |
| `[gunsight]` | `airframe.toml` | A point of the sight line |
| `[guns.<id>]` | `flight.toml` | Lowest and highest rate of one gun, jitter, delay of the first shot, dispersion, convergence distance, useful range, and tracer ratio |
| `[second_guns.<id>]`, `second_muzzles` | `flight.toml`, `airframe.toml` | The same for guns of a second kind on the same trigger. The sight is for the first kind. |
| `[guns.<id>.round]` | `flight.toml` | Mass, calibre, muzzle velocity, damage, burst energy, and drag coefficient by Mach number |

Do not include the mass of an armament in the empty weight. The simulation adds the mass of the armament that the aircraft carries.
An armament without `muzzles` has no guns.
Give each armament a part of its own in `model.py`, with its `id` in the `armament` field. The simulator draws the part only with that armament.
Put the sources in comments beside the values. Identify estimates.

## Cockpit view

The cockpit view leaves out the posts, the roof, the overhead panel, the upper half of the rear wall, and the lining of these parts.
It does so straight ahead and with the head turned. The user decided this. It is a deliberate difference from the real view.
The view keeps the panel, the glare shield, the lining below the sill, the nose, the wings, and the tail.
The aircraft looks the same from outside. The parts that the view leaves out still cast their shadow.

Put these parts in one node with the name `cabin_top`. Set `outside_only` to true for the part in `model.py`. The simulator reads the field from the node.
Make the part below the sill a closed shell with a flat top edge, because the pilot sees this edge.
Close the tailcone behind the cabin with a deck inside the skin. Without the deck, the tail stands apart from the cabin.
The [cabin of a light aircraft](../../tools/blender/ezfs_blender/light_aircraft.py) does this if `CABIN` has `deck_end`.
Put `floor` above the wing at the cabin walls too, because the dihedral lifts the wing there.

The Cessna 172S, the F4U-1D, the T-38A, and the PC-21 do not use this field. Their views have the posts, the roof, or the canopy frame.

## Reference data

Use `reference/documents.toml` for each source URL and checksum.
A table identifies its document, page, figure, units, conditions, independent columns, and data rows.
Preserve source units in column names. Preserve blank cells as missing observations.
Use cited value groups for individual figures. Use cross-checks for independent totals or worked examples.
See the [reference validator](../../tools/aircraft/check_reference.py) for the accepted fields.

## Add an aircraft

1. Create a directory under `assets/aircraft/` with a lowercase aircraft identifier.
2. Record the manufacturer's flight manual, maintenance drawings, and type certificate data sheets.
3. Establish the datum from a named frame and an independent published arm.
4. Check the drawing scale against published dimensions in each view and along each axis. A scan can have different scales.
5. Record the uncertainty of each measured dimension.
6. Define the loading stations, moving parts, reference geometry, and checks in `airframe.toml`.
7. Build the visual model from the measured cross-sections and planforms. Fit smooth curves to a trace. Do not put the skin through each measured point.
8. Define the flight model in `flight.toml` with SI units and body axes.
9. List each control in the cockpit from the flight manual. Include the trim of each axis.
10. Give each aileron or rudder trim in the cockpit a `cockpit` range in `[lateral_trim]`. Without it, the pilot cannot move the trim.
    For a yaw damper, add `[lateral_trim.rudder.damper]`. Give the washout time, s, and six gains against the impact pressure, Pa.
    For a supercharged engine, add `[engine.supercharger]` and `[engine.enrichment]` from its flight chart. Give the propeller a `thickness` if its tips pass Mach 0.8.
11. Enter the independent reference data with its conditions and citations.
12. Implement the comparisons in `handbook.rs`.
13. Declare the aircraft targets with the [build macros](aircraft.bzl).
14. Add the `[panel]` record to `airframe.toml`.
15. Fit the [sound](#fit-the-sound) to recordings of the aircraft.
16. Set the [take-off flaps and trim](#take-off-flaps-and-trim).
17. Leave the posts and the roof out of the [cockpit view](#cockpit-view). Check the pilot's [eye point](#check-the-view-of-the-pilot) against a published drawing.
18. Add the aircraft to the [fleet list](fleet.bzl).
19. Add a cruise and a climb to the [autopilot test](../../session/tests/autopilot.rs). Add the never-exceed speed there.
20. Document estimates, unmodeled features, and deviations from the references.
21. Make the [sound film](../../sound/README.md#compare-with-recordings) `by_turns.mp4` with the sound comparison.
22. Show the sound film to the user. Get the approval of the user before the merge.
23. Show the user a film of the aircraft in the simulator, from outside and from the cockpit, before the merge.

Steps 16, 17, and 21 to 23 are required for each new aircraft. A person must see and hear the aircraft, because the tests do not find each error.

The fleet target supplies the aircraft to the page, the sites, and the fleet tests. Do not list the aircraft in another package, except in a test with cases for each aircraft.

### Take-off flaps and trim

An aircraft starts on a runway with the flaps and the trims of `[takeoff_trim]` in `flight.toml`.
`flaps` is the name of a position of the flap lever. The trims have the scale of the trim controls, from -1 to 1.
`pitch` is positive nose up, `roll` right wing down, and `yaw` nose right.
Each aircraft must have the table, with a correct flap position. It must have `roll` and `yaw` only if the cockpit has these trims. If not, the build fails.

1. Find the flap position and the trim for the take-off in the flight manual. Write their source above the table.
2. Convert the angle of a tab with its travel. Compare the result with the manual in `flight_test.rs`.
3. If no setting is published, write zeros. The [take-off trim test](../../session/tests/takeoff_trim.rs) then gives the trims for the least pilot force.
4. Write these trims in the file. Write above the table that they are computed.
5. If the setting is published, add the aircraft to `PUBLISHED` in the test.
6. Run `bazelisk test //session:takeoff_trim_test --test_arg=--nocapture --test_output=all`. Read the forces and the flight without the pilot.
7. Release the controls at the lift-off speed and at the climb speed, with the take-off flaps and full power. The [F4U test](f4u/controls_test.rs) is an example.
8. Confirm that the trims almost balance the aircraft. If they do not, write the reason in the README of the aircraft.
9. Show the user the take-off flaps, the trims, and their sources at the hand-over.

### Check the view of the pilot

1. Find a published drawing or a photograph of the cockpit with dimensions.
2. Compare the pilot's eye point with the drawing in each axis: along, across, and up.
3. Confirm that nothing above the glare shield covers the view, straight ahead and with the head turned.
4. Look to each side, up, and aft, by day and at night. Confirm that no hole, back face, or cut edge shows where the parts were.
5. If the drawing gives the angles of the view down, add them to `COCKPIT_VIEW_ARGS` in [BUILD.bazel](BUILD.bazel).
6. Run `bazelisk test //assets/aircraft:<id>_cockpit_view_test --test_output=all`.
7. Read the share of the picture that the airframe covers. Compare it with the other aircraft.
8. Tell the user the share, the differences, and the source of the drawing.

### Smooth skin

Find each crease, step, and fillet of the real aircraft in drawings and photographs. Keep them in the model.
Apply these rules to the skin between them.

- Fit each long curve with a small number of knots. Record the error of the fit in each view.
- Smooth measured points within the error of the measurement (`fair_curve`). Give the skin the normals of the smooth surface.
- Where the outline has a corner, use a separate surface on each side. One curve through the corner makes waves. The canopy of the PC-21 is an example.
- Add a wing fillet only if the aircraft has one. Take its size and its shape at the edges from the sources.
- Where the real skin is continuous across a joint of the mesh, use the same points and normals on both sides.
- Keep separate normals at a real crease. Mirror the normals with the points.
- Move each row of mesh points slowly around the body from station to station. Skewed faces show ripples on a smooth surface.
- Count the changes of curvature sign along the skin in a test. Set the limit from the real shape. See the [fuselage test](pc21/fuselage_test.py) of the PC-21.

### Sources and estimates

Use published dimensions before measurements from a three-view drawing.
Check whether each view shows the ground attitude or a level reference.
Check whether the drawing shows the wheels with the struts extended or under load. A trailing arm also moves the wheel aft under load.
Find which of the two conditions the published wheel base gives.
A three-view can show a tricycle aircraft nose up. Compare it with a figure that has level stations or waterlines.
Turn the drawing until the published stations agree. Then measure the surface incidences as a check.
Look for a sharper edition of the same drawing. A later manual can contain it as line art.
Compare the outline of a round part, such as a tyre, with a circle to find a squashed view.
Check service manuals of earlier variants for wing twist and tail incidence.
The Blender renders show the aircraft on its wheels. Compare a drawing with a level projection of the model.
Read each sheet of the drawing for frame sections, aerofoil sections, written angles and detail photographs before you estimate a shape.
Find the point from which each dimension in a chain is measured.
Add the extents of a propeller blade in two views to find its chord. One view shows only a part of it.
Look for flight tests of related variants. They can give control travel, surface incidence, and stability.
Look for articles by test pilots. They can give the power schedule, the stick forces, and the speeds of the take-off and approach.
Use the power rating that the source or the type certificate gives for each condition. A climb rating can be below the maximum power.
Refer the engine speed and the governor speed to the propeller shaft. Take the gear ratio from a source.
If one lever works the throttle and the propeller, give the `cruise` of the governor: its speed, and the lever position at which the speed starts to rise.
Preserve conflicting published figures with their sources. Identify the value the model uses and explain the choice.
Estimate missing parameters for this aircraft. Keep reusable tools independent of aircraft names.

### Fit the sound

1. Find recordings at idle and at full power, from outside and from the cockpit.
2. Listen to each full clip. Reject a clip with speech, wind, handling noise, silence, or a change of power.
3. Enter each clip in `recordings.toml` with its source and its times. Add its video to `videos` in `BUILD.bazel`.
4. Calculate the propeller speed from the tones of the recording. Enter it as `speed`.
5. Enter the loudness from published noise levels. The level of a recording has no meaning.
6. Fit the `[sound]` table in this sequence: tones, balance of the frequencies, rumble, hiss, [rhythm at idle](../../sound/README.md#the-rhythm-of-an-idle).
7. Listen to the [comparison](../../sound/README.md#compare-with-recordings) after each step. Change one thing at a time.
8. Set the [`recording_level`](../../sound/README.md#the-level-in-the-game). Add the aircraft to `no_aircraft_is_lost_beside_another` in `sound/tests/synth.rs`.

Two aircraft of one type can have different sounds. Do not calculate a mean of two recordings.
If a shared constant does not agree with this aircraft, give the aircraft its own value.

## Acceptance checks

- Integrate the measured planform and compare its area with the published wing area.
- Check overall dimensions, symmetry, hinge positions, wheel clearance, ground attitude, and the thrust line.
- Measure the published length along the ground for an aircraft that stands nose up. Use the `ground_length` measure.
- List the half width of the fuselage along several waterlines. Look for a dent or a step where the top climbs into the windshield.
- Compare front, side, top, and quarter views with the manufacturer's drawings. Inspect the canopy, fillets, panel openings, and joints at close range.
- Inspect the [comparison pictures](../../comparisons/README.md#draw-the-pictures) from the simulator. Metal looks brighter there than in the Blender renders.
- Inspect the skin with the [zebra stripes](../../comparisons/README.md) of the model viewer. Look from ahead of each wing. The fuselage test does not find skewed faces.
- Look at the underside with the gear up and with the gear down. Check that no part comes through the skin.
- Compare the retracted gear with the upper and the lower skins of the wing.
- Compare the struts, links and doors of the gear with photographs. Check each part that moves with a strut at both ends of its travel.
- Fold an inner lining along the same diagonals as the skin. Where the outline is hollow, the flat faces of the skin can cover a pane on the smooth curve.
- Look at the view from the pilot's eye in daylight. Check the instrument panel, the canopy frames, and the interior edges.
- Close each inner lining into a thin shell. The exporter turns the faces of an open surface outward, and the pilot sees through them.
- Run the [cockpit view test](cockpit_view_test.py) of the aircraft. It finds each place where the pilot sees through the skin.
- Let the lining come a short distance over the edge of each window. The pilot sees some edges at a flat angle.
- Exercise each moving part to both stops. Check gear and door clearance throughout their travel.
- Deliberately change a hinge or dimension in a temporary copy. Confirm that the expected check fails.
- Check each published operating point under its stated conditions. Keep unexplained flight-model deviations visible in the tests and aircraft guide.
- Fit the flight model from at least three different starts. Confirm that the results agree.
- Explain each fitted parameter that stops at the end of its range.
- Measure the stall from several entry speeds and at two weights. Confirm that the entry speed has little effect.
- Compare the neutral point with a flight test. Confirm that the centre of gravity is forward of it.
- Put a sustained turn in the fit when a source gives one. Level speeds and climbs do not set the drag at high lift.
- Start the fit from different values. Compare the sums of squares, because one start can stop in a local minimum.
- Compare the elevator angle in cruise with a flight record.
- Find the published fin and rudder area. Extend the aerodynamic fin to the centre of the tailcone to match it.
- Read the control effectiveness from its chart again after a change to the chord ratio.
- Include landings and take-offs at several airport heights in the fit. One height does not fix the flap effectiveness.
- Look at the trace of a landing. Confirm that the wheels stay on the ground and that the pilot brakes.
- Divide each stability derivative into the shares of the wing, the bodies and the tail. A correct sum can hide two errors.
- Trim the aircraft up to its maximum level speed. Confirm that the pedal force can hold the rudder.
- Compare Aircraft Actions with the list of cockpit controls. Confirm that no control is missing.
- Set the aileron and rudder trims for zero force in a climb and a glide, at low and high speed. Confirm that each trim stays off its stops.
- Release the controls after you trim. Confirm that the wings stay level.
- Compare the rudder angle at low speed and full power with a flight test. Trims that remove all force can hide a wrong angle.
- Check that the flight model and the visual model use the same blade twist and chord.
- Ask a person to compare the synthesizer with each recording by ear. A small spectrum error does not prove a good sound.
- Compare the rumble below 200 Hz with the tones there. Equal levels in a band can hide noise in place of a tone.
- Check the sound level in the simulator after each fit. The comparison with a recording hides a change of loudness.
- Run the sound comparison of each other aircraft. Confirm that its sound did not change.
- Run `bazelisk test //assets/aircraft/<id>:all`.
- Run `bazelisk build //assets/aircraft/<id>:all`.

Use `bazelisk run //assets/aircraft/<id>:flight_fit -- --report` for a comparison without a parameter update.
Extend the tools and the format guide together when an aircraft needs a new measurement or articulation.
