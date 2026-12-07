# Flight settings

Use the pause menu to select an aircraft, airport, runway, weather, time, or load.
Resume the flight to apply the settings. Copy the address to share the selected settings.

For example, `?airport=KSQL&runway=30&wind=270,15` selects San Carlos runway 30 with a 15-knot wind from 270 degrees true.
Use `--query '?airport=KSQL&runway=30&wind=270,15'` in the native program.

For units, ranges, and defaults, see the [settings table](src/settings.rs).
The browser stores the gamepad layout on the device.
