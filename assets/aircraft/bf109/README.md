# Messerschmitt Bf 109 E-3

Press L to open the aircraft menu. Select **Messerschmitt Bf 109 E-3**. Use `?aircraft=bf109` for a direct start.

## Reference aircraft

The E-3 has the most complete public data of all variants: the sheets of the maker, and trials in Britain, France and Switzerland.
The model is one configuration: DB 601 A-1 engine, 1.30 ata and 2,400 rpm, two MG 17 and two MG FF, no bomb rack.
[Documents](reference/documents.toml) lists the sources. The reference files give the page of each number.

The origin is the thrust line at the leading edge of the inner wing rib, the datum of the loading plan. Stations increase aft in metres.
The outlines come from the side view and the plan view in R&M 2361. The reading error is about 0.015 m.

The markings are those of J-347 of the Swiss Air Force, which bought the E-3 in 1939.
The model has no aerial wire, because a wire this thin flickers.

## Systems

- The slats open when the suction on the nose of the wing pulls them out. Each wing moves its own slat.
- The ailerons go down 11 degrees with the flaps.
- One lever sets the boost and the engine speed. The governor turns the propeller blades.
- The engine has fuel injection. It does not stop at negative load factor.
- The supercharger has a hydraulic coupling. The power curve of the data sheet includes it.
- The complete tailplane turns for pitch trim. The pilot cannot trim the ailerons or the rudder in flight.
- Fixed tabs hold the ailerons and the rudder in the economical cruise at 1 km. `flight_rig` calculates them.
- The two cannon and the two machine guns fire together in [Air Combat](../../../combat/README.md). The sight is for the cannon.
- The [panel](../../../app/src/instruments.md#bf-109-e-3) has metric units, a boost gauge in ata, and a pitch clock. It has no attitude indicator.
- The radiator flaps open with power and close with airspeed. They add drag.

## Flight checks

The fit changes six parameters. It uses both stalls, the level speeds at 0, 3 and 6 km, the climb at sea level, the time to 6 km, and the glide at 150 km/h.
All other rows are independent checks. The full table is in [the handbook test](handbook.rs).

1. Run `bazelisk run //assets/aircraft/bf109:flight_fit -- --report` to compare.
2. Run `bazelisk run //assets/aircraft/bf109:flight_fit` to fit the parameters again.
3. Run `bazelisk run //assets/aircraft/bf109:flight_rig` to set the fixed tabs again.

| Condition | Reference | Simulated | In the fit |
|---|---:|---:|---|
| Clean stall, km/h | 154 | 151 | yes |
| Stall with flaps and gear, km/h | 130 | 129 | yes |
| Level speed at sea level, km/h | 460 | 472 | yes |
| Level speed at 2 km, km/h | 500 | 503 | no |
| Level speed at 4 km, km/h | 540 | 530 | no |
| Level speed at 5 km, km/h | 555 | 544 | no |
| Level speed at 6 km, km/h | 555 | 546 | yes |
| Level speed at 7 km, km/h | 550 | 546 | no |
| Climb at sea level, m/s | 14.5 | 14.4 | yes |
| Time to 4 km, min | 4.5 | 4.67 | no |
| Time to 6 km, min | 7.1 | 7.38 | yes |
| Time to 8 km, min | 11.2 | 11.3 | no |
| Service ceiling, m | 10,400 | 10,977 | no |
| Turn at 12,000 ft without height loss, s | 25 | 21.9 | no |
| Turn at sea level without height loss, s | 18.9 | 16.7 | no |
| Take-off run, 20° flap, m | 260 | 232 | no |
| Take-off to 20 m, m | 470 | 394 | no |

The sources disagree. The Swiss trial of J-347 measured 464 km/h at sea level. The maker promises its climb times to 8%.
The captured aircraft in France climbed to 6 km in 8.0 minutes, and the maker gives 6.3. The simulated time is between them.

## Control checks

R&M 2361 gives the rudder angle at full throttle, the speeds at which the slats open, and the roll with a measured force.
The slats, the fin and the ailerons are fitted to these values. The slat speed with the flaps down is independent.

| Condition | Reference | Simulated |
|---|---:|---:|
| Slats open, clean, mph | 120.5 | 126 |
| Slats open, flaps and gear down, mph | 100.5 | 105 |
| Rudder at 108 mph, degrees right | 12.4 | 9.9 |
| Rudder at 154 mph, degrees right | 5.0 | 4.1 |
| Rudder at 214 mph, degrees right | 0.0 | 0.1 |
| Rudder at 287 mph, degrees right | −2.0 | −2.0 |
| 45° of bank at 300 mph with 21.5 lbf, s | 2.0 | 1.8 |
| 45° of bank at 390 mph with 36 lbf, s | 4.0 | 2.6 |

## Estimates and limits

- The turns are 12% too fast, and the take-off is 11% to 16% too short.
- The ailerons are too effective above 300 mph. The model has no friction in the cables.
- The loading plan gives the empty mass and the arms. The heights and the inertia are estimates.
- The limits of 7.2 g and −3.6 g are estimates from a breaking load of 10.8 g.
- The model omits the rating of 1.40 ata for one minute. Nothing enforces the time limits of the engine.
- The model has no coolant temperature, so the radiators cannot overheat. The radiator flaps do not move in the pictures.
- Nothing trims the ailerons in flight. With the controls free at 6 km, the aircraft rolls 39° in 10 seconds.
- At full power and climb speed the ball is out by 0.03 g, because the autopilot has no pedals.
- No recording from a cockpit was found. The sound there is an estimate from the sound outside.
- The lateral position of the wing guns, the depth of the slats and the hues of the paint are estimates.
