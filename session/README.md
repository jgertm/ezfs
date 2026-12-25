# Flight session

The session crate holds the state of one flight and advances it one frame at a time (`flight::tick`).
It has no browser code. The page, the native program, and the tests call the same functions.

`//session:airfield` holds the airport record (`airport`) and the airport index (`index`).
The build tools that write those files link `//session:airfield` only. A flight change does not compile them again.

A round of [Air Combat](../combat/README.md) is not part of the flight. The app advances it after each flight frame.
A snapshot and a key item of a session record include the round.

## The end of a flight

A crash stays on the screen in slow time until the player flies again. [ending.rs](src/ending.rs) sets the times.
Time decreases to a fifth of its rate. The step of the simulation stays the same, and thus a session record replays exactly.
The colour goes, and the camera moves around the wreck. After 1.3 s, one code gives the cause of the crash. The screen adds 'ED to the code, for example CFIT'ED.
The camera stops after 10 s, because its movement makes frames late. A tutorial flight does not show this.

[cause.rs](src/cause.rs) finds the cause. The codes are the occurrence categories of the CAST/ICAO Common Taxonomy Team.
The function uses the history of the flight and the runways near the crash. It quotes the definition of each code.
The cause is the event that made the crash unavoidable. It is not always the last contact.
For example, a stall gives `LOC-I`, although the aircraft then hits the ground.

- Most limits in this function are estimates, such as the time out of control that gives `LOC-I`.
- An aircraft that an enemy shoots down gets `SPLASHED`. This word is fighter radio language and not a category. The taxonomy puts acts of war under `SEC`.
- The function does not know the intention of the pilot. A dive into the ground under control gives `CFIT`.
- A runway counts if the airport index has it within 5 NM of the crash. Without the index, only the runways of the start airport count.
- A wing that a gust breaks gives `TURB`, if the wing would bear the load in the mean wind. Control lost in rough air gives `LOC-I`, as the taxonomy tells.
- A flight that sinks into the ground behind a hill gives `CFIT`. The code for wind shear and thunderstorms has no use here, because the simulator has no downburst and no thunderstorm.

`//session:cause_test` flies aircraft to a crash and compares the code of each. Pairs of flights look the same at the end but have different causes.

## Autopilot

The autopilot (`src/autopilot.rs`) holds the altitude at engagement. The pilot keeps the throttle.
It has two modes for the bank:

| Mode | Function |
|---|---|
| LVL | It holds the wings level. It does not hold a heading. |
| HDG | It turns the short way to the selected true heading, and holds this heading. |

It engages in LVL. The AP heading row in Aircraft Actions selects the mode:

- Push A to start HDG at the present heading. This also engages the autopilot. Push A again to go back to LVL.
- Push left or right to go to the next 10° of heading.


| Device | Engage or disconnect |
|---|---|
| Gamepad or Steam Deck | Hold X (the left face button) for 0.5 s |
| Touch | Hold MORE for 0.5 s |
| Keyboard | Press `\` |
| Any device | The Autopilot row in Aircraft Actions |

A short press of X or MORE opens Aircraft Actions. The list opens when the button comes up.
A long press engages or disconnects the autopilot at 0.5 s, while the button is down. The list does not open.

These pilot inputs disconnect the autopilot:

- Pitch or roll input beyond the input that the pilot held at engagement. A gamepad stick inside its dead zone and its 7-degree axis snap gives no input.
- Pitch trim input from any device.

`DISCONNECT_ON_INPUT` in `src/autopilot.rs` turns this off. Then the autopilot ignores these inputs.
Rudder input from the pilot replaces the rudder of the autopilot. Rudder input does not disconnect it.

The autopilot also disconnects when:

- The wheels touch the ground.
- The wing flow does not stay attached (see Limits).

The autopilot does not engage on the ground, after a crash, or with the wing stalled.
The instrument line shows `AP` in green while the autopilot is engaged. In HDG, it also shows `HDG` and the heading.
`AP` shows in amber for 3 s after a disconnect or a refused engagement.

### Throttle

The autopilot has no autothrottle. Engagement does not change the throttle.
The pilot sets the throttle while the autopilot is engaged. Throttle input does not disconnect it.
At idle, or slow at the throttle setting for level flight, the aircraft cannot climb back to the altitude. Then the autopilot descends just above the stall margin. Add power to recover.

### Control law

The autopilot uses the same controls as the pilot: stick and pedal forces as a fraction of the pilot force (`sim::controls`).
Control forces, trim, surface stops, and hinge moments apply to the autopilot as they apply to the pilot.

- An outer loop changes the attitude error into body rates.
- An inner loop changes the rate error into forces. It uses incremental nonlinear dynamic inversion (Sieberling, Chu and Mulder, J. Guidance, Control and Dynamics 33(6), 2010).
- The inner loop measures the control effectiveness from the flight model every 0.1 s. It changes each force by a small amount and reads the angular acceleration from `sim::rates`. Thus no aircraft has its own gains.
- The autopilot calculates forces 50 times per second. It runs before each simulation step, so its result does not change with the frame rate.

| Axis | Command | Limit |
|---|---|---|
| Heading | Turn rate = 0.2/s × heading error. The bank is that of a coordinated turn at this rate and speed. In LVL, the bank is 0° | 30° of bank |
| Roll | Bank rate = 1.0/s × (commanded bank − bank) | 10°/s |
| Altitude | Vertical speed = −0.2/s × altitude error | 500 ft/min |
| Pitch | Pitch rate = 0.6/s × flight path angle error | Recovery: 4°/s, load factor 0.5 g to 1.5 g. Steady: 2°/s, 0.8 g to 1.2 g |
| Yaw | Turn rate of a coordinated turn, plus lateral specific force to zero (ball centred) | — |

At more than 60° of bank, the autopilot rolls before it pulls.

### Altitude

The altitude is the altitude that the altimeter shows at the set QNH.
In this atmosphere model, that altitude is equal to the height above mean sea level (`sim::atmosphere`).

The autopilot holds the altitude at engagement (the target altitude).
If the aircraft climbs, descends, or banks at engagement, it moves past the target altitude. The autopilot then returns to the target altitude.
`//session:autopilot_test` gives the excursion, the overshoot, and the time to return for each case.

The autopilot uses the recovery limits (see the table) until the aircraft is steady.
The aircraft is steady when these three conditions are true:

- The bank is within 10° of the commanded bank.
- The vertical speed is within 100 ft/min of the vertical speed for the altitude error.
- The load factor is between 0.8 and 1.2 times the load factor of a level turn at the commanded bank.

The autopilot then uses the steady limits. It uses the recovery limits again if the bank is more than 30° from the commanded bank or the vertical speed error is more than 1,000 ft/min.
The target altitude gives no terrain protection.

The aircraft goes to the level speed of the throttle setting. The pitch attitude is the attitude that level flight at that speed needs.

### Trim

The autopilot moves each trim that the cockpit has, to remove the force that it holds on that axis.
The PC-21 has pitch, aileron, and rudder trims. The 172S has only a pitch trim.
On an axis without a trim, the autopilot continues to hold the force.

The autopilot measures the effect of each trim every 0.1 s, as it measures the effect of each force.
It moves each trim toward the position that gives the effect of the held force.
The time constant is 3 s. The maximum rate is 2 % of the trim travel per second.
While the pilot moves the rudder, the rudder trim stays where it is.

After a disconnect, the PC-21 is in trim on all three axes for level flight at the throttle setting.
The 172S is in trim in pitch only. When the pilot releases the rudder force that the autopilot held, it rolls slowly.
Trim input from the pilot on any axis disconnects the autopilot. Thus the pilot trim and the autopilot trim do not move against each other.
Aircraft Actions shows the aileron trim and the rudder trim as they move.

### Limits

The autopilot does not pull into a stall.
It reads the attached flow fraction of the main wing that the section model calculates for the current angle of attack.
Below 0.9, the autopilot lowers the nose, whatever the altitude command. `AP` then shows in amber, and the autopilot stays engaged.
Thus, where the throttle setting cannot hold the altitude, the aircraft descends just above the stall margin.
It then keeps a steady speed and climbs or descends as the power permits, until the power can hold the altitude.
Below 0.75 for 1 s, or with the wing stalled, the autopilot disconnects and shows amber `AP`.

The autopilot has no speed limit. In level flight at any throttle setting, neither aircraft reaches its never-exceed speed.
`//assets/aircraft:speeds_test` checks this at sea level, where the level speed is highest.

### Scripts and start

A script engages the autopilot with `flight::apply(..., Command::ToggleAutopilot)`.
The address switch `autopilot` engages it at the start (`app/src/start.rs`).

### Tests

- `//session:weather_test` flies each aircraft in wind and turbulence. It compares the load factor with gust theory, and checks a parked aircraft, the autopilot, and the level trim.
  `bazelisk run //session:ride -- --help` writes the motion of a flight in some weather as CSV.
- `//session:autopilot_test` flies each aircraft at a low and a high speed: level, in a climb, a descent, a turn, and a steep descending turn. It also flies from upsets, through an updraft, in a crosswind, and in moderate turbulence.
  The throttle stays where the pilot set it. From an idle descent, or slow in a turn, the test pilot sets full throttle at engagement.
  Each case flies 5 minutes engaged. After capture, the altitude stays within ±50 ft in still air and ±150 ft in moderate turbulence.
  The indicated airspeed stays below the never-exceed speed.
  Then the test disconnects the autopilot and flies 20 s hands off.
  In still air, the bank and heading changes are compared with those of the aircraft trimmed level at that speed without the autopilot.
  The difference stays below 3° and 3° in the PC-21, and below 8° and 12° in the 172S.
  Each trim stays within its travel. The trimmed forces at the disconnect are less than 0.01.
  It flies the 172S at 20,000 ft, above its service ceiling. The autopilot stays engaged, shows amber, and descends without a stall.
  It also tests the ground refusal, the long and short press, the key, the list row, and the disconnect by pilot input.
- `//app:autopilot_test` tests the long and short press on touch and on a gamepad, and the key, on the page.
