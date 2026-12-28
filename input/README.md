# Devices

One system reads each keyboard, mouse, gamepad, and joystick. Each device has a file in `devices/`. The file gives the functions of each control.
The code has no data about a model of a device. The build finds each file in the directory.

| Term | Meaning |
|---|---|
| Control | A key, a button, an axis, one direction of a hat, or a wheel |
| Function | One thing that a control can do, such as `flaps-up` |
| Joystick | A stick, a throttle, or pedals |

| File | Device |
|---|---|
| `keyboard.json` | Each keyboard |
| `mouse.json` | Each mouse |
| `gamepad.json` | Each gamepad in the standard layout, and the touch controls |
| `joystick.json` | A joystick that has no file |
| `8bitdo-ultimate-2c-firefox.json` | The layout of a gamepad that Firefox does not know |
| `vkb-gladiator-evo-r.json` | VKB Gladiator EVO R |
| `vkb-stecs-standard-stem.json` | VKB STECS, Modern Throttle, standard stem |

## File format

`Device` in `src/device.rs` is the format. `Function` in `src/function.rs` is the list of the functions.

```json
{
  "kind": "joystick",
  "name": "VKB STECS",
  "ids": ["231d:012d"],
  "named": "TECS MODERN THROTTLE",
  "source": "Where the data is from",
  "controls": [
    {"at": "axis 0", "name": "THROTTLE", "does": ["throttle"]},
    {"at": "button 42", "name": "SW1 ↑", "does": ["flaps-up"]}
  ]
}
```

- `ids` has the USB vendor and product. `named` is a part of the device name. The two select the file.
- `at` is the position of the control. The table below gives the positions.
- `name` is the label on the control. The help, the menus, and the tutorial show it.
- `does` has the functions. A control can have one function for flight, one for Air Combat, and one for menus.
- `labels` gives the help text for a function that has no control on the device.
- `tuning` gives the dead zones and the response curve.

| Position | Control |
|---|---|
| `KeyS`, `?` | A key, by its `KeyboardEvent.code` or its character |
| `button 5` | A button |
| `axis 2`, `axis 2 reversed` | An axis |
| `axis 9 low`, `axis 9 high` | One direction of an axis, as a button |
| `wheel`, `look wheel` | The mouse wheel, without and with the `look` function held |

## Change a control

1. Open the file of the device.
2. Change `does` for the control.
3. Run `bazelisk test //input:input_test`. The test finds an unknown function, a duplicate position, and a missing name.

## Add a joystick

1. Record the events of the device while you move each control. The [joystick test](../app/tests/headless_joystick.rs) gives the format.
2. Save the recording in `app/tests/sticks/`.
3. Write the file of the device in `devices/` from the recording.
4. Run `bazelisk test //input:input_test`.
5. Add the device to the joystick test.

## Selection

The pad that the pilot used last flies the aircraft. A pad is a gamepad, a stick, the mouse, or the touch controls.
A stick at rest does not take control from a different pad. The keyboard always operates.
With Damage on, the pitch keys stop at 92 % of the limit load of the aircraft.
A stick has the same load spread evenly over the first 90 % of its travel. A push keeps as many g below its limit as a pull.
The last 10 % adds nothing to a quick correction. A stick held there for 1 second then goes to the full force in 0.2 seconds.
The full force can break the aircraft.
A mouse that holds the controls off centre gives them up to a gamepad or a thumb that moves.
A throttle or pedals add their controls to the pad that flies. If no pad is connected, they operate alone.

## Gladiator controls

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

## STECS controls

| Control | Function |
|---|---|
| Levers | Throttle, with idle toward the pilot. Of the two, the lever that is further forward sets the throttle. |
| BRK | Forward: airbrake in. Back: airbrake out. |
| Stem lever | Gear up and gear down |
| SW1 | Flaps |
| EN1 | Pitch trim |
| Pinky button | In Air Combat, the locked view on and off, from each camera |

## Joystick response

The stick has a dead zone of 2 % and the twist has a dead zone of 5 %. The response of the stick is linear.
The twist and the pedals have 30 % of the linear response near the middle. Half of the travel gives a quarter of the full rudder force.
The last 1 % of the travel at each end is the stop.

`src/lever.rs` connects a lever to the throttle. A lever does not set the throttle until the pilot moves it by 2 % of its travel.
The throttle then moves to the lever at a limited rate and follows it. A key or a button that sets the throttle disconnects the lever until the next movement.
If the stick and the throttle are both connected, the lever that the pilot moved last sets the throttle. This is also true when a gamepad flies the aircraft.

## Limits

- The menus use fixed keys: the arrow keys, Enter, Escape, and P.
- The movement of the mouse is always the stick or the view.
- The native program on Linux flies an unknown joystick by the standard axis codes. An unknown throttle or set of pedals does nothing.
- A browser needs the gamepad setup for an unknown joystick.
- The files of the joysticks use the axis order of Linux. Other systems can use a different order.
- Chrome on Linux reports only the first 32 buttons. The STECS flaps, gear lever, and trim encoder operate only in the native program.
- Chrome on Linux uses the dead zone of the kernel. For the Gladiator this is one eighth of the travel, and the lever has it in the middle.
- The model has no reverse thrust, so the levers have no reverse range.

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
- RUDDER is a slider along the bottom of the right side. It moves 12 mm to full rudder in each direction from where the thumb lands. It centres when the thumb lifts. With no thumb on RUDDER, the rudder is centred in the air. On the ground, the roll of the stick steers the nose wheel.
- THROTTLE is a slider on the outer edge. Drag it 30 mm from idle to full. It stays where the thumb leaves it. A handle shows the setting, and the value shows next to the handle. When a thumb holds it, the value shows at twice the size, next to the slider.
- BRAKE is above RUDDER. Slide a thumb on BRAKE to the side to steer while you brake. When the parking brake is set, BRAKE shows PARK in amber.
- In the air in Air Combat, BRAKE is FIRE. A thumb that slides on FIRE does not steer.
- TRIM UP is below TRIM DN. The upper key moves the nose down, as a forward stick does. Hold a key to trim more. LEVEL TRIM sets the [trim for level flight](../session/README.md#level-trim).
- FLAPS UP is above FLAPS DN, next to the trim keys. Each tap moves the flap lever one notch.
- On an upright phone, the keys are in two columns. RUDDER is two keys long. Column 1 has BRAKE, LEVEL TRIM, VIEW, ACTIONS and PAUSE from the bottom.
  Column 2 has TRIM UP, TRIM DN, FLAPS DN, FLAPS UP and CENTRE VIEW. The pause menu has the full screen command.
- VIEW selects the next camera. A drag on the sky turns the view. CENTRE VIEW shows only while the view is turned. A tap on CENTRE VIEW centres the view.
- ACTIONS opens the Aircraft Actions list. In the list, the same key shows CLOSE. The other keys keep their functions while the list is open.
- The list has the gear, the airbrake, the lights, the fuel, the autopilot and the other trims. The flaps and the pitch trim have keys, so the list does not show them.
- Tap a row of the list to select it and operate it. Tap the ◄ or the ► at the end of a row to set its value down or up.
- A long press of ACTIONS engages the autopilot. ACTIONS shows in amber while the autopilot holds.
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
The letters of ACTIONS are one font pixel closer, and the word stays at 11 CSS px. Thus it fits the narrowest key.
A label is 86 % white on a halo. The halo is an opaque dark outline, 1 CSS px wide, under and around each glyph.
The halo sets the contrast of the label. The picture behind the label has no effect on it.
A key has a thin outline. Nothing shows at reduced opacity. An amber key or label shows a state that is on.
`//app:touch_test` puts flat white, flat black and a bright gradient behind the controls in turn.
It measures each label against its halo. The minimum contrast is 7 : 1. The test writes each value to `contrast.txt` in its outputs.

## Instruments

With the touch controls, the instruments show IAS, ALT, HDG, VS, TRIM and FLAPS. On an upright phone, they show only IAS, ALT, HDG and VS. THROTTLE shows the throttle. The cockpit tachometer shows RPM. Aircraft Actions shows the gear and the airbrake.

The instruments go where the picture is least important for the pilot:

- Cockpit view: no instruments. The panel shows them.
- Chase view: at the bottom, above the attribution line. They cover the ground below the aircraft, not the runway ahead or the horizon.
- Observer view: at the bottom, over the foreground.

`pause::OVERLAY` in `../app/src/pause.rs` sets the position and the size of the readouts.

## Pictures

`bazelisk test //app:touch_pictures_test` (manual) writes pictures of the touch controls at the sizes of real phones and tablets, by day and by night, and of each view on approach and in cruise.
