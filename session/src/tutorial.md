# ezfs first-flight tutorial: the script

This file is the source of every string the learner sees in the tutorial.
`session/src/tutorial.rs` reads it when the program is built. The game draws
the strings in capitals at one text size, in the menu font.

Format, kept stable so the edited file can be read back by a program:
- `## <id> <name>`: one heading per step or per group of strings. Do not change headings.
- `keys:`, `mouse:`, `pad:`, `touch:`: the words shown on that device family, one line each.
  `mouse:` is used when the player flies with the mouse; `pad:` is any gamepad and the Steam Deck.
- `text:`: the same words on every device.
- `[NAME]`: a control's label that the game reads from its own data (key and
  button labels from `BINDINGS`, touch labels from `touch::Control::label`), drawn as a keycap.
  Keep each bracket and its contents exactly; you may move it in the sentence.
- `(not shown)`: this device family does not see the step.
- `done (not shown):`: what the learner must do for the step to end. Context for the editor; the learner never sees it.
- `{n}` and `{of}`: numbers the game fills in.

Steps: 00 to 12 on every device (13 steps, the intro not counted: 12), and 01K on keys only (keys: 14 steps, 13 counted).
12b is not a step: it is the second sentence of step 12, shown in the pause menu, and the counter stays at 12/12 (13/13 on keys).

## 00 intro
text: ALLOW ABOUT TWO MINUTES FOR YOUR FIRST FLIGHT.
done (not shown): choose START (SKIP ends the tutorial).

## 01 pitch
keys: HOLD [S], THEN [W] TO MOVE THE ELEVATOR. IN FLIGHT, [S] RAISES THE NOSE.
mouse: MOVE THE ELEVATOR WITH THE MOUSE: TOWARD YOU, THEN AWAY. PULL TOWARD YOU FOR NOSE UP IN FLIGHT.
pad: MOVE [L STICK] BACK, THEN FORWARD TO MOVE THE ELEVATOR. IN FLIGHT, BACK RAISES THE NOSE.
touch: MOVE [PITCH · ROLL] DOWN, THEN UP TO MOVE THE ELEVATOR. IN FLIGHT, DOWN RAISES THE NOSE.
done (not shown): pull and push the pitch control past half its force, each way. The aircraft is parked, so the nose does not move: the learner sees the elevator (bracketed, on the tail, in the chase view) move with the control, and two squares fill, one for each way.

## 01K tap
keys: HOLD FOR FULL FORCE OR RELEASE TO STOP THE PULL. TAP QUICKLY FOR A SMALL PULL. TAP [S] TO KEEP THE BAR ON THE MARK.
mouse: (not shown)
pad: (not shown)
touch: (not shown)
done (not shown): by tapping S, keep the pitch force (shown as a bar) on a mark between one fifth and two fifths of full for 2 s. Facts the words must stay true to: a held key builds to full force in 2/3 s; released, the force is gone within 1/3 s and the nose stops being pulled (it does not spring back).

## 02 roll
keys: HOLD [A], THEN [D] TO MOVE THE AILERONS. IN FLIGHT, THEY TILT THE WINGS.
mouse: MOVE THE MOUSE LEFT, THEN RIGHT TO MOVE THE AILERONS. IN FLIGHT, THEY TILT THE WINGS.
pad: MOVE [L STICK] LEFT, THEN RIGHT TO MOVE THE AILERONS. IN FLIGHT, THEY TILT THE WINGS.
touch: MOVE [PITCH · ROLL] LEFT, THEN RIGHT TO MOVE THE AILERONS. IN FLIGHT, THEY TILT THE WINGS.
done (not shown): move the roll control past half its force, each way. The aircraft is parked, so the wings do not tilt: the learner sees the ailerons (bracketed, at the wing tips) move with the control.

## 03 yaw
keys: HOLD [Q], THEN [E] TO MOVE THE RUDDER. THIS ALSO STEERS THE NOSE WHEEL.
mouse: HOLD [Q], THEN [E] TO MOVE THE RUDDER. THIS ALSO STEERS THE NOSE WHEEL.
pad: PRESS [L2], THEN [R2] TO MOVE THE RUDDER. THIS ALSO STEERS THE NOSE WHEEL.
touch: MOVE [YAW] LEFT, THEN RIGHT TO MOVE THE RUDDER. THIS ALSO STEERS THE NOSE WHEEL.
done (not shown): move the rudder past half its force, each way. The aircraft is parked, so the nose does not turn: the learner sees the rudder (bracketed, on the tail fin) and the nose wheel move. The rudder pedals also steer the nose wheel, which step 06 uses.

## 04 brake
keys: HOLD [SPACE] TO APPLY THE BRAKES.
mouse: HOLD [SPACE] TO APPLY THE BRAKES.
pad: HOLD [A] TO APPLY THE BRAKES.
touch: HOLD [BRAKE] TO APPLY THE BRAKES.
done (not shown): hold the brakes for 0.5 s; this also releases the parking brake.

## 05 power
keys: RELEASE [SPACE]. HOLD [R] FOR FULL POWER.
mouse: RELEASE [SPACE]. HOLD [R] FOR FULL POWER.
pad: RELEASE [A]. PRESS [R1] TWICE FOR FULL POWER.
touch: RELEASE [BRAKE]. SLIDE [POWER] TO THE TOP.
done (not shown): the brakes released and the throttle at 95 % or more. The learner is still holding the brake from step 04 when this step starts; the parking brake is already off (step 04 released it), and the tutorial no longer holds the throttle at idle. With the brake held the aircraft does not move, so the step waits for both.

## 06 roll-out
keys: TAP [Q] OR [E] TO FOLLOW THE LINE AS AIRSPEED (IAS) RISES.
mouse: TAP [Q] OR [E] TO FOLLOW THE LINE AS AIRSPEED (IAS) RISES.
pad: STEER STRAIGHT WITH [L2] AND [R2] AS AIRSPEED (IAS) RISES.
touch: STEER STRAIGHT WITH [YAW] AS AIRSPEED (IAS) RISES.
done (not shown): stay on the runway until the indicated airspeed (IAS) is 50 kt.

## 07 rotate
keys: AT 55 KNOTS, TAP [S] UNTIL THE NOSE RISES.
mouse: AT 55 KNOTS, GENTLY MOVE THE MOUSE TOWARD YOU.
pad: AT 55 KNOTS, GENTLY PULL [L STICK] BACK.
touch: AT 55 KNOTS, GENTLY SLIDE [PITCH · ROLL] DOWN.
done (not shown): at 55 kt raise the nose gently until all wheels are off the ground for 2 s.

## 08 climb
keys: TAP [S] OR [W] FOR NOSE JUST ABOVE THE HORIZON AS ALT RISES.
mouse: KEEP THE NOSE JUST ABOVE THE HORIZON (ALT RISES, VS SHOWS CLIMB RATE).
pad: KEEP THE NOSE JUST ABOVE THE HORIZON (ALT RISES, VS SHOWS CLIMB RATE).
touch: KEEP THE NOSE JUST ABOVE THE HORIZON (ALT RISES, VS SHOWS CLIMB RATE).
done (not shown): climb to 300 ft above the runway. ALT is altitude, VS is vertical speed.

## 09 turn
keys: TAP [A] TO TURN LEFT. WHEN HDG IS ABOUT 10 LESS, TAP [D] TO LEVEL.
mouse: MOVE THE MOUSE LEFT. WHEN HDG IS ABOUT 10 LESS, MOVE RIGHT TO LEVEL.
pad: MOVE [L STICK] LEFT. WHEN HDG IS ABOUT 10 LESS, MOVE RIGHT TO LEVEL.
touch: SLIDE [PITCH · ROLL] LEFT. WHEN HDG IS ABOUT 10 LESS, SLIDE RIGHT TO LEVEL.
done (not shown): turn LEFT until the heading (HDG) has changed by 10 degrees, then make the wings level (bank under 10 degrees). On keys a released roll key leaves the bank as it is, so the learner must tap the other key to level. A heading more than 20 degrees left of the runway's is a mistake: further left, the flight at the end goes to the hills.

## 10 level
keys: KEEP HDG STEADY WITH [A] OR [D]. AT 1000 FT, TAP [W] FOR NOSE ON THE HORIZON (VS NEAR 0).
mouse: MOVE THE MOUSE SIDEWAYS TO HOLD HDG. AT 1000 FT, SET THE NOSE ON THE HORIZON (VS NEAR 0).
pad: HOLD HDG WITH [L STICK]. AT 1000 FT, SET THE NOSE ON THE HORIZON (VS NEAR 0).
touch: HOLD HDG WITH [PITCH · ROLL]. AT 1000 FT, SET THE NOSE ON THE HORIZON.
done (not shown): above 900 ft, keep the vertical speed within 200 ft/min of zero for 3 s.

## 11 hold
keys: PRESS [\] FOR AUTOPILOT UNTIL YOU MOVE THE STICK OR TRIM.
mouse: PRESS [\] FOR AUTOPILOT UNTIL YOU MOVE THE STICK OR TRIM.
pad: USE [HOLD X] FOR AUTOPILOT UNTIL YOU MOVE THE STICK OR TRIM.
touch: HOLD [MORE] FOR AUTOPILOT UNTIL YOU MOVE THE STICK OR TRIM.
done (not shown): engage the autopilot (wings level, altitude hold, full power). Keys: a press of its key; pad: a long press of X (the label "HOLD X" comes from the game); touch: a long press of MORE. A pilot's input on the stick or the trim disconnects it; it cannot engage on the ground.

## 12 menu
keys: PRESS [P] TO PAUSE FOR RESTART OR TUTORIAL OPTIONS.
mouse: PRESS [P] TO PAUSE FOR RESTART OR TUTORIAL OPTIONS.
pad: PRESS [START] TO PAUSE FOR RESTART OR TUTORIAL OPTIONS.
touch: TAP [PAUSE] TO PAUSE FOR RESTART OR TUTORIAL OPTIONS.
done (not shown): open the pause menu.

## 12b resume
text: SELECT RESUME TO CONTINUE WITH THE AUTOPILOT ON.
done (not shown): choose Resume in the pause menu. The tutorial ends and the normal game continues with the autopilot still on: pausing and resuming do not disconnect it (t3/wing-level-autopilot: the autopilot command is ignored while paused, and only stick or trim input disconnects it). It holds full power, the wings level and the altitude at which it engaged.

## panel
text: FIRST FLIGHT
text: {n}/{of}
done (not shown): the title and step counter at the top of every step's panel.

## intro choices
text: START
text: SKIP
done (not shown): the two rows under the intro sentence.

## again
text: TRY AGAIN.
done (not shown): shown for 1 s after a mistake (off the runway, a stall, too slow or too fast, a bank over 60 degrees, the ground); then the step starts again from its start position.

## end
text: MOVE THE STICK TO DISCONNECT THE AUTOPILOT.
done (not shown): shown for 2 s after the tutorial ends; then nothing. The autopilot stays on until the learner moves the stick or the trim.

## pause menu rows
text: TUTORIAL
text: TUTORIAL {n}/{of}
text: END TUTORIAL
done (not shown): "TUTORIAL" is the row that starts the tutorial (after Restart on runway and Restart on final). While the tutorial runs the row shows the step; left and right on it go to the previous or next step, OK starts this step again. END TUTORIAL stops the tutorial and gives back the flight the player had.

## first visit
text: TUTORIAL
done (not shown): proposed, not yet agreed (open question 2): on a first visit only, one quiet control with this label until the first flight input or 20 s.
