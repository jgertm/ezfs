# Flight settings

Use the pause menu to select an aircraft, airport, runway, weather, time, or load.
For how the menus work, see the [menu guide](menus.md).
Resume the flight to apply the settings. Copy the address to share the selected settings.

For example, `?airport=KSQL&runway=30&wind=270,15` selects San Carlos runway 30 with a 15-knot wind from 270 degrees true.
Use `--query '?airport=KSQL&runway=30&wind=270,15'` in the native program.

For units, ranges, and defaults, see the [settings table](src/settings.rs).
The browser stores the gamepad layout on the device.

A reload can resume the flight in the same tab when the aircraft, airport, and flight settings match.
The page saves a snapshot approximately once per second. Add `fresh` to the address to discard the saved flight.
Gallery images and benchmark scenes do not use this snapshot.

The cockpit shows its own instruments. The chase and ground views show the instrument strip at the bottom.
With touch controls, the strip shows airspeed, altitude, heading, vertical speed, trim, and flaps.
Use POWER for throttle. Use MORE for gear and airbrake. Hold MORE to engage or disconnect the autopilot ([autopilot](../session/README.md#autopilot)).
