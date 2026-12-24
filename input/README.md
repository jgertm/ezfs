# Touch controls

The touch controls make one gamepad from two thumbs (`src/touch.rs`, `../app/src/touch.rs`).
The page shows them when the pointer is a finger. A gamepad hides them until the next touch.

The model has no browser in it, and its unit tests run on the build machine:

- `touch::Layout` places each control for a screen, a viewport, its safe area and a mode.
- `touch::down`, `moved`, `up` and `sample` give the function of each thumb and the gamepad that the thumbs make.
- `touch::view::view` gives what each control shows: its place, label, state, slider parts and the knob of the stick.
- `touch::view::mode_of` gives the mode from the state of the page.

`../app/src/touch.rs` measures the page, sends the pointer events to the model, and writes the view to the page elements.
The design and its pictures at each screen size are on the touch design canvas ("ezfs touch UI").

## Layout

Each function has one control. The position of a thumb sets its function. The order of the thumbs does not.

- The left side has only the stick, PITCH · ROLL. A thumb in the lower left area is the stick. The stick centres where the thumb lands. It moves 12 mm to its stop and centres when the thumb lifts.
- The right side has all other controls. They hang from the lower right corner of the safe area on a grid of 8.4 mm. Each key is 7.6 mm.
- YAW is a slider along the bottom of the right side. It moves 12 mm to full rudder in each direction from where the thumb lands. It centres when the thumb lifts. With no thumb on YAW, the rudder is centred in the air. On the ground, the roll of the stick steers the nose wheel.
- POWER is a slider on the outer edge. Drag it 30 mm from idle to full. It stays where the thumb leaves it. A handle shows the setting, and the value shows next to the handle. When a thumb holds it, the value shows at twice the size, next to the slider.
- BRAKE is above YAW. Slide a thumb on BRAKE to the side to steer while you brake. When the parking brake is set, BRAKE shows PARK in amber.
- In the air in Air Combat, BRAKE is FIRE. A thumb that slides on FIRE does not steer.
- TRIM UP is below TRIM DN. The upper key moves the nose down, as a forward stick does. Hold a key to trim more. TRIM LEVEL sets the trim for level flight at the current power.
- FLAPS UP is above FLAPS DN, next to the trim keys. Each tap moves the flap lever one notch.
- On an upright phone, the keys are in two columns. YAW is two keys long. Column 1 has BRAKE, TRIM LEVEL, VIEW, MORE and PAUSE from the bottom.
  Column 2 has TRIM UP, TRIM DN, FLAPS DN, FLAPS UP and LOOK AHEAD. The pause menu has the full screen command.
- VIEW selects the next camera. A drag on the sky turns the view. LOOK AHEAD shows only while the view is turned. A tap on LOOK AHEAD centres the view.
- MORE opens the Aircraft Actions list. In the list, the same key shows CLOSE. The other keys keep their functions while the list is open.
- The list has the gear, the airbrake, the lights, the fuel, the autopilot and the other trims. The flaps and the pitch trim have keys, so the list does not show them.
- Tap a row of the list to select it and operate it. Tap the ◄ or the ► at the end of a row to set its value down or up.
- A long press of MORE engages the autopilot. MORE shows in amber while the autopilot holds.
- GEAR shows only for an aircraft with retractable gear. Its label shows the position of the gear lever. On an upright phone, the gear is in Aircraft Actions.
- PAUSE opens the pause menu. In the menu, the same key shows RESUME. BACK is where BRAKE is. The menu has no other keys.
- Tap a row of the menu to select it. A row with a value that steps has a ◄ and a ► at its ends. Tap them to step the value.
- Drag the rows up or down to scroll a long menu. A drag does not select a row.
- FULL SCREEN shows only where the browser can show the page full screen.

Sizes are in millimetres. A thumb moves the same distance on a tablet and on a phone.
`px_per_mm` gets the size of a millimetre from the screen, not from the viewport. The page gives the screen size and the device pixel ratio.
A table of known screens gives the density of each known screen. For other screens, a CSS pixel is 1/160 inch on a phone and 1/132 inch on a tablet.
A screen with a short side of 768 CSS px or more is a tablet. Thus an iPad in Safari with its bars shown gets the tablet layout.
`reach` in `src/touch.rs` keeps each control within the reach of its thumb on each device in its tests.

## Labels

Each control has a label at the one text size of the menus: Departure Mono at 11 CSS px, on whole device pixels.
A label is 86 % white on a halo. The halo is an opaque dark outline, 1 CSS px wide, under and around each glyph.
The halo sets the contrast of the label. The picture behind the label has no effect on it.
A key has a thin outline. Nothing shows at reduced opacity. An amber key or label shows a state that is on.
`//app:touch_test` puts flat white, flat black and a bright gradient behind the controls in turn.
It measures each label against its halo. The minimum contrast is 7 : 1. The test writes each value to `contrast.txt` in its outputs.

## Instruments

With the touch controls, the instruments show IAS, ALT, HDG, VS, TRIM and FLAPS. On an upright phone, they show only IAS, ALT, HDG and VS. POWER shows the throttle. The cockpit tachometer shows RPM. Aircraft Actions shows the gear and the airbrake.

The instruments go where the picture is least important for the pilot:

- Cockpit view: no instruments. The panel shows them.
- Chase view: at the bottom, above the attribution line. They cover the ground below the aircraft, not the runway ahead or the horizon.
- Observer view: at the bottom, over the foreground.

`pause::OVERLAY` in `../app/src/pause.rs` sets the position and the size of the readouts.

## Pictures

`bazelisk test //app:touch_pictures_test` (manual) writes pictures of the touch controls at the sizes of real phones and tablets, by day and by night, and of each view on approach and in cruise.

# Joysticks

A joystick is a stick or a throttle that the pilot holds in a hand. `src/joystick.rs` has the table of the joysticks (`MODELS`).
The table gives the function and the name of each axis and button for one device. The vendor, the product, and the device name select the entry.

| Device | Function |
|---|---|
| VKB Gladiator EVO R | Flies the aircraft |
| VKB STECS, Modern Throttle, standard stem | Adds its levers and switches to the pad that flies |

The pad that the pilot used last flies the aircraft. A stick at rest does not take control from a different pad.
The throttle adds its controls to that pad. If no pad is connected, the throttle operates alone.

## Stick controls

| Control | Function |
|---|---|
| Stick, twist | Pitch, roll, and rudder |
| Base lever | Throttle, with idle toward the pilot |
| Trigger | Brakes. In Air Combat, the guns in the air. In a menu, select. |
| Hat A1 | View and menu movement, in the digital and the analogue mode of the hat |
| C1, pressed | View ahead |
| Hat A3 | Pitch trim and aileron trim. Press it for level trim. |
| Hat A4 | Up and down: flaps. Right: airbrake. Left: gear. |
| A2 | Back |
| B1 | Next camera |
| D1 | Aircraft Actions. Hold it for the autopilot. |
| F3 | Pause |

## Throttle controls

| Control | Function |
|---|---|
| Levers | Throttle, with idle toward the pilot. Of the two, the lever that is further forward sets the throttle. |
| BRK | Forward: airbrake in. Back: airbrake out. |
| Stem lever | Gear up and gear down |
| SW1 | Flaps |
| EN1 | Pitch trim |

## Response

The stick has a dead zone of 2 % and the twist has a dead zone of 5 %. The response is linear.
The last 1 % of the travel at each end is the stop.

`src/lever.rs` connects a lever to the throttle. A lever does not set the throttle until the pilot moves it by 2 % of its travel.
The throttle then moves to the lever at a limited rate and follows it. A key or a button that sets the throttle disconnects the lever until the next movement.
If the stick and the throttle are both connected, the lever that the pilot moved last sets the throttle. This is also true when a gamepad flies the aircraft.

## Add a joystick

1. Record the events of the device while you move each control. The [joystick test](../app/tests/headless_joystick.rs) gives the format.
2. Save the recording in `app/tests/sticks/`.
3. Add the device to `MODELS` from the recording.
4. Add the device to the test.

## Limits

- The native program on Linux flies an unknown joystick by the standard axis codes. An unknown throttle or set of pedals does nothing.
- A browser needs the gamepad setup for an unknown joystick.
- The entries of `MODELS` use the axis order of Linux. Other systems can use a different order.
- Chrome on Linux reports only the first 32 buttons. The STECS flaps, gear lever, and trim encoder operate only in the native program.
- Chrome on Linux uses the dead zone of the kernel. For the Gladiator this is one eighth of the travel, and the lever has it in the middle.
- The model has no reverse thrust, so the levers have no reverse range.
