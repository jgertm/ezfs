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

Steps: 00 to 23 on every device (24 steps, the intro not counted: 23), and 01K on keys only (keys: 24 counted). Step 24 is a go-around: only a poor approach leads to it, and it is not counted.
A section with a `b`, `c`, `d`, or `e` after the number of a step is not a step. Its words replace the words of the step as soon as the learner has done the part before.
A section with a `w` after the number has the cards of the step, one on each line. They show before the step, one idea on each, while the flight stands still.
A card stays until the learner goes on (`go on`). It shows again only if the learner starts the step from the menu.
Steps 12, 13, and 14 start at 3,500 ft again if the learner comes to them below 2,800 ft above the ground.
A step ends when the learner has used its control and seen what it does. No step ends in its first 1.5 s.
Only a crash, a stall that is not recovered, too little height for a stall, or the wheels off the runway sends the learner back (TRY AGAIN).

Sources of the ideas and numbers:
- PHAK: Pilot's Handbook of Aeronautical Knowledge, FAA-H-8083-25B (2016).
- AFH: Airplane Flying Handbook, FAA-H-8083-3C (2021).
- POH: Cessna 172S Information Manual, in `assets/aircraft/c172sp/reference/speeds.toml`.
- The airspeed that the game shows (IAS) is calibrated airspeed. So the words give the calibrated airspeeds of the POH. `session/tests/tutorial.rs` flies them.

## 00 intro
text: PALO ALTO TO SAN CARLOS: 15 MINUTES.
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

## 03w why
text: THE WINGS TURN AN AIRCRAFT. THE RUDDER ONLY SWINGS THE NOSE, TO KEEP IT IN LINE.
done (not shown): rudder and adverse yaw: PHAK p. 6-3, 6-4 and 6-8; the turn: p. 5-22.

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

## 05b power
keys: HOLD [R] FOR FULL POWER.
mouse: HOLD [R] FOR FULL POWER.
pad: PRESS [R1] TWICE FOR FULL POWER.
stick: PUSH [THROTTLE] FULLY FORWARD.
touch: SLIDE [POWER] TO THE TOP.
done (not shown): the words of step 05 when the brakes are off.

## 06w why
text: WINGS LIFT ONLY IN MOVING AIR. AIRSPEED (IAS) IS HOW FAST THE AIR MEETS THEM.
done (not shown): lift from the air that meets the wing: PHAK p. 5-1 to 5-3 and 5-25.

## 06 roll-out
keys: TAP [Q] OR [E] TO FOLLOW THE LINE AS AIRSPEED (IAS) RISES.
mouse: TAP [Q] OR [E] TO FOLLOW THE LINE AS AIRSPEED (IAS) RISES.
pad: STEER STRAIGHT WITH [L2] AND [R2] AS AIRSPEED (IAS) RISES.
stick: STEER STRAIGHT WITH [TWIST] AS AIRSPEED (IAS) RISES.
touch: STEER STRAIGHT WITH [YAW] AS AIRSPEED (IAS) RISES.
done (not shown): the indicated airspeed (IAS) at 50 kt. The centre of the aircraft past the pavement's edge is a mistake: one main wheel is then on the grass.

## 07w why
text: NOSE UP, THE AIR MEETS THE WINGS AT A LARGER ANGLE: THE ANGLE OF ATTACK. THEY LIFT MORE.
done (not shown): the angle of attack is the angle between the wing and the air that meets it: PHAK p. 5-2.

## 07 rotate
keys: AT 55 KNOTS, TAP [S] UNTIL THE NOSE RISES.
mouse: AT 55 KNOTS, GENTLY MOVE THE MOUSE TOWARD YOU.
pad: AT 55 KNOTS, GENTLY PULL [L STICK] BACK.
stick: AT 55 KNOTS, GENTLY PULL [STICK] BACK.
touch: AT 55 KNOTS, GENTLY SLIDE [PITCH · ROLL] DOWN.
done (not shown): all wheels off the ground for 2 s. There is no speed or pitch limit; a tail strike is a crash and is a mistake.

## 08w why
text: POWER MAKES YOU CLIMB. THE NOSE SETS THE AIRSPEED: YOU CLIMB FASTEST NEAR 75 KNOTS.
done (not shown): the climb is from the thrust that is left over: PHAK p. 5-24. The best rate of climb of the 172S is at 74 KIAS: POH section 4.

## 08 climb
keys: TAP [S] OR [W] TO KEEP IAS NEAR 75 AS ALT RISES. NOSE UP: SLOWER.
mouse: RAISE OR LOWER THE NOSE TO KEEP IAS NEAR 75 AS ALT RISES. NOSE UP: SLOWER.
pad: RAISE OR LOWER THE NOSE TO KEEP IAS NEAR 75 AS ALT RISES. NOSE UP: SLOWER.
stick: RAISE OR LOWER THE NOSE TO KEEP IAS NEAR 75 AS ALT RISES. NOSE UP: SLOWER.
touch: RAISE OR LOWER THE NOSE TO KEEP IAS NEAR 75 AS ALT RISES. NOSE UP: SLOWER.
done (not shown): climb to 500 ft above the runway, at any airspeed. ALT is altitude, VS is vertical speed.

## 09w why
text: TILTED WINGS PULL YOU ROUND. LESS OF THEIR LIFT THEN HOLDS YOU UP, SO PULL BACK A LITTLE.
done (not shown): the horizontal part of the lift turns the aircraft, and the vertical part is then less: PHAK p. 5-22. Back pressure in the turn: p. 5-25 and 6-3.

## 09 turn
keys: TAP [D] TO TILT THE WINGS WELL TO THE RIGHT.
mouse: MOVE THE MOUSE RIGHT TO TILT THE WINGS WELL TO THE RIGHT.
pad: MOVE [L STICK] RIGHT TO TILT THE WINGS WELL TO THE RIGHT.
stick: MOVE [STICK] RIGHT TO TILT THE WINGS WELL TO THE RIGHT.
touch: SLIDE [PITCH · ROLL] RIGHT TO TILT THE WINGS WELL TO THE RIGHT.
done (not shown): a bank of 20 degrees or more, either way. To the right is the Bay, and the traffic pattern of runway 31 (NASR).

## 09b pull
keys: TAP [S] TO KEEP THE NOSE UP. HDG CHANGES: YOU TURN.
mouse: PULL THE MOUSE A LITTLE TO KEEP THE NOSE UP. HDG CHANGES: YOU TURN.
pad: PULL [L STICK] A LITTLE TO KEEP THE NOSE UP. HDG CHANGES: YOU TURN.
stick: PULL [STICK] A LITTLE TO KEEP THE NOSE UP. HDG CHANGES: YOU TURN.
touch: SLIDE [PITCH · ROLL] DOWN A LITTLE TO KEEP THE NOSE UP. HDG CHANGES.
done (not shown): the heading (HDG) changed by 15 degrees or more.

## 09c wings level
keys: TAP [A] OR [D] TO LEVEL THE WINGS. THE TURN STOPS.
mouse: MOVE THE MOUSE BACK ACROSS TO LEVEL THE WINGS. THE TURN STOPS.
pad: MOVE [L STICK] THE OTHER WAY TO LEVEL THE WINGS. THE TURN STOPS.
stick: MOVE [STICK] THE OTHER WAY TO LEVEL THE WINGS. THE TURN STOPS.
touch: SLIDE [PITCH · ROLL] THE OTHER WAY TO LEVEL THE WINGS.
done (not shown): the wings within 17 degrees of level. The heading after the turn is free. On keys a released roll key leaves the bank as it is, so the learner must tap the other key.

## 10 level
keys: TAP [W] TO PUT THE NOSE ON THE HORIZON. THE CLIMB STOPS (VS NEAR 0).
mouse: MOVE THE MOUSE AWAY TO PUT THE NOSE ON THE HORIZON. THE CLIMB STOPS (VS NEAR 0).
pad: PUSH [L STICK] TO PUT THE NOSE ON THE HORIZON. THE CLIMB STOPS (VS NEAR 0).
stick: PUSH [STICK] TO PUT THE NOSE ON THE HORIZON. THE CLIMB STOPS (VS NEAR 0).
touch: SLIDE [PITCH · ROLL] UP TO PUT THE NOSE ON THE HORIZON. THE CLIMB STOPS.
done (not shown): at 500 ft above the runway or higher, the vertical speed within 300 ft/min of zero for 1 s. TRY AGAIN starts the step at 850 ft. The altitude and heading are free.

## 11w why
text: WE SKIP THE LONG CLIMB. YOU ARE AT 3,500 FEET, WITH ROOM TO TRY THINGS.
text: THE TRIM IS STILL SET FOR THE CLIMB. THE NOSE RISES WHEN YOU DO NOT PUSH.
text: THE TRIM REMOVES THE PUSH OR THE PULL. THEN THE AIRCRAFT KEEPS ITS SPEED WITHOUT YOUR HAND.
text: SET THE NOSE. SET THE POWER. WAIT FOR THE SPEED. THEN TRIM. DO NOT MOVE THE NOSE WITH THE TRIM.
done (not shown): the step always starts at 3,500 ft over the salt ponds south of the Dumbarton Bridge: under the Class B airspace of San Francisco, which begins at 4,000 ft there. It starts level at 95 kt on the power for it, the trim nose up as for a climb at 75 kt. The attitude first, held with the control, then the trim, until no pressure is needed; to fly the aircraft with the trim is a common fault: AFH p. 3-10. Trim: PHAK p. 6-10.

## 11 hold
keys: TAP [W] AGAIN AND AGAIN TO KEEP VS NEAR 0. THE NOSE RISES WHEN YOU STOP.
mouse: PUSH THE MOUSE A LITTLE TO KEEP VS NEAR 0. YOU MUST KEEP THE PUSH.
pad: PUSH [L STICK] A LITTLE TO KEEP VS NEAR 0. YOU MUST KEEP THE PUSH.
stick: PUSH [STICK] A LITTLE TO KEEP VS NEAR 0. YOU MUST KEEP THE PUSH.
touch: SLIDE [PITCH · ROLL] UP A LITTLE TO KEEP VS NEAR 0. KEEP IT THERE.
done (not shown): a steady push, with the vertical speed within 700 ft/min of zero, for 3 s. The learner feels what the trim is for.

## 11b trim
keys: HOLD [T] TO TRIM NOSE DOWN. STOP WHEN VS STAYS NEAR 0 WITHOUT [W].
mouse: HOLD [T] TO TRIM NOSE DOWN. STOP WHEN VS STAYS NEAR 0 WITHOUT YOUR PUSH.
pad: HOLD THE D-PAD, [↑], TO TRIM NOSE DOWN. STOP WHEN VS STAYS NEAR 0 WITHOUT YOUR PUSH.
stick: USE [TRIM DOWN] TO TRIM NOSE DOWN. STOP WHEN VS STAYS NEAR 0 WITHOUT YOUR PUSH.
touch: HOLD [TRIM DN]. STOP WHEN VS STAYS NEAR 0 WITHOUT YOUR PUSH.
done (not shown): no steady force left, and the vertical speed near zero. The trim moves slowly first, then faster.

## 11c let go
keys: RELEASE [W] AND [S]. THE AIRCRAFT MUST KEEP ITS SPEED FOR 5 SECONDS.
mouse: MOVE THE MOUSE TO THE MIDDLE. THE AIRCRAFT MUST KEEP ITS SPEED FOR 5 SECONDS.
pad: RELEASE [L STICK]. THE AIRCRAFT MUST KEEP ITS SPEED FOR 5 SECONDS.
stick: RELEASE [STICK]. THE AIRCRAFT MUST KEEP ITS SPEED FOR 5 SECONDS.
touch: RELEASE [PITCH · ROLL]. THE AIRCRAFT MUST KEEP ITS SPEED FOR 5 SECONDS.
done (not shown): the control let go for 5 s, with the airspeed within 6 kt and the vertical speed within 700 ft/min of zero. The bar shows the time. If the nose moves, `rises` or `falls` (below) takes the place of these words. After a minute in the step, more vertical speed is near enough: twice as much after two minutes.

## 12w why
text: THE NOSE TRADES AIRSPEED FOR HEIGHT, AND BACK. ONLY POWER GIVES YOU MORE OF BOTH.
done (not shown): the exchange of height and airspeed with the elevator, and the throttle for the total: AFH chapter 4, p. 4-2 and 4-3.

## 12 trade
keys: HOLD [S] TO RAISE THE NOSE UNTIL IAS SHOWS 80. ALT RISES.
mouse: PULL THE MOUSE TO RAISE THE NOSE UNTIL IAS SHOWS 80. ALT RISES.
pad: PULL [L STICK] TO RAISE THE NOSE UNTIL IAS SHOWS 80. ALT RISES.
stick: PULL [STICK] TO RAISE THE NOSE UNTIL IAS SHOWS 80. ALT RISES.
touch: SLIDE [PITCH · ROLL] DOWN: NOSE UP UNTIL IAS SHOWS 80. ALT RISES.
done (not shown): the airspeed at 80 kt or less.

## 12b back
keys: NOW TAP [W] TO LOWER THE NOSE UNTIL IAS SHOWS 95. ALT FALLS.
mouse: NOW PUSH THE MOUSE TO LOWER THE NOSE UNTIL IAS SHOWS 95. ALT FALLS.
pad: NOW PUSH [L STICK] TO LOWER THE NOSE UNTIL IAS SHOWS 95. ALT FALLS.
stick: NOW PUSH [STICK] TO LOWER THE NOSE UNTIL IAS SHOWS 95. ALT FALLS.
touch: NOW SLIDE [PITCH · ROLL] UP: NOSE DOWN UNTIL IAS SHOWS 95.
done (not shown): the airspeed at 95 kt or more again.

## 13w why
text: NEW SPEED, NEW POWER, OR NEW FLAPS: TRIM AGAIN. PILOTS DO THIS DURING ALL OF THE FLIGHT.
text: SLOW AIR LIFTS LESS. TO STAY UP, THE WINGS NEED A LARGER ANGLE OF ATTACK: NOSE HIGHER.
done (not shown): any force that the pilot feels should be from a change that the pilot makes: AFH p. 3-10. From here on the coach asks for trim (`trim-up`, `trim-down`, below). Less airspeed needs a larger angle of attack for the same lift: PHAK p. 5-2 and 5-25.

## 13 slow
keys: HOLD [F] TO CLOSE THE THROTTLE.
mouse: HOLD [F] TO CLOSE THE THROTTLE.
pad: PRESS [L1] TWICE TO CLOSE THE THROTTLE.
stick: PULL [THROTTLE] FULLY BACK.
touch: SLIDE [POWER] TO THE BOTTOM.
done (not shown): the throttle closed.

## 13b hold ALT
keys: TAP [S] TO KEEP ALT. THE NOSE MUST RISE AS IAS FALLS TO 60.
mouse: PULL THE MOUSE TO KEEP ALT. THE NOSE MUST RISE AS IAS FALLS TO 60.
pad: PULL [L STICK] TO KEEP ALT. THE NOSE MUST RISE AS IAS FALLS TO 60.
stick: PULL [STICK] TO KEEP ALT. THE NOSE MUST RISE AS IAS FALLS TO 60.
touch: SLIDE [PITCH · ROLL] DOWN TO KEEP ALT AS IAS FALLS TO 60.
done (not shown): the airspeed at 60 kt or less. Below 1,500 ft above the ground the step starts again.

## 14w why
text: PAST A CERTAIN ANGLE, THE AIR LETS GO OF THE WINGS. THEY LOSE MUCH OF THEIR LIFT: A STALL.
done (not shown): the air separates from the wing past the critical angle of attack: PHAK p. 5-25.

## 14 stall
keys: KEEP HOLDING [S] UNTIL STALL SHOWS.
mouse: PULL THE MOUSE FURTHER UNTIL STALL SHOWS.
pad: KEEP PULLING [L STICK] UNTIL STALL SHOWS.
stick: KEEP PULLING [STICK] UNTIL STALL SHOWS.
touch: KEEP [PITCH · ROLL] DOWN UNTIL STALL SHOWS.
done (not shown): the wing stalled for 0.3 s: the picture shows STALL. The stall is at 1,500 ft above the ground or more: AFH p. 5-16.

## 15w why
text: THIS IS A STALL. PULLING KEEPS YOU IN IT. PUSH: AT A SMALLER ANGLE THE WINGS LIFT AGAIN.
done (not shown): the recovery: first less angle of attack, then wings level and power: AFH p. 5-15 and 5-16.

## 15 recover
keys: HOLD [W] TO LOWER THE NOSE UNTIL STALL IS GONE.
mouse: PUSH THE MOUSE TO LOWER THE NOSE UNTIL STALL IS GONE.
pad: PUSH [L STICK] TO LOWER THE NOSE UNTIL STALL IS GONE.
stick: PUSH [STICK] TO LOWER THE NOSE UNTIL STALL IS GONE.
touch: SLIDE [PITCH · ROLL] UP: NOSE DOWN UNTIL STALL IS GONE.
done (not shown): the wing not stalled for 0.5 s. A second stall brings these words back.

## 15b power
keys: NOW HOLD [R] FOR FULL POWER.
mouse: NOW HOLD [R] FOR FULL POWER.
pad: NOW PRESS [R1] TWICE FOR FULL POWER.
stick: NOW PUSH [THROTTLE] FULLY FORWARD.
touch: NOW SLIDE [POWER] TO THE TOP.
done (not shown): the throttle at 95 % or more.

## 15c level off
keys: ABOVE 60 KNOTS, TAP [S] TO LEVEL OFF: VS NEAR 0.
mouse: ABOVE 60 KNOTS, GENTLY PULL THE MOUSE TO LEVEL OFF: VS NEAR 0.
pad: ABOVE 60 KNOTS, GENTLY PULL [L STICK] TO LEVEL OFF: VS NEAR 0.
stick: ABOVE 60 KNOTS, GENTLY PULL [STICK] TO LEVEL OFF: VS NEAR 0.
touch: ABOVE 60 KNOTS, SLIDE [PITCH · ROLL] DOWN A LITTLE: VS NEAR 0.
done (not shown): 60 kt or more, and no more than 300 ft/min of descent, for 1 s.

## 15d trim
text: YOU CLIMB AT FULL POWER. KEEP IAS NEAR 80. THEN TRIM AGAIN.
done (not shown): no steady force for 3 s at a steady speed, or 25 s. The coach (`trim-up`, `trim-down`) names the direction and the control: it depends on the trim that the learner had in slow flight.

## 16w why
text: THESE WINGS STALL NEAR 53 KNOTS. IN A TURN THEY MUST LIFT MORE: TILTED 60°, THEY STALL NEAR 75.
text: FLAPS BEND THE WINGS: MORE LIFT, SO YOU CAN LAND SLOWER, AND MORE DRAG. THE LIMIT FOR 10° IS 107 KNOTS.
done (not shown): the stall at 2,550 lb: 53 KCAS with the wings level, 75 KCAS at 60 degrees of bank: POH figure 5-3. The load factor there is 2: PHAK p. 5-34. Flaps give more lift and more drag: PHAK p. 6-8. The limit for 10 degrees is 110 KIAS, 107 KCAS: POH section 2.

## 16 flaps
keys: TAP [S] TO SLOW BELOW 100 KNOTS (IAS).
mouse: PULL THE MOUSE TO SLOW BELOW 100 KNOTS (IAS).
pad: PULL [L STICK] TO SLOW BELOW 100 KNOTS (IAS).
stick: PULL [STICK] TO SLOW BELOW 100 KNOTS (IAS).
touch: SLIDE [PITCH · ROLL] DOWN TO SLOW BELOW 100 KNOTS (IAS).
done (not shown): the airspeed at 100 kt or less, or the flaps already down.

## 16b lower
keys: PRESS [X] FOR FLAPS 10°.
mouse: PRESS [X] FOR FLAPS 10°.
pad: PRESS THE D-PAD, [→], FOR FLAPS 10°.
stick: PRESS [FLAPS DOWN] FOR FLAPS 10°.
touch: TAP [FLAPS DN] FOR FLAPS 10°.
done (not shown): the flap lever at 10 degrees or more.

## 16c feel
keys: THE EXTRA LIFT RAISES THE NOSE. TAP [W] TO HOLD IT DOWN.
mouse: THE EXTRA LIFT RAISES THE NOSE. PUSH THE MOUSE A LITTLE TO HOLD IT DOWN.
pad: THE EXTRA LIFT RAISES THE NOSE. PUSH [L STICK] A LITTLE TO HOLD IT DOWN.
stick: THE EXTRA LIFT RAISES THE NOSE. PUSH [STICK] A LITTLE TO HOLD IT DOWN.
touch: THE EXTRA LIFT RAISES THE NOSE. SLIDE [PITCH · ROLL] UP A LITTLE.
done (not shown): 4 s with the flaps down, and no steady force (or 20 s). The coach asks for trim (`trim-down`).

## 16d raise
keys: PRESS [Z] TO RAISE THE FLAPS AGAIN.
mouse: PRESS [Z] TO RAISE THE FLAPS AGAIN.
pad: PRESS THE D-PAD, [←], TO RAISE THE FLAPS AGAIN.
stick: PRESS [FLAPS UP] TO RAISE THE FLAPS AGAIN.
touch: TAP [FLAPS UP] TO RAISE THE FLAPS AGAIN.
done (not shown): the flap lever up.

## 16e trim
text: THE NOSE FALLS WITHOUT THE FLAPS. KEEP IT UP. THEN TRIM AGAIN.
done (not shown): no steady force for 3 s, or 20 s. The coach asks for trim (`trim-up`). The autopilot of the next step moves the trim itself.

## 17 hold
keys: PRESS [\] FOR AUTOPILOT (AP). IT HOLDS ALT AND LEVELS WINGS. PITCH OR ROLL TO STOP IT.
mouse: PRESS [\] FOR AUTOPILOT (AP). IT HOLDS ALT AND LEVELS WINGS. MOVE THE MOUSE TO STOP IT.
pad: HOLD [X] FOR HALF A SECOND FOR AUTOPILOT (AP). IT HOLDS ALT AND LEVELS WINGS. MOVE [L STICK] TO STOP IT.
stick: HOLD [ACTIONS] FOR HALF A SECOND FOR AUTOPILOT (AP). IT HOLDS ALT AND LEVELS WINGS. MOVE [STICK] TO STOP IT.
touch: HOLD [MORE] FOR AUTOPILOT (AP). AP HOLDS ALT AND LEVELS WINGS.
done (not shown): engage the autopilot (wings level, altitude hold; the throttle stays where the learner set it). AP, bracketed, lights green. Keys: a press of its key; pad: a press of X for 0.5 s (a shorter press opens the Aircraft Actions list, see 17b); touch: a press of MORE for 0.5 s. A pilot's input on the stick or the trim disconnects it; it cannot engage on the ground.

## 17b hold longer
keys: (not shown)
mouse: (not shown)
pad: A SHORT PRESS OPENS A LIST. HOLD [X] UNTIL AP SHOWS.
stick: A SHORT PRESS OPENS A LIST. HOLD [ACTIONS] UNTIL AP SHOWS.
touch: A TAP OPENS A LIST. HOLD [MORE] UNTIL AP SHOWS.
done (not shown): shown in step 17 in place of its words after a short press opened the Aircraft Actions list. The tutorial closes the list.

## 18 menu
keys: PRESS [P] TO PAUSE FOR RESTART OR TUTORIAL OPTIONS.
mouse: PRESS [P] TO PAUSE FOR RESTART OR TUTORIAL OPTIONS.
pad: PRESS [START] TO PAUSE FOR RESTART OR TUTORIAL OPTIONS.
stick: PRESS [PAUSE] TO PAUSE FOR RESTART OR TUTORIAL OPTIONS.
touch: TAP [PAUSE] TO PAUSE FOR RESTART OR TUTORIAL OPTIONS.
done (not shown): open the pause menu.

## 19w why
text: SAN CARLOS IS YOUR AIRPORT. THE LINE LEADS TO ITS RUNWAY, 30. KEEP THE DIAMOND AHEAD OF YOU.
text: WITH LESS POWER YOU GO DOWN. THE NOSE STILL SETS THE AIRSPEED: LOWER IT, AND YOU KEEP 90 KNOTS.
done (not shown): the way down on less power with the nose for the airspeed: AFH chapter 9, p. 9-3. The way is a straight-in final: no pattern to learn, and the longest time on final to settle. The runway, its slope of 3 degrees and its traffic pattern (right, 800 ft) are in NASR, `third_party/faa_nasr`.

## 19 join
keys: PITCH OR ROLL TO STOP THE AUTOPILOT, AND FOLLOW THE LINE.
mouse: CLICK, THEN MOVE THE MOUSE TO STOP THE AUTOPILOT. FOLLOW THE LINE.
pad: MOVE [L STICK] TO STOP THE AUTOPILOT, AND FOLLOW THE LINE.
stick: MOVE [STICK] TO STOP THE AUTOPILOT, AND FOLLOW THE LINE.
touch: MOVE [PITCH · ROLL] TO STOP THE AUTOPILOT, AND FOLLOW THE LINE.
done (not shown): the autopilot off.

## 19b less power
keys: HOLD [F] A MOMENT: LESS POWER TO GO DOWN.
mouse: HOLD [F] A MOMENT: LESS POWER TO GO DOWN.
pad: PRESS [L1] ONCE: LESS POWER TO GO DOWN.
stick: PULL [THROTTLE] BACK A LITTLE: LESS POWER TO GO DOWN.
touch: SLIDE [POWER] DOWN A LITTLE TO GO DOWN.
done (not shown): the throttle at three quarters or less.

## 19c follow
text: GOOD. FOLLOW THE LINE DOWN: IAS 90, HDG {hdg}.
done (not shown): near the centre line of the final and along it, 3.5 nautical miles from the runway or less. The coach's sections (below) take this sentence's place when something is off.

## 20w why
text: YOU ARE ON FINAL: THE RUNWAY IS STRAIGHT AHEAD. NOW SLOW DOWN. FLAPS HELP: MORE LIFT, MORE DRAG.
done (not shown): flaps on final: AFH chapter 9, p. 9-3.

## 20 approach
keys: HOLD [F] A MOMENT: LESS POWER, AND KEEP THE NOSE UP UNTIL IAS SHOWS 95.
mouse: HOLD [F] A MOMENT: LESS POWER, AND KEEP THE NOSE UP UNTIL IAS SHOWS 95.
pad: PRESS [L1] ONCE: LESS POWER, AND KEEP THE NOSE UP UNTIL IAS SHOWS 95.
stick: PULL [THROTTLE] BACK A LITTLE: LESS POWER, AND KEEP THE NOSE UP UNTIL IAS SHOWS 95.
touch: SLIDE [POWER] DOWN A LITTLE. KEEP THE NOSE UP UNTIL IAS SHOWS 95.
done (not shown): the airspeed at 95 kt or less. The limit for 10 degrees is 107.

## 20b flaps 10
keys: PRESS [X] FOR FLAPS 10°.
mouse: PRESS [X] FOR FLAPS 10°.
pad: PRESS THE D-PAD, [→], FOR FLAPS 10°.
stick: PRESS [FLAPS DOWN] FOR FLAPS 10°.
touch: TAP [FLAPS DN] FOR FLAPS 10°.
done (not shown): the flap lever at 10 degrees or more.

## 20c slow to 75
keys: TAP [S] UNTIL IAS SHOWS 75. FOLLOW THE LINE.
mouse: PULL THE MOUSE A LITTLE UNTIL IAS SHOWS 75. FOLLOW THE LINE.
pad: PULL [L STICK] A LITTLE UNTIL IAS SHOWS 75. FOLLOW THE LINE.
stick: PULL [STICK] A LITTLE UNTIL IAS SHOWS 75. FOLLOW THE LINE.
touch: SLIDE [PITCH · ROLL] DOWN A LITTLE UNTIL IAS SHOWS 75. FOLLOW THE LINE.
done (not shown): the airspeed at 82 kt or less, or 1.7 nautical miles to go. The POH gives 65 to 75 KIAS for an approach with the flaps up.

## 21w why
text: LAND WITH FULL FLAPS, 30°, AT 65 KNOTS. THE LIMIT FOR THEM IS 85.
text: THE POINT THAT STAYS STILL IN THE PICTURE IS WHERE YOU WILL ARRIVE. KEEP IT AT THE START OF THE RUNWAY.
done (not shown): the aiming point: AFH chapter 9, p. 9-4. The POH gives 60 to 70 KIAS for an approach with the flaps down, and 85 as the limit.

## 21 final
keys: HOLD [F] A MOMENT: LESS POWER UNTIL IAS IS BELOW 80.
mouse: HOLD [F] A MOMENT: LESS POWER UNTIL IAS IS BELOW 80.
pad: PRESS [L1] ONCE: LESS POWER UNTIL IAS IS BELOW 80.
stick: PULL [THROTTLE] BACK A LITTLE: LESS POWER UNTIL IAS IS BELOW 80.
touch: SLIDE [POWER] DOWN A LITTLE: LESS POWER UNTIL IAS IS BELOW 80.
done (not shown): the airspeed at 80 kt or less.

## 21b flaps 30
keys: PRESS [X] TWICE FOR FLAPS 30°.
mouse: PRESS [X] TWICE FOR FLAPS 30°.
pad: PRESS THE D-PAD, [→], TWICE FOR FLAPS 30°.
stick: PRESS [FLAPS DOWN] TWICE FOR FLAPS 30°.
touch: TAP [FLAPS DN] TWICE FOR FLAPS 30°.
done (not shown): the flap lever at 30 degrees.

## 21c aim
text: THE NOSE HOLDS 65 KNOTS. THE POWER KEEPS YOU ON THE LINE.
done (not shown): 100 ft above the runway. An approach that is not stable below 300 ft is given up (step 24): AFH p. 9-6.

## 22w why
text: NEARLY THERE. OVER THE RUNWAY, CLOSE THE THROTTLE.
text: THEN RAISE THE NOSE SLOWLY, A LITTLE AT A TIME. LET THE AIRCRAFT SINK ONTO ITS MAIN WHEELS.
done (not shown): the round out, or flare, from 10 to 20 ft: AFH p. 9-8.

## 22 land
text: KEEP 65 KNOTS AND THE LINE. WAIT FOR 20 FEET OVER THE RUNWAY.
done (not shown): about 25 ft above the ground, or three seconds from it for a fast descent.

## 22b throttle
keys: NOW HOLD [F]: THROTTLE CLOSED.
mouse: NOW HOLD [F]: THROTTLE CLOSED.
pad: NOW PRESS [L1] TWICE: THROTTLE CLOSED.
stick: NOW PULL [THROTTLE] FULLY BACK: THROTTLE CLOSED.
touch: NOW SLIDE [POWER] TO THE BOTTOM: THROTTLE CLOSED.
done (not shown): the throttle closed.

## 22c flare
keys: TAP [S], AGAIN AND AGAIN: THE NOSE UP SLOWLY.
mouse: PULL THE MOUSE A LITTLE, AGAIN AND AGAIN: THE NOSE UP SLOWLY.
pad: PULL [L STICK] A LITTLE, AGAIN AND AGAIN: THE NOSE UP SLOWLY.
stick: PULL [STICK] A LITTLE, AGAIN AND AGAIN: THE NOSE UP SLOWLY.
touch: SLIDE [PITCH · ROLL] DOWN A LITTLE, AGAIN AND AGAIN: THE NOSE UP SLOWLY.
done (not shown): the wheels on the runway. In the air 400 m past its start (600 m if the wheels are nearly down), or beside it: a go-around (step 24).

## 23 stop
keys: DOWN! HOLD [F]: THROTTLE CLOSED.
mouse: DOWN! HOLD [F]: THROTTLE CLOSED.
pad: DOWN! PRESS [L1] TWICE: THROTTLE CLOSED.
stick: DOWN! PULL [THROTTLE] FULLY BACK: THROTTLE CLOSED.
touch: DOWN! SLIDE [POWER] TO THE BOTTOM: THROTTLE CLOSED.
done (not shown): the throttle closed.

## 23b brake
keys: HOLD [SPACE] TO STOP. STAY ON THE LINE: TAP [Q] OR [E].
mouse: HOLD [SPACE] TO STOP. STAY ON THE LINE: TAP [Q] OR [E].
pad: HOLD [A] TO STOP. STAY ON THE LINE: USE [L2] AND [R2].
stick: HOLD [TRIGGER] TO STOP. STAY ON THE LINE: TURN [TWIST].
touch: HOLD [BRAKE] TO STOP. STAY ON THE LINE: MOVE [YAW].
done (not shown): standing on the runway for half a second. This completes the tutorial. The wheels off the runway are a mistake: the learner starts again on short final.

## 24w why
text: THIS APPROACH IS NOT GOOD ENOUGH TO LAND. PILOTS THEN GO AROUND: THEY CLIMB AND TRY AGAIN.
done (not shown): the go-around, a normal manoeuvre: AFH p. 9-10 to 9-12. The card shows at the first one only.

## 24 around
keys: HOLD [R]: FULL POWER. HOLD THE NOSE JUST ABOVE THE HORIZON.
mouse: HOLD [R]: FULL POWER. HOLD THE NOSE JUST ABOVE THE HORIZON.
pad: PRESS [R1] TWICE: FULL POWER. HOLD THE NOSE JUST ABOVE THE HORIZON.
stick: PUSH [THROTTLE] FULLY FORWARD: FULL POWER. HOLD THE NOSE JUST ABOVE THE HORIZON.
touch: SLIDE [POWER] TO THE TOP: FULL POWER. HOLD THE NOSE JUST ABOVE THE HORIZON.
done (not shown): the throttle at 95 % or more. Power, attitude, configuration, in this order: AFH p. 9-11.

## 24b flaps 20
keys: PRESS [Z] ONCE: FLAPS 20°.
mouse: PRESS [Z] ONCE: FLAPS 20°.
pad: PRESS THE D-PAD, [←], ONCE: FLAPS 20°.
stick: PRESS [FLAPS UP] ONCE: FLAPS 20°.
touch: TAP [FLAPS UP] ONCE: FLAPS 20°.
done (not shown): the flap lever at 20 degrees or less.

## 24c climb
text: CLIMB STRAIGHT AHEAD. THE NOSE HOLDS 70 KNOTS.
done (not shown): 500 ft above the runway.

## 24d flaps up
keys: PRESS [Z] TWICE: FLAPS UP. THEN FOLLOW THE LINE ROUND.
mouse: PRESS [Z] TWICE: FLAPS UP. THEN FOLLOW THE LINE ROUND.
pad: PRESS THE D-PAD, [←], TWICE: FLAPS UP. THEN FOLLOW THE LINE ROUND.
stick: PRESS [FLAPS UP] TWICE: FLAPS UP. THEN FOLLOW THE LINE ROUND.
touch: TAP [FLAPS UP] TWICE: FLAPS UP. THEN FOLLOW THE LINE ROUND.
done (not shown): the flap lever up. The line then leads round the traffic pattern, on the right, to another final (step 19).

## resume
text: SELECT RESUME TO CONTINUE WITH THE AUTOPILOT ON.
done (not shown): choose Resume in the pause menu. The flight continues with the autopilot still on: pausing and resuming do not disconnect it (t3/wing-level-autopilot: the autopilot command is ignored while paused, and only stick or trim input disconnects it). It holds the wings level and the altitude at which it engaged. The throttle stays the learner's.

## high-power coach
keys: YOU ARE TOO HIGH. HOLD [F] UNTIL THE THROTTLE (THR) IS AT {thr} %.
mouse: YOU ARE TOO HIGH. HOLD [F] UNTIL THE THROTTLE (THR) IS AT {thr} %.
pad: YOU ARE TOO HIGH. PRESS [L1] UNTIL THE THROTTLE (THR) IS AT {thr} %.
stick: YOU ARE TOO HIGH. PULL [THROTTLE] BACK UNTIL THE THROTTLE (THR) IS AT {thr} %.
touch: YOU ARE TOO HIGH. SLIDE [POWER] DOWN UNTIL THE THROTTLE IS AT {thr} %.
done (not shown): the coach's (`session/src/arrival.rs`): it takes the place of a step's words when the height, the airspeed or the track is off and does not come back by itself. `{hdg}` is the heading of the way. `{thr}` is the throttle setting that brings the aircraft back to the way and to its airspeed, to 5 %.

## high-nose coach
keys: TOO HIGH. TAP [W]: LOWER THE NOSE.
mouse: TOO HIGH. PUSH THE MOUSE A LITTLE: LOWER THE NOSE.
pad: TOO HIGH. PUSH [L STICK] A LITTLE: LOWER THE NOSE.
stick: TOO HIGH. PUSH [STICK] A LITTLE: LOWER THE NOSE.
touch: TOO HIGH. SLIDE [PITCH · ROLL] UP A LITTLE: LOWER THE NOSE.
done (not shown): as `high-power`.

## low-power coach
keys: YOU ARE TOO LOW. HOLD [R] UNTIL THE THROTTLE (THR) IS AT {thr} %.
mouse: YOU ARE TOO LOW. HOLD [R] UNTIL THE THROTTLE (THR) IS AT {thr} %.
pad: YOU ARE TOO LOW. PRESS [R1] UNTIL THE THROTTLE (THR) IS AT {thr} %.
stick: YOU ARE TOO LOW. PUSH [THROTTLE] FORWARD UNTIL THE THROTTLE (THR) IS AT {thr} %.
touch: YOU ARE TOO LOW. SLIDE [POWER] UP UNTIL THE THROTTLE IS AT {thr} %.
done (not shown): as `high-power`.

## low-nose coach
keys: TOO LOW. TAP [S]: RAISE THE NOSE.
mouse: TOO LOW. PULL THE MOUSE A LITTLE: RAISE THE NOSE.
pad: TOO LOW. PULL [L STICK] A LITTLE: RAISE THE NOSE.
stick: TOO LOW. PULL [STICK] A LITTLE: RAISE THE NOSE.
touch: TOO LOW. SLIDE [PITCH · ROLL] DOWN A LITTLE: RAISE THE NOSE.
done (not shown): as `high-power`.

## sinks coach
keys: YOU DESCEND TOO FAST. HOLD [R] UNTIL THE THROTTLE (THR) IS AT {thr} %.
mouse: YOU DESCEND TOO FAST. HOLD [R] UNTIL THE THROTTLE (THR) IS AT {thr} %.
pad: YOU DESCEND TOO FAST. PRESS [R1] UNTIL THE THROTTLE (THR) IS AT {thr} %.
stick: YOU DESCEND TOO FAST. PUSH [THROTTLE] FORWARD UNTIL THE THROTTLE (THR) IS AT {thr} %.
touch: YOU DESCEND TOO FAST. SLIDE [POWER] UP UNTIL THE THROTTLE IS AT {thr} %.
done (not shown): as `high-power`.

## floats coach
keys: YOU DESCEND TOO SLOWLY. HOLD [F] UNTIL THE THROTTLE (THR) IS AT {thr} %.
mouse: YOU DESCEND TOO SLOWLY. HOLD [F] UNTIL THE THROTTLE (THR) IS AT {thr} %.
pad: YOU DESCEND TOO SLOWLY. PRESS [L1] UNTIL THE THROTTLE (THR) IS AT {thr} %.
stick: YOU DESCEND TOO SLOWLY. PULL [THROTTLE] BACK UNTIL THE THROTTLE (THR) IS AT {thr} %.
touch: YOU DESCEND TOO SLOWLY. SLIDE [POWER] DOWN UNTIL THE THROTTLE IS AT {thr} %.
done (not shown): as `high-power`.

## climbs coach
keys: YOU CLIMB, AND IAS FALLS. TAP [W]: LOWER THE NOSE.
mouse: YOU CLIMB, AND IAS FALLS. PUSH THE MOUSE A LITTLE: LOWER THE NOSE.
pad: YOU CLIMB, AND IAS FALLS. PUSH [L STICK] A LITTLE: LOWER THE NOSE.
stick: YOU CLIMB, AND IAS FALLS. PUSH [STICK] A LITTLE: LOWER THE NOSE.
touch: YOU CLIMB, AND IAS FALLS. SLIDE [PITCH · ROLL] UP A LITTLE.
done (not shown): the nose sets the airspeed: AFH chapter 9, p. 9-3.

## fast-power coach
keys: YOU ARE TOO FAST. HOLD [F] UNTIL THE THROTTLE (THR) IS AT {thr} %.
mouse: YOU ARE TOO FAST. HOLD [F] UNTIL THE THROTTLE (THR) IS AT {thr} %.
pad: YOU ARE TOO FAST. PRESS [L1] UNTIL THE THROTTLE (THR) IS AT {thr} %.
stick: YOU ARE TOO FAST. PULL [THROTTLE] BACK UNTIL THE THROTTLE (THR) IS AT {thr} %.
touch: YOU ARE TOO FAST. SLIDE [POWER] DOWN UNTIL THE THROTTLE IS AT {thr} %.
done (not shown): as `high-power`.

## fast-nose coach
keys: TOO FAST. TAP [S]: RAISE THE NOSE.
mouse: TOO FAST. PULL THE MOUSE A LITTLE: RAISE THE NOSE.
pad: TOO FAST. PULL [L STICK] A LITTLE: RAISE THE NOSE.
stick: TOO FAST. PULL [STICK] A LITTLE: RAISE THE NOSE.
touch: TOO FAST. SLIDE [PITCH · ROLL] DOWN A LITTLE: RAISE THE NOSE.
done (not shown): as `high-power`.

## slow-power coach
keys: YOU ARE TOO SLOW. HOLD [R] UNTIL THE THROTTLE (THR) IS AT {thr} %.
mouse: YOU ARE TOO SLOW. HOLD [R] UNTIL THE THROTTLE (THR) IS AT {thr} %.
pad: YOU ARE TOO SLOW. PRESS [R1] UNTIL THE THROTTLE (THR) IS AT {thr} %.
stick: YOU ARE TOO SLOW. PUSH [THROTTLE] FORWARD UNTIL THE THROTTLE (THR) IS AT {thr} %.
touch: YOU ARE TOO SLOW. SLIDE [POWER] UP UNTIL THE THROTTLE IS AT {thr} %.
done (not shown): as `high-power`.

## slow-nose coach
keys: TOO SLOW. TAP [W]: LOWER THE NOSE.
mouse: TOO SLOW. PUSH THE MOUSE A LITTLE: LOWER THE NOSE.
pad: TOO SLOW. PUSH [L STICK] A LITTLE: LOWER THE NOSE.
stick: TOO SLOW. PUSH [STICK] A LITTLE: LOWER THE NOSE.
touch: TOO SLOW. SLIDE [PITCH · ROLL] UP A LITTLE: LOWER THE NOSE.
done (not shown): as `high-power`.

## left coach
keys: TAP [A]: TURN LEFT TO HDG {hdg}, THEN LEVEL THE WINGS.
mouse: MOVE THE MOUSE LEFT: TURN LEFT TO HDG {hdg}, THEN LEVEL THE WINGS.
pad: MOVE [L STICK] LEFT: TURN LEFT TO HDG {hdg}, THEN LEVEL THE WINGS.
stick: MOVE [STICK] LEFT: TURN LEFT TO HDG {hdg}, THEN LEVEL THE WINGS.
touch: SLIDE [PITCH · ROLL] LEFT: TURN LEFT TO HDG {hdg}, THEN LEVEL THE WINGS.
done (not shown): as `high-power`.

## right coach
keys: TAP [D]: TURN RIGHT TO HDG {hdg}, THEN LEVEL THE WINGS.
mouse: MOVE THE MOUSE RIGHT: TURN RIGHT TO HDG {hdg}, THEN LEVEL THE WINGS.
pad: MOVE [L STICK] RIGHT: TURN RIGHT TO HDG {hdg}, THEN LEVEL THE WINGS.
stick: MOVE [STICK] RIGHT: TURN RIGHT TO HDG {hdg}, THEN LEVEL THE WINGS.
touch: SLIDE [PITCH · ROLL] RIGHT: TURN RIGHT TO HDG {hdg}, THEN LEVEL THE WINGS.
done (not shown): as `high-power`.

## trim-up coach
keys: YOU STILL PULL WITH [S]. HOLD [G] TO TRIM NOSE UP. STOP WHEN THE NOSE STAYS WITHOUT [S].
mouse: YOU STILL PULL THE MOUSE. HOLD [G] TO TRIM NOSE UP. STOP WHEN THE NOSE STAYS WITHOUT YOUR PULL.
pad: YOU STILL PULL [L STICK]. HOLD THE D-PAD, [↓], TO TRIM NOSE UP UNTIL THE PULL IS GONE.
stick: YOU STILL PULL [STICK]. USE [TRIM UP] TO TRIM NOSE UP UNTIL THE PULL IS GONE.
touch: YOU STILL PULL. HOLD [TRIM UP] TO TRIM NOSE UP UNTIL THE PULL IS GONE.
done (not shown): the coach's (`session/src/trimming.rs`), when nothing else is more off: the learner has held a steady pull for 3 s at a steady speed, not in a turn. It shows in steps 13, 15, 16, 19, 20, 21 and 24, not below 200 ft on final. It goes away when the trim is right, or after 10 s without an answer. It comes again only after another change of speed, power or flaps, or if the trim goes past.

## trim-down coach
keys: YOU STILL PUSH WITH [W]. HOLD [T] TO TRIM NOSE DOWN. STOP WHEN THE NOSE STAYS WITHOUT [W].
mouse: YOU STILL PUSH THE MOUSE. HOLD [T] TO TRIM NOSE DOWN. STOP WHEN THE NOSE STAYS WITHOUT YOUR PUSH.
pad: YOU STILL PUSH [L STICK]. HOLD THE D-PAD, [↑], TO TRIM NOSE DOWN UNTIL THE PUSH IS GONE.
stick: YOU STILL PUSH [STICK]. USE [TRIM DOWN] TO TRIM NOSE DOWN UNTIL THE PUSH IS GONE.
touch: YOU STILL PUSH. HOLD [TRIM DN] TO TRIM NOSE DOWN UNTIL THE PUSH IS GONE.
done (not shown): as `trim-up`, for a steady push.

## rises coach
keys: THE NOSE RISES. TAP [W] TO KEEP VS NEAR 0. THEN HOLD [T] A MOMENT TO TRIM NOSE DOWN.
mouse: THE NOSE RISES. PUSH THE MOUSE TO KEEP VS NEAR 0. THEN HOLD [T] A MOMENT TO TRIM NOSE DOWN.
pad: THE NOSE RISES. PUSH [L STICK] TO KEEP VS NEAR 0. THEN HOLD [↑] A MOMENT TO TRIM NOSE DOWN.
stick: THE NOSE RISES. PUSH [STICK] TO KEEP VS NEAR 0. THEN USE [TRIM DOWN] TO TRIM NOSE DOWN.
touch: THE NOSE RISES. PUSH TO KEEP VS NEAR 0. THEN HOLD [TRIM DN] A MOMENT.
done (not shown): in step 11 only: the control let go, or a push that is still held, and the trim still too much nose up. It goes away when the vertical speed is near zero and no force is left.

## falls coach
keys: THE NOSE FALLS. TAP [S] TO KEEP VS NEAR 0. THEN HOLD [G] A MOMENT TO TRIM NOSE UP.
mouse: THE NOSE FALLS. PULL THE MOUSE TO KEEP VS NEAR 0. THEN HOLD [G] A MOMENT TO TRIM NOSE UP.
pad: THE NOSE FALLS. PULL [L STICK] TO KEEP VS NEAR 0. THEN HOLD [↓] A MOMENT TO TRIM NOSE UP.
stick: THE NOSE FALLS. PULL [STICK] TO KEEP VS NEAR 0. THEN USE [TRIM UP] TO TRIM NOSE UP.
touch: THE NOSE FALLS. PULL TO KEEP VS NEAR 0. THEN HOLD [TRIM UP] A MOMENT.
done (not shown): as `rises`, for too much nose-down trim.

## panel
text: FIRST FLIGHT
text: {n}/{of}
done (not shown): the title and step counter at the top of every step's panel.

## place
text: SAN CARLOS 30: {nm} NM
done (not shown): over the runway, or at the edge towards it, until it is 0.7 nautical miles away.

## intro choices
text: START
text: SKIP
done (not shown): the two rows under the intro sentence.

## go on
keys: GO ON [ENTER]
mouse: GO ON [ENTER]
pad: GO ON [A]
stick: GO ON [TRIGGER]
touch: TAP HERE TO GO ON
done (not shown): under a card. A tap or a click on the card does it too. The button must be pressed after the card shows.

## again
text: TRY AGAIN.
done (not shown): shown for 1 s after a mistake (`Mistake` in `tutorial.rs`); then the step starts again from its start position.

## end
text: SAN CARLOS. YOU FLEW THE WHOLE WAY. WELL DONE!
done (not shown): shown for 4 s after the stop on the runway; then nothing. The aircraft is the learner's, and the flight goes on from San Carlos.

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
