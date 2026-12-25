# Flight settings

Use the pause menu to select an aircraft, airport, runway, weather, time, or load.
For how the menus work, see the [menu guide](menus.md).
Resume the flight to apply the settings. Copy the address to share the selected settings.

For example, `?airport=KSQL&runway=30&wind=270,15` selects San Carlos runway 30 with a 15-knot wind from 270 degrees true.
Use `mode=combat` to start a round of [Air Combat](../combat/README.md). Without this key, the mode is free flight.
Add `enemy-fire=off` for enemies that do not shoot. The pause menu has the same switch.
Use `--query '?airport=KSQL&runway=30&wind=270,15'` in the native program.

Use `damage=off` for a flight in which no load and no object breaks the aircraft. The ground still does. The [pitch controls](../input/README.md#selection) then have their full force. The Damage row in the pause menu does the same.
Use `broken=left_tip,engine1` to start without some parts. For their names, see [damage.rs](../sim/src/damage.rs).

## Recorded flights

The simulator can fly the [recording](../recording/README.md) of a real flight. The flight starts in the air on the recorded path.
The FMS flies the aircraft. Move the stick to take over.

A link to an ADS-B Exchange map gives the aircraft and the time. The recording comes from [adsb.lol](../adsb/README.md).

1. Open the aircraft and the day on the map. Copy the address of the page.
2. In the browser, open the pause menu and select **Fly an ADS-B link**. Paste the address.
3. As an alternative, open `/adsb?url=` with the address after it.
4. In the native program, use `--adsb LINK`.

The flight has the weather report of the nearest airport at that hour. Weather settings in the address replace the report.
The address then contains the recording, the time, and the weather. It opens the same flight for another person.

To use a trace file of readsb, select **Open recorded flight** or use `--trace FILE`. The file stays on the device.

If the simulator does not have the aircraft type, a near relative flies the path. The screen tells the player.
Add `aircraft=pc21` to fly a different aircraft on the path.
Add `date=2026-06-21&time=17:06:40` to start at a different moment of the recording.
A new airport, aircraft, time, mode, or start on a runway ends the recorded flight.

## Units and tuning

For units, ranges, and defaults, see the [settings table](src/settings.rs).
The browser stores the gamepad layout on the device.

The browser also stores the tuning of each gamepad, by the gamepad's name.
The tuning changes how the sticks and triggers respond. It applies at once.
Open Controls › Gamepad to see the gamepad live and to change its tuning.
A preset sets the dead zone, curve, and snap. Each axis can be inverted. Hold Reset all to go back to the defaults.
The address holds the tuning of the gamepad that flies, when it differs from the default:

| Key | Value | Default |
|---|---|---|
| `stick` | dead zone %, curve %, snap °, as `12,30,7`; or `relaxed` or `direct` | `12,30,7` |
| `trigger` | trigger dead zone, % | `12` |
| `look` | look speed, % | `100` |
| `touch` | the touch stick's travel, mm | `12` |
| `mouse` | the mouse yoke: travel and dead zone, CSS pixels, and wheel pixels a trim step, negative to reverse the wheel | `400,8,40` |
| `invert` | the axes that work the other way: `pitch`, `roll`, `yaw`, `throttle`, `look-x`, `look-y` | none |

A tuning in the address applies to every gamepad of the page, the mouse and the touch controls included.
For the ranges, see [the tuning](../input/src/tuning.rs).

A reload can resume the flight in the same tab when the aircraft, airport, and flight settings match.
The page saves a snapshot approximately once per second. Add `fresh` to the address to discard the saved flight.
Gallery images and benchmark scenes do not use this snapshot.

The cockpit shows its own instruments. The chase and ground views show the instrument strip at the bottom.
With touch controls, the strip shows airspeed, altitude, heading, vertical speed, trim, and flaps.
Use POWER for throttle. Use MORE for gear and airbrake. Hold MORE to engage or disconnect the autopilot ([autopilot](../session/README.md#autopilot)).
