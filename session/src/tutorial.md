# ezfs first-flight tutorial: the script

This file is the source of every string the learner sees in the tutorial.
`session/src/tutorial.rs` reads it when the program is built. The game draws
the strings in capitals at one text size, in the menu font.

Format, kept stable so the edited file can be read back by a program:
- `## <id> <name>`: one heading per step or per group of strings. Do not change headings.
- `keys:`, `mouse:`, `pad:`, `stick:`, `touch:`: the words shown on that device family, one line each.
  `mouse:` is used when the player flies with the mouse; `pad:` is any gamepad and the Steam Deck.
  `stick:` is a joystick. On its lines, `[TRIGGER]`, `[ACTIONS]` and `[PAUSE]` name a control by what it does.
  In the fighter lessons, `[VIEW]` is the button of the locked view, or the camera button if there is none.
  The game shows the name that the joystick in use has there. `[STICK]`, `[TWIST]` and `[THROTTLE]` stay.
- `text:`: the same words on every device.
- `[NAME]`: a control's label that the game reads from its own data (key and
  button labels from `input/devices/`, touch labels from `touch::Control::label`), drawn as a keycap.
  Keep each bracket and its contents exactly; you may move it in the sentence.
  On `pad:` lines, `[A]` `[B]` `[X]` `[Y]` `[L1]` `[R1]` `[L2]` `[R2]` and `[START]` name a button
  by its place on a standard pad. The game shows the name that the pad in use prints there:
  `[START]` is `≡` on a Steam Deck, `[X]` is `□` on a PlayStation pad.
- `(not shown)`: this device family does not see the step.
- `done (not shown):`: what the learner must do for the step to end. Context for the editor; the learner never sees it.
- `{n}` and `{of}`: numbers the game fills in.

Steps: 00 to 12 on every device (13 steps, the intro not counted: 12), and 01K on keys only (keys: 14 steps, 13 counted).
11b is not a step: it replaces the words of step 11 after a short press opens the Aircraft Actions list.
A step ends when the learner has used its control and seen what it does. Only a crash, a stall that is not recovered, or the wheels off the pavement on the ground sends the learner back (TRY AGAIN).
12b is not a step: it is the second sentence of step 12, shown in the pause menu, and the counter stays at 12/12 (13/13 on keys).

## 00 intro
text: THIS FLIGHT TAKES ABOUT TWO MINUTES.
done (not shown): choose START (SKIP ends the tutorial).

## 01 pitch
keys: HOLD [S], THEN [W] TO MOVE THE ELEVATOR. IN FLIGHT, [S] RAISES THE NOSE.
mouse: MOVE THE ELEVATOR WITH THE MOUSE: TOWARD YOU, THEN AWAY. PULL TOWARD YOU FOR NOSE UP IN FLIGHT.
pad: MOVE [L STICK] BACK, THEN FORWARD TO MOVE THE ELEVATOR. IN FLIGHT, BACK RAISES THE NOSE.
stick: MOVE [STICK] BACK, THEN FORWARD TO MOVE THE ELEVATOR. IN FLIGHT, BACK RAISES THE NOSE.
touch: MOVE [PITCH · ROLL] DOWN, THEN UP. IN FLIGHT, DOWN RAISES THE NOSE.
done (not shown): pull and push the pitch control past half its force, each way. The aircraft is parked, so the nose does not move: the learner sees the elevator (bracketed, on the tail, in the chase view) move with the control, and two squares fill, one for each way.

## 01K tap
keys: HOLD FOR FULL FORCE. RELEASE TO STOP THE PULL. TAP FOR A SMALL PULL. TAP [S] THREE TIMES.
mouse: (not shown)
pad: (not shown)
stick: (not shown)
touch: (not shown)
done (not shown): three taps of S, each let go before the pitch force reaches full (held under 2/3 s). Or six presses of any length, or 12 s in the step once a press has been let go: the learner has seen the bar rise and fall. The bar shows the force rise while the key is held and fall when it is let go; a square fills for each tap. Nothing here is a mistake, and the step shows no failure. Facts the words must stay true to: a held key builds to full force in 2/3 s; released, the force is gone within 1/3 s and the nose stops being pulled (it does not spring back).

## 02 roll
keys: HOLD [A], THEN [D] TO MOVE THE AILERONS. IN FLIGHT, THEY TILT THE WINGS.
mouse: MOVE THE MOUSE LEFT, THEN RIGHT TO MOVE THE AILERONS. IN FLIGHT, THEY TILT THE WINGS.
pad: MOVE [L STICK] LEFT, THEN RIGHT TO MOVE THE AILERONS. IN FLIGHT, THEY TILT THE WINGS.
stick: MOVE [STICK] LEFT, THEN RIGHT TO MOVE THE AILERONS. IN FLIGHT, THEY TILT THE WINGS.
touch: MOVE [PITCH · ROLL] LEFT, THEN RIGHT. IN FLIGHT, THE WINGS TILT.
done (not shown): move the roll control past half its force, each way. The aircraft is parked, so the wings do not tilt: the learner sees the ailerons (bracketed, at the wing tips) move with the control.

## 03 yaw
keys: HOLD [Q], THEN [E] TO MOVE THE RUDDER. THIS ALSO STEERS THE NOSE WHEEL.
mouse: HOLD [Q], THEN [E] TO MOVE THE RUDDER. THIS ALSO STEERS THE NOSE WHEEL.
pad: PRESS [L2], THEN [R2] TO MOVE THE RUDDER. THIS ALSO STEERS THE NOSE WHEEL.
stick: TURN [TWIST] LEFT, THEN RIGHT TO MOVE THE RUDDER. THIS ALSO STEERS THE NOSE WHEEL.
touch: MOVE [YAW] LEFT AND RIGHT TO MOVE THE RUDDER AND NOSE WHEEL.
done (not shown): move the rudder past half its force, each way. The aircraft is parked, so the nose does not turn: the learner sees the rudder (bracketed, on the tail fin) and the nose wheel move. The rudder pedals also steer the nose wheel, which step 06 uses.

## 04 brake
keys: HOLD [SPACE] TO APPLY THE BRAKES.
mouse: HOLD [SPACE] TO APPLY THE BRAKES.
pad: HOLD [A] TO APPLY THE BRAKES.
stick: HOLD [TRIGGER] TO APPLY THE BRAKES.
touch: HOLD [BRAKE] TO APPLY THE BRAKES.
done (not shown): hold the brakes for 0.5 s; this also releases the parking brake.

## 05 power
keys: RELEASE [SPACE]. HOLD [R] FOR FULL POWER.
mouse: RELEASE [SPACE]. HOLD [R] FOR FULL POWER.
pad: RELEASE [A]. PRESS [R1] TWICE FOR FULL POWER.
stick: RELEASE [TRIGGER]. PUSH [THROTTLE] FULLY FORWARD.
touch: RELEASE [BRAKE]. SLIDE [POWER] TO THE TOP.
done (not shown): the brakes released and the throttle at 95 % or more. The learner is still holding the brake from step 04 when this step starts; the parking brake is already off (step 04 released it), and the tutorial no longer holds the throttle at idle. With the brake held the aircraft does not move, so the step waits for both.

## 06 roll-out
keys: TAP [Q] OR [E] TO FOLLOW THE LINE AS AIRSPEED (IAS) RISES.
mouse: TAP [Q] OR [E] TO FOLLOW THE LINE AS AIRSPEED (IAS) RISES.
pad: STEER STRAIGHT WITH [L2] AND [R2] AS AIRSPEED (IAS) RISES.
stick: STEER STRAIGHT WITH [TWIST] AS AIRSPEED (IAS) RISES.
touch: STEER STRAIGHT WITH [YAW] AS AIRSPEED (IAS) RISES.
done (not shown): the indicated airspeed (IAS) at 50 kt. The centre of the aircraft past the pavement's edge is a mistake: one main wheel is then on the grass.

## 07 rotate
keys: AT 55 KNOTS, TAP [S] UNTIL THE NOSE RISES.
mouse: AT 55 KNOTS, GENTLY MOVE THE MOUSE TOWARD YOU.
pad: AT 55 KNOTS, GENTLY PULL [L STICK] BACK.
stick: AT 55 KNOTS, GENTLY PULL [STICK] BACK.
touch: AT 55 KNOTS, GENTLY SLIDE [PITCH · ROLL] DOWN.
done (not shown): all wheels off the ground for 2 s. There is no speed or pitch limit; a tail strike is a crash and is a mistake.

## 08 climb
keys: TAP [S] OR [W] FOR NOSE JUST ABOVE THE HORIZON AS ALT RISES.
mouse: KEEP THE NOSE JUST ABOVE THE HORIZON (ALT RISES, VS SHOWS CLIMB RATE).
pad: KEEP THE NOSE JUST ABOVE THE HORIZON (ALT RISES, VS SHOWS CLIMB RATE).
stick: KEEP THE NOSE JUST ABOVE THE HORIZON (ALT RISES, VS SHOWS CLIMB RATE).
touch: KEEP THE NOSE JUST ABOVE THE HORIZON (ALT RISES, VS SHOWS CLIMB RATE).
done (not shown): climb to 500 ft above the runway. ALT is altitude, VS is vertical speed.

## 09 turn
keys: TAP [A] TO TILT LEFT. HDG CHANGES. TAP [D] TO LEVEL THE WINGS.
mouse: MOVE THE MOUSE LEFT TO TILT. HDG CHANGES. MOVE RIGHT TO LEVEL THE WINGS.
pad: MOVE [L STICK] LEFT TO TILT. HDG CHANGES. MOVE RIGHT TO LEVEL THE WINGS.
stick: MOVE [STICK] LEFT TO TILT. HDG CHANGES. MOVE RIGHT TO LEVEL THE WINGS.
touch: SLIDE [PITCH · ROLL] LEFT TO TILT. HDG CHANGES. SLIDE RIGHT TO LEVEL.
done (not shown): a bank of 10 degrees or more, the heading (HDG) changed by 5 degrees or more either way, then the wings within 20 degrees of level. On keys a released roll key leaves the bank as it is, so the learner must tap the other key to level. The heading after the turn is free.

## 10 level
keys: TAP [W] TO PUT THE NOSE ON THE HORIZON. THE CLIMB STOPS (VS NEAR 0).
mouse: MOVE THE MOUSE AWAY TO PUT THE NOSE ON THE HORIZON. THE CLIMB STOPS (VS NEAR 0).
pad: PUSH [L STICK] TO PUT THE NOSE ON THE HORIZON. THE CLIMB STOPS (VS NEAR 0).
stick: PUSH [STICK] TO PUT THE NOSE ON THE HORIZON. THE CLIMB STOPS (VS NEAR 0).
touch: SLIDE [PITCH · ROLL] UP TO PUT THE NOSE ON THE HORIZON. THE CLIMB STOPS.
done (not shown): at 500 ft above the runway or higher, the vertical speed within 300 ft/min of zero for 1 s. TRY AGAIN starts the step at 850 ft. The altitude and heading are free.

## 11 hold
keys: PRESS [\] FOR AUTOPILOT (AP). IT HOLDS ALT AND LEVELS WINGS. PITCH OR ROLL TO STOP IT.
mouse: PRESS [\] FOR AUTOPILOT (AP). IT HOLDS ALT AND LEVELS WINGS. MOVE THE MOUSE TO STOP IT.
pad: HOLD [X] FOR HALF A SECOND FOR AUTOPILOT (AP). IT HOLDS ALT AND LEVELS WINGS. MOVE [L STICK] TO STOP IT.
stick: HOLD [ACTIONS] FOR HALF A SECOND FOR AUTOPILOT (AP). IT HOLDS ALT AND LEVELS WINGS. MOVE [STICK] TO STOP IT.
touch: HOLD [MORE] FOR AUTOPILOT (AP). AP HOLDS ALT AND LEVELS WINGS.
done (not shown): engage the autopilot (wings level, altitude hold; the throttle stays where the learner set it). AP, bracketed, lights green. Keys: a press of its key; pad: a press of X for 0.5 s (a shorter press opens the Aircraft Actions list, see 11b); touch: a press of MORE for 0.5 s. A pilot's input on the stick or the trim disconnects it; it cannot engage on the ground.

## 11b hold longer
keys: (not shown)
mouse: (not shown)
pad: A SHORT PRESS OPENS A LIST. HOLD [X] UNTIL AP SHOWS.
stick: A SHORT PRESS OPENS A LIST. HOLD [ACTIONS] UNTIL AP SHOWS.
touch: A TAP OPENS A LIST. HOLD [MORE] UNTIL AP SHOWS.
done (not shown): shown in step 11 in place of its words after a short press opened the Aircraft Actions list. The tutorial closes the list.

## 12 menu
keys: PRESS [P] TO PAUSE FOR RESTART OR TUTORIAL OPTIONS.
mouse: PRESS [P] TO PAUSE FOR RESTART OR TUTORIAL OPTIONS.
pad: PRESS [START] TO PAUSE FOR RESTART OR TUTORIAL OPTIONS.
stick: PRESS [PAUSE] TO PAUSE FOR RESTART OR TUTORIAL OPTIONS.
touch: TAP [PAUSE] TO PAUSE FOR RESTART OR TUTORIAL OPTIONS.
done (not shown): open the pause menu.

## 12b resume
text: SELECT RESUME TO CONTINUE WITH THE AUTOPILOT ON.
done (not shown): choose Resume in the pause menu. The tutorial ends and the normal game continues with the autopilot still on: pausing and resuming do not disconnect it (t3/wing-level-autopilot: the autopilot command is ignored while paused, and only stick or trim input disconnects it). It holds the wings level and the altitude at which it engaged. The throttle stays the learner's.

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
done (not shown): shown for 1 s after a mistake (a crash, a stall for 3 s, the wheels off the pavement on the ground); then the step starts again from its start position.

## end
text: AP HOLDS ALT, NOT HDG. MOVE THE STICK TO DISCONNECT AP.
keys: AP HOLDS ALT, NOT HDG. PITCH OR ROLL TO DISCONNECT AP.
mouse: AP HOLDS ALT, NOT HDG. MOVE THE MOUSE TO DISCONNECT AP.
done (not shown): shown for 2 s after the tutorial ends; then nothing. The autopilot stays on until the learner moves the stick or the trim. It does not steer: the learner must turn away from the hills.

## pause menu rows
text: TUTORIAL
text: TUTORIAL {n}/{of}
text: END TUTORIAL
done (not shown): "TUTORIAL" is the row that starts the tutorial (after Restart on runway and Restart on final). While the tutorial runs the row shows the step; left and right on it go to the previous or next step, OK starts this step again. END TUTORIAL stops the tutorial and gives back the flight the player had.

## first visit
keys: TUTORIAL [P]
mouse: TUTORIAL [P]
pad: TUTORIAL [START]
stick: TUTORIAL [PAUSE]
touch: TUTORIAL
done (not shown): the prompt, on each visit until the player has completed the tutorial. A click or a tap on it starts the tutorial. The key or the button opens the pause menu, which has the TUTORIAL row.
