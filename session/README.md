# Flight session

The session crate holds the state of one flight and advances it one frame at a time (`flight::tick`).
It has no browser code. The page, the native program, and the tests call the same functions.

## Autopilot

The autopilot is a wing leveller (`src/autopilot.rs`).
It holds the wings level, holds the nose on the horizon (pitch attitude zero), and sets full throttle.
The aircraft then flies straight ahead. The autopilot does not hold altitude or heading.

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
The instrument line shows `AP` in green while the autopilot is engaged.
`AP` shows in amber for 3 s after a disconnect or a refused engagement.

### Throttle

The autopilot sets the throttle to 100 % and holds it there.
Throttle input from the pilot has no effect while the autopilot is engaged. The touch POWER slider returns to 100 %.
After a disconnect, the throttle stays at 100 % until the pilot moves it. No device has a throttle lever with a fixed position, so nothing needs to be matched.

### Control law

The autopilot uses the same controls as the pilot: stick and pedal forces as a fraction of the pilot force (`sim::controls`).
Control forces, trim, surface stops, and hinge moments apply to the autopilot as they apply to the pilot.

- An outer loop changes the attitude error into body rates.
- An inner loop changes the rate error into forces. It uses incremental nonlinear dynamic inversion (Sieberling, Chu and Mulder, J. Guidance, Control and Dynamics 33(6), 2010).
- The inner loop measures the control effectiveness from the flight model every 0.1 s. It changes each force by a small amount and reads the angular acceleration from `sim::rates`. Thus no aircraft has its own gains.
- The autopilot calculates forces 50 times per second. It runs before each simulation step, so its result does not change with the frame rate.

| Axis | Command | Limit |
|---|---|---|
| Roll | Bank rate = −1.0/s × bank | 10°/s |
| Pitch | Pitch rate = −0.6/s × pitch | 4°/s; load factor 0.5 g to 1.5 g |
| Yaw | Turn rate of a coordinated turn, plus lateral specific force to zero (ball centred) | — |

At more than 60° of bank, the autopilot rolls before it pulls.

### Trim

The autopilot moves each trim that the cockpit has, to remove the force that it holds on that axis.
The PC-21 has pitch, aileron, and rudder trims. The 172S has only a pitch trim.
On an axis without a trim, the autopilot continues to hold the force.

The autopilot measures the effect of each trim every 0.1 s, as it measures the effect of each force.
It moves each trim toward the position that gives the effect of the held force.
The time constant is 3 s. The maximum rate is 2 % of the trim travel per second.
While the pilot moves the rudder, the rudder trim stays where it is.

After a disconnect, the PC-21 is in trim on all three axes for full throttle with the nose on the horizon.
The 172S is in trim in pitch only. When the pilot releases the rudder force that the autopilot held, it rolls at approximately 0.5° per second.
Trim input from the pilot on any axis disconnects the autopilot. Thus the pilot trim and the autopilot trim do not move against each other.
Aircraft Actions shows the aileron trim and the rudder trim as they move.

### Limits

The autopilot does not pull into a stall.
It reads the attached flow fraction of the main wing that the section model calculates for the current angle of attack.
Below 0.9, the autopilot lowers the nose, whatever the horizon command.
Below 0.75 for 1 s, or with the wing stalled, the autopilot disconnects and shows amber `AP`.

The autopilot has no speed limit. With full throttle and the nose on the horizon, an aircraft accelerates to the speed where thrust equals drag.

### Scripts and start

A script engages the autopilot with `flight::apply(..., Command::ToggleAutopilot)`.
The address switch `autopilot` engages it at the start (`app/src/start.rs`).

### Tests

- `//session:autopilot_test` flies each aircraft from cruise, from a 45° bank and 15° pitch upset, from a 60° bank and 10° nose-down upset, from a slow climb at full power, in a crosswind, and in moderate turbulence.
  After 60 s, it disconnects the autopilot and flies 20 s hands off.
  In still air, the bank and heading changes stay below 10° and 8° in the PC-21, and below 15° and 20° in the 172S.
  Each trim stays within its travel. The trimmed forces at the disconnect are less than 0.01.
  It also tests the ground refusal, the long and short press, the key, the list row, and the disconnect by pilot input.
- `//app:autopilot_test` tests the long and short press on touch and on a gamepad, and the key, on the page.
