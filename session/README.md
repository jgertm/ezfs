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
The camera stops after 10 s, because its movement makes frames late. A tutorial flight does not show this. A flight that the [FMS](#fms) flies does not show it either.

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

## The tutorial

[tutorial.rs](src/tutorial.rs) flies the learner from Palo Alto to a stop at San Carlos. [tutorial.md](src/tutorial.md) holds each word and its source.
[arrival.rs](src/arrival.rs) makes the way to the runway and coaches on it. It compares the height, the airspeed, and the track with their ranges.
The coach gives one correction at a time. For the power, it names the throttle setting. The correction stays until it has had time to work.
A throttle setting stays until the throttle is there, or until it is clearly wrong. A heading is that of the next leg.
Far from the runway, the coach is quiet for 6 seconds after a correction. It does not change between "climb" and "descend" within 10 seconds, or 6 near the ground.
It does not wait if the aircraft comes down before the runway, is far from the way, or is much too slow.
On the last of the approach it finds where the present descent ends. If that is too near the threshold, it asks for more power in good time.
There, missing power comes before a turn, and no card stops the flight.
[trimming.rs](src/trimming.rs) finds a steady force on the elevator control. The coach then asks for trim, once after each change of speed, power, or flaps.
It tells a pilot who holds the trim too long to release it.

- The way is a straight-in final. The learner needs no traffic pattern and has the longest time to settle.
- A go-around leads into the traffic pattern, on the side that the FAA publishes.
- The FAA airport data gives the runway, the glide slope, and the pattern. The real calm-wind runway at San Carlos is 12. The tutorial uses 30.
- The tutorial flies one route, in the 172, in calm air. It has no radio, no controller, and no other traffic. The way stays below the San Francisco Class B airspace.
- The coach knows the trim force of the 172 only. It does not teach rudder trim or aileron trim.
- Approximately one clumsy learner in 100 goes around.
- The coach's effect of the throttle on the climb is that of the 172 only. So is the radius of the turn to the next leg.

`//session:tutorial_test` flies careful and clumsy learners along the whole way. The clumsy learners do only what the words say. The test measures the force that is left at the end of each phase.

## The pilot's eyes

A pull drains the blood from the head of the pilot. The colour goes first, then the edge of the view, then its middle.
A push reddens the view. The pilot stays conscious, and the controls work.
[eyes.rs](src/eyes.rs) holds the model and its sources. [veil.rs](../app/src/veil.rs) draws it below the displays.

- The model uses the load along the spine, at the seat of the pilot.
- The eyes have a reserve of some seconds. Thus a gust, a touchdown, or a short pull does nothing.
- A reflex increases the pressure of the blood in 14 to 20 seconds. Thus a pilot bears more in a slow turn.
- The pilot of each aircraft bears `[pilot] bears` more than a relaxed person. See the [aircraft data](../assets/aircraft/README.md).
- The view from the cockpit shows the full effect. A camera outside shows half of it in Air Combat, and none in free flight.

`//session:eyes_test` compares the model with these sources:

| Relaxed pilot | Source | Model |
|---|---|---|
| The view dims, load increases by 1 g/s | 4.1 ± 0.7 g (FAA AC 91-61) | 4.1 g |
| The view is black, load increases by 1 g/s | 4.7 ± 0.8 g (FAA AC 91-61) | 4.8 g |
| The view is black, load increases by 0.1 g/s | 5.6 g (DOT/FAA/AM-23/6) | 5.4 g |
| The view reddens | -2 to -3 g (FAA AC 91-61) | from -2 g |

Limits:

- Each pilot is an average person. The straining manoeuvre always has the same effect.
- A push does not decrease the load that the pilot bears in the next pull.
- The angle of the seat has no effect.
- The pilot does not lose consciousness.

## Autopilot

The autopilot (`src/autopilot.rs`) flies the bank and the climb. The throttle is the pilot's or the [autothrottle's](#autothrottle).
The mode names are those of FAA AC 25.1329-1C:

| Mode | Function |
|---|---|
| LVL | It holds the wings level. It does not hold a heading. |
| HDG | It turns the short way to the selected true heading, and holds this heading. |
| NAV | It follows the ground track of a path (see [FMS](#fms)). |
| ALT | It holds an altitude. |
| VS | It climbs or descends at a vertical speed. |
| FLC | It climbs or descends to the selected altitude at an airspeed. |
| VNAV | It follows the heights and the speeds of a path. It operates only with NAV. |

It engages in LVL and ALT, and levels off.
NAV and VNAV show only where there is a path.

### Panel

The Autopilot row in Aircraft Actions opens the panel (`src/panel.rs`). The panel stays selected for the next time. B goes back to the list.
The panel has the same rows in each mode. With the autopilot off, it shows only Autopilot, Speed, and Autothrottle.

| Row | Left and right | A |
|---|---|---|
| Lateral mode, Vertical mode | The mode before or after | The next mode |
| Heading | 10° | HDG to this heading |
| Altitude | 500 ft | FLC to this altitude with the autothrottle on, else VS |
| Vert speed | 100 ft/min | VS at this vertical speed |
| Speed | 10 kt, or Mach 0.01 in a jet from 25,000 ft | The autothrottle at this speed |

- A new mode operates at once.
- A new value operates at once only if a mode flies that value. Else it is only selected. The row is dim if no mode flies its value.
- A new lateral mode ends NAV and VNAV. A new vertical mode or speed ends only VNAV.
- The first vertical speed is that of a 3° slope to the selected altitude. FLC starts at the present airspeed.
- The Speed row stops at the least and the most speed of the [autothrottle](#autothrottle).

The word on the Altitude row:

| Word | Meaning |
|---|---|
| `HOLD` | The aircraft is at this altitude, or levels off. |
| `A: FLC`, `A: VS` | Nothing goes to this altitude. A starts this mode. |
| `ARMED` | The mode goes to this altitude. ALT then starts automatically. |
| `CAP` | The aircraft levels off at this altitude. |
| `AWAY` | The vertical speed leads away from this altitude. ALT does not start. |

The Speed row shows what holds the airspeed: the elevator (`BY PITCH`), the autothrottle (`BY POWER`), or nothing (`NOT HELD`).
FLC without a different altitude to go to holds the present altitude.

`//session:panel_test` has the table of inputs and modes. `//app:headless_autopilot_test` operates the panel with a gamepad, with keys, and with taps. Its outputs have a picture of each state.

### Power in FLC

Without the autothrottle, FLC uses the power that the pilot sets. The instrument line shows an amber word when FLC cannot do what is selected:

| Word | Cause |
|---|---|
| `LOW POWER` | The power is too low to climb. The aircraft flies level. |
| `HIGH POWER` | The power is too high to descend, or to level off below the limit speed. |
| `TOO FAST` | Full power is too low to climb at the selected speed. |
| `STALL MARGIN`, `SPEED LIMIT` | The selected speed is out of the range of the aircraft, for example after a flap movement. |

| Device | Engage or disconnect |
|---|---|
| Gamepad or Steam Deck | Hold X (the left face button) for 0.5 s |
| Touch | Hold ACTIONS for 0.5 s |
| Keyboard | Press `\` |
| Any device | The Autopilot row on the panel |

A short press of X or ACTIONS opens Aircraft Actions. The list opens when the button comes up.
A long press engages or disconnects the autopilot at 0.5 s, while the button is down. The list does not open.

These pilot inputs disconnect the autopilot:

- A pitch key or a roll key.
- A stick that moves by more than 20 % of its travel beyond the position that the pilot held at engagement. `BREAKOUT` in `src/autopilot.rs` sets this value. The autopilot ignores a smaller movement, so a hand can rest on a joystick.
- Trim input from any device.

`DISCONNECT_ON_INPUT` in `src/autopilot.rs` turns this off. Then the autopilot ignores these inputs.
Rudder input from the pilot replaces the rudder of the autopilot. Rudder input does not disconnect it.

The autopilot also disconnects when:

- The wheels touch the ground.
- The wing flow does not stay attached (see Limits).

The autopilot does not engage on the ground, after a crash, or with the wing stalled.

The instrument line shows the modes, for example `AP  HDG 270  FLC 160 KT  ALT 5000  AT CLIMB`:

| Colour | Meaning |
|---|---|
| Green | The mode flies the aircraft now. ALT shows its altitude when the aircraft is level. |
| White | `ALT` and the altitude at which ALT starts automatically |
| Grey | `SEL` and a selected altitude to which nothing goes |

`AP` shows in amber for 3 s after a disconnect or a refused engagement.

### Throttle

Engagement does not change the throttle. Throttle input does not disconnect the autopilot.
At idle, or slow at the throttle setting for level flight, the aircraft cannot hold the altitude. Then the autopilot descends just above the stall margin. Add power to recover.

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
| ALT | Vertical speed = −0.2/s × altitude error | 500 ft/min |
| VS, VNAV | The vertical speed of the mode, with a change of 0.05 g (VNAV: 0.1 g) | See Limits |
| FLC | The vertical speed at which the airspeed error decreases by 0.1/s, from the energy that the power gives | 2 kt/s. 0.1 g to 0.3 g, less in a turn |
| Level-off | Constant deceleration, to be level in 15 s. It starts at about one eighth of the vertical speed: 250 ft for 2,000 ft/min | 0.05 g to 0.3 g |
| Pitch | Pitch rate = 0.6/s × flight path angle error. To level off: 2.5/s × the error 0.6 s ahead | Recovery: 4°/s, load factor 0.5 g to 1.5 g. Steady: 2°/s, 0.8 g to 1.2 g |
| Yaw | Turn rate of a coordinated turn, plus lateral specific force to zero (ball centred) | — |

At more than 60° of bank, the autopilot rolls before it pulls.

### Altitude

The altitude is the altitude that the altimeter shows at the set QNH.
In this atmosphere model, that altitude is equal to the height above mean sea level (`sim::atmosphere`).

The autopilot holds the altitude at which the aircraft is level (the target altitude).
If the aircraft climbs, descends, or banks at engagement, the autopilot levels off first. It does not return to the altitude at engagement.
The aircraft is level when the vertical speed is less than 100 ft/min and the bank is within 10° of the commanded bank.
`//session:level_test` gives the time and the height to level off for each aircraft.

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

In VS, FLC, and VNAV, and in ALT with the autothrottle engaged, the airspeed has priority over the climb.
The autopilot keeps the airspeed above 1.13 times the stall speed and 3 kt or more below the limit speed.
In ALT without the autothrottle, there is no speed limit. In level flight at any throttle setting, no aircraft reaches its never-exceed speed.
`//assets/aircraft:speeds_test` checks this at sea level, where the level speed is highest.

### Scripts and start

A script engages the autopilot with `flight::apply(..., Command::ToggleAutopilot)`.
The address switch `autopilot` engages it at the start (`app/src/start.rs`).

### Tests

- `//session:weather_test` flies each aircraft in wind and turbulence. It compares the load factor with gust theory, and checks a parked aircraft, the autopilot, and the level trim.
  `bazelisk run //session:ride -- --help` writes the motion of a flight in some weather as CSV.
- `//session:light_flc_test` and the three tests beside it fly FLC in each aircraft: up and down, at three throttle settings and with the autothrottle, with new speeds and with the flaps out.
  With the autothrottle, the airspeed stays within 5 kt from the start of FLC. Half of the climb is there in 11 s.
  The aircraft must reach the speed, or the line must show the cause.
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
- `//session:modes_test`, and one test for each jet (for example `b738_modes_test`), selects speeds, altitudes, and headings in each aircraft: in still air, in the living air of an afternoon, and in moderate turbulence. See [Autothrottle](#autothrottle).

## Level trim

One press sets the pitch trim for level flight ([level_trim.rs](src/level_trim.rs)). It is a trim only. It does not steer after the press.
The press also sets the aileron trim and the rudder trim, if the cockpit has them. The wings are then level, and the ball is in the centre.

The trim holds a speed. It holds the altitude only if the power is correct for that speed.
The press uses the present speed. It does not use a different speed at which the power holds the altitude.
A trim for a different speed makes the aircraft swing up and down for more than a minute.
Near the stall, a steady flight is not always possible at the present speed. The press then uses a speed that is slightly faster.
More power than level flight needs makes the aircraft climb. Less power makes it sink.

Each trim moves to its new position in 1 s, so that a hand can release its force.
For 0.3 s after the press, a touched direction of the hat moves no trim. A trim input after that has priority.
The solution uses the final positions of the flaps, the gear, and the airbrake.

The Level trim row in Aircraft Actions shows the result. No other text shows it.

| Value | Condition |
|---|---|
| `set` | The vertical speed is 100 ft/min or less, or the trim is at the end of its travel. |
| `climbs` | The power is too high for that speed. |
| `sinks` | The power is too low for that speed. |
| `unable` | The trim did not move. |

The aileron trim and the rudder trim are correct for one speed and one power only.
At full power, the PC-21 and the F4U start to roll again after approximately 10 s, because the speed changes. Hold the wings level, or press again.
The C172 and the Bf 109 have neither trim, and the PA-28 has no aileron trim. Hold the wings level in these aircraft.
In a bank, the trim is still the trim for level wings. The aircraft then sinks slowly.

A start in the air has the trims of its speed on each axis that the cockpit can trim.
On final and at a place on the map, it also has the power for level flight. A round of Air Combat starts with the throttle at 85%.

`//session:level_trim_test` gives the height after 10, 30, and 60 s for each aircraft in seven situations.
It also presses in level flight at each position of the flaps, and after the flaps move with the throttle unchanged.

## Autothrottle

The autothrottle (`src/autothrottle.rs`) holds an airspeed with the throttle. Above 25,000 ft a jet holds a Mach number.
The Autothrottle row on the [panel](#panel) engages it at the selected speed, or at the present speed if none is selected.
The instrument line shows `AT` and the speed in green. It shows `AT CLIMB` or `AT IDLE` while FLC holds the speed. `AT` shows in amber for 3 s after a disconnect or a refused engagement.

Throttle input from the pilot disconnects the autothrottle. The throttle then moves from its present position.
It also disconnects without a running engine. The autopilot stays engaged.
At touchdown the autothrottle closes the throttle and disconnects. The autobrake and the armed spoilers then operate.

The control law has no gains for an aircraft:

1. It reads the thrust and the acceleration. The difference is the force that the aircraft flies against.
2. It adds the force for the acceleration that the speed error needs. The limit is 2 kt/s.
3. It finds the throttle for this thrust on the engine model of the aircraft.

While the autopilot changes the altitude in FLC, the autothrottle sets full permitted power (`CLIMB`) or idle (`IDLE`).
It moves the thrust only as fast as the climb or the descent takes up its power. Thus the airspeed stays at the selected value.
The autopilot knows the climb that this power will give, and goes to it at once.
Where the power is not sufficient for a climb, the autopilot keeps the selected speed first. It climbs with the power that remains.

| Limit | Value |
|---|---|
| Least speed | 1.2 times the stall speed, for the mass, the flaps, and the load factor |
| Most speed | 5 kt below the limit speed of the airframe, the flaps, or the gear. The position of the flap lever counts. |
| Piston power | The power without a time limit, where a source gives it (F4U: 1,675 hp) |
| Turbofan thrust | The maximum continuous thrust, where a source gives it (737: 115.21 kN) |
| Afterburner | Off, unless the selected speed is supersonic |

`src/stall.rs` finds the stall speed at each flap position on the flight model, a small part in each frame.
The present flap position is the first. This takes some seconds after engagement.

After it settles, `//session:modes_test` permits these errors. In the living air they apply for 95 % of the time:

| Value | Still air | Living air | Source |
|---|---|---|---|
| Airspeed | 3 kt | 10 kt | FAA-S-ACS-11A |
| Altitude | 65 ft | 100 ft | FAA AC 91-85B, FAA-S-ACS-11A |
| Heading | 10° | 10° | FAA-S-ACS-11A |

In still air the throttle does not move by more than 0.05 at a constant speed.
The airliners also decrease speed through each flap position to the published reference speed, and land with the autothrottle engaged.

In moderate turbulence a downdraught can take more power than a light aircraft has.
There the test permits 300 ft for 95 % of the time, and no stall and no disconnect.

## Automatic rudder

The automatic rudder holds the slip at zero while the feet of the pilot are off the pedals. It is a [setting](../app/flight-settings.md), off by default.
It pushes the pedals with the force of a pilot (`Controls::yaw`). The force, the travel, and the damage of the rudder limit it as they limit the pilot.
[auto_rudder.rs](src/auto_rudder.rs) has its rules and its numbers.

| Condition | Automatic rudder |
|---|---|
| The pilot pushes a pedal or turns the twist | Off in 0.2 s. It starts again 1 s after the pilot stops, and has its full force 2 s later. |
| The wheels are on the ground | Off |
| The airspeed is less than 1.3 times the stall speed at the present load factor | Off |
| The airspeed is from 1.3 to 1.5 times that stall speed | Part of its force |
| The flow starts to leave the wing | Part of its force, then off |
| The autopilot is on | Off. The autopilot has its own rudder. |
| The aircraft is a helicopter | None |

- Near the stall, the steady force against the propeller decreases in 2 s. A faster decrease turns the nose and can start a spin.
- It measures the effect of the pedals and of a slip on the flight model four times per second. Thus no aircraft has its own gains.
- A pedal force of less than 2 % does not stop it.
- The yaw damper of an aircraft operates at the same time.
- After a start, it waits for the [stall speeds](src/stall.rs), which take some seconds to calculate.

`//session:auto_rudder_test` compares each aircraft with the same flight without it: rolls, turns, spins, a kick of the pedals, slips, and landings in a crosswind.

## FMS

The FMS (`src/fms.rs`) flies the aircraft along a [flight path](../flightpath/README.md) in time, for example a recorded flight.
It gives the autopilot and the autothrottle their targets, and moves the flaps, the gear, and the airbrake.
It never moves the aircraft itself. `Fms::off` gives the distance from the path, and `Fms::beyond` tells what the aircraft cannot do.

`flight::tick_along` advances a flight with a path. `flight::begin_on` starts a flight in the air on a path at a time.
NAV and VNAV on the [panel](#panel) engage it. NAV alone flies the track. The vertical mode, the speed, and the levers then stay with the pilot.

These pilot inputs disconnect parts of it at once. The controls do not jump:

- Stick or pitch trim input disconnects the FMS and the autopilot. The autothrottle holds its speed.
- Throttle input disconnects the autothrottle. The FMS continues to fly the track and the height.
- A new lateral mode disconnects the FMS. A new vertical mode or speed ends VNAV, and NAV continues.

| Function | Rule |
|---|---|
| Track | It returns to the path at 45° or less. It corrects for wind. |
| Bank | 35° or less in a transport, 45° or less in other aircraft. It keeps the stall margin. |
| Height | It changes the climb at 0.1 g or less. |
| Time | It flies up to 15 % faster or slower than the path to be on time. |
| Flaps | It sets the first flap position at which the speed is 1.3 times the stall speed. |
| Gear | Down 120 s before the path lands |
| Airbrake | Out when the aircraft is 10 kt too fast at idle |
| Ground | It stays 200 ft above the ground below the aircraft. It does not look ahead. |

At 200 ft before a landing, and at the end of the path, the FMS disconnects. The autopilot then holds the height and the heading.
The FMS does not fly a take-off, a landing, or a taxi route.

`//session:fms_test`, and the tests of the airliners (for example `b738_fms_test`), fly each aircraft along a pattern with times, in still air, in wind, and in living air. It permits these errors:

| Value | Limit | Source |
|---|---|---|
| Across the path | 0.25 NM for 95 % of the time, 30 m always | FAA AC 90-105A |
| Height | 75 ft in still air and wind, 160 ft in living air | FAA AC 90-105A, AC 20-138D |
| Time | 10 s for 95 % of the time | RTCA SC-227, in NASA/TM-2020-5005117 |
| Airspeed | 10 kt for 95 % of the time | FAA-S-ACS-11A |

In moderate turbulence each aircraft stays within 30 m across, does not stall, and returns to the height and the time at the end.
The tests also cover the take-over, a return to the path, an approach, points 30 s apart, and a gap of an hour.
On a path that no aircraft can follow, each aircraft stays above the ground and inside its limits, and continues.
