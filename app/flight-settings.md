# Flight settings

Use the pause menu to select an aircraft, airport, runway, weather, time, or load.
Resume the flight to apply the settings. Copy the address to share the selected settings.

For example, `?airport=KSQL&runway=30&wind=270,15` selects San Carlos runway 30 with a 15-knot wind from 270 degrees true.
Use `--query '?airport=KSQL&runway=30&wind=270,15'` in the native program.

| Setting | Unit or format |
|---|---|
| `aircraft`, `airport`, `runway` | Aircraft identifier, airport code, runway end |
| `date`, `time` | UTC date and time, for example `2026-06-21` and `05:42:30` |
| `wind` | Direction in degrees true and speed in knots |
| `temperature`, `pressure` | Sea-level temperature in degrees Celsius and pressure in hectopascals |
| `visibility`, `haze-height` | Visibility in kilometres and haze scale height in metres |
| `aerosol` | Aerosol type, for example `maritime-clean` |
| `clouds` | METAR cloud groups, for example `SCT035CU+BKN080SC/095` |
| `marine` | Inversion height and thickness in metres, or `summer` |
| `load` | Loads in the order and units shown on the weight and balance screen |
| `sound` | Use `off` for a silent flight. |

The [settings parser](src/settings.rs) specifies the accepted ranges and defaults.
The browser stores the gamepad layout on the device.
