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
- The radiator flaps open with power and close with airspeed. They add drag. They take 10 s for the full travel.

## Flight checks

The fit changes seven parameters. It uses both stalls, the level speeds at 0, 3 and 6 km, the climb to 6 km at 1.30 ata, three climb angles, and the glide at 150 km/h.
All other rows are independent checks. The full table is in [the handbook test](handbook.rs).

1. Run `bazelisk run //assets/aircraft/bf109:flight_fit -- --report` to compare.
2. Run `bazelisk run //assets/aircraft/bf109:flight_fit` to fit the parameters again.
3. Run `bazelisk run //assets/aircraft/bf109:flight_rig` to set the fixed tabs again.

| Condition | Reference | Simulated | In the fit |
|---|---:|---:|---|
| Clean stall, km/h | 154 | 153 | yes |
| Stall with flaps and gear, km/h | 130 | 131 | yes |
| Level speed at sea level, km/h | 460 | 473 | yes |
| Level speed at 2 km, km/h | 500 | 502 | no |
| Level speed at 4 km, km/h | 540 | 527 | no |
| Level speed at 5 km, km/h | 555 | 539 | no |
| Level speed at 6 km, km/h | 555 | 541 | yes |
| Level speed at 7 km, km/h | 550 | 541 | no |
| Climb at sea level, 1.23 ata, m/s | 14.5 | 13.1 | no |
| Time to 6 km at 1.30 ata, min | 6.3 to 8.0 | 7.2 | yes |
| Time to 6 km at 1.23 ata, min | 7.1 | 8.7 | no |
| Climb angle at 125 mph and 12,000 ft | 11.0° | 12.8° | yes |
| Climb angle at 150 mph and 12,000 ft | 11.9° | 11.6° | yes |
| Climb angle at 200 mph and 12,000 ft | 9.7° | 8.8° | yes |
| Climb angle at 250 mph and 12,000 ft | 6.1° | 5.4° | no |
| Service ceiling, m | 10,400 | 10,414 | no |
| Turn at 12,000 ft without height loss, s | 25 | 24.9 | no |
| Turn at sea level without height loss, s | 18.9 | 19.2 | no |
| Take-off run, 20° flap, m | 260 | 253 | no |
| Take-off to 20 m, m | 470 | 428 | no |

The sources disagree about the climb. The flight trials in Britain and France give approximately 13.7 m/s at 12,000 ft and 1.30 ata.
The maker promises shorter times at a lower power and a higher weight. The model follows the flight trials.
The Swiss trial of J-347 measured 464 km/h at sea level.

## Control checks

R&M 2361 gives the rudder angle at full throttle, the speeds at which the slats open, and the roll with a measured force.
The slats, the fin and the ailerons are fitted to these values. The slat speed with the flaps down is independent.

| Condition | Reference | Simulated |
|---|---:|---:|
| Slats half open, clean, mph | 120.5 | 126 |
| Slats half open, flaps and gear down, mph | 100.5 | 105 |
| Rudder at 108 mph, degrees right | 12.4 | 10.9 |
| Rudder at 154 mph, degrees right | 5.0 | 4.3 |
| Rudder at 214 mph, degrees right | 0.0 | 0.2 |
| Rudder at 287 mph, degrees right | −2.0 | −2.0 |
| 45° of bank at 300 mph with 21.5 lbf, s | 2.0 | 2.5 |
| 45° of bank at 390 mph with 36 lbf, s | 4.0 | 3.4 |

## Estimates and limits

- The maker's climb to 6 km is 23% shorter than that of the model. The distance to 20 m at take-off is 9% too short.
- The propeller blades have a high drag at a high lift, to agree with the climb angles at low speeds. The cause can also be the open radiators.
- The model has no friction in the cables. The ailerons do not snatch when the slats open, because no source gives the force.
- The loading plan gives the empty mass and the arms. The heights and the inertia are estimates.
- The limits of 7.2 g and −3.6 g are estimates from a breaking load of 10.8 g.
- The model omits the rating of 1.40 ata for one minute. Nothing enforces the time limits of the engine.
- The model has no coolant temperature, so the radiators cannot overheat.
- Nothing trims the ailerons or the rudder in flight. At 330 knots and full power with the controls free, the aircraft rolls right at 13° per second.
- At that speed with the pedals free, full left stick gives only 19° of bank in 3 seconds. The left pedal increases it to 57°. R&M 2361 gives the same behaviour without numbers.
- At full power and climb speed the ball is out by 0.03 g, because the autopilot has no pedals.
- No recording from a cockpit was found. The sound there is an estimate from the sound outside.
- At take-off with the pedals free, the model swings 18° to the left before 40 km/h. The RAE trial found no tendency to swing. A quarter of the pedal holds the model straight.
- The travel of the radiator flaps and the time that it takes are estimates.
- The lateral position of the wing guns, the depth of the slats and the hues of the paint are estimates.
