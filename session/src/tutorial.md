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
text: FLY FROM PALO ALTO TO SAN CARLOS IN 15 MINUTES.
done (not shown): choose START (SKIP ends the tutorial).

## 01 pitch
keys: HOLD [S], THEN HOLD [W]. THE ELEVATOR MOVES. IN FLIGHT, [S] RAISES THE NOSE AND [W] LOWERS THE NOSE.
mouse: MOVE THE MOUSE TOWARD YOU, THEN AWAY FROM YOU. THE ELEVATOR MOVES. IN FLIGHT, MOVE THE MOUSE TOWARD YOU TO RAISE THE NOSE.
pad: PULL [L STICK] BACK, THEN PUSH IT FORWARD. THE ELEVATOR MOVES. IN FLIGHT, PULL [L STICK] BACK TO RAISE THE NOSE.
stick: PULL [STICK] BACK, THEN PUSH IT FORWARD. THE ELEVATOR MOVES. IN FLIGHT, PULL [STICK] BACK TO RAISE THE NOSE.
touch: SLIDE [PITCH · ROLL] DOWN, THEN UP. THE ELEVATOR MOVES. IN FLIGHT, SLIDE DOWN TO RAISE THE NOSE.
done (not shown): pull and push the pitch control past half its force, each way. The aircraft is parked, so the nose does not move: the learner sees the elevator (bracketed, on the tail, in the chase view) move with the control, and two squares fill, one for each way.

## 01K tap
keys: THE FORCE INCREASES WHILE YOU HOLD A KEY. THE FORCE STOPS WHEN YOU RELEASE THE KEY. TAP [S] THREE TIMES FOR A SMALL FORCE.
mouse: (not shown)
pad: (not shown)
stick: (not shown)
touch: (not shown)
done (not shown): three taps of S, each let go before the pitch force reaches full (held under 2/3 s). Or six presses of any length, or 12 s in the step once a press has been let go: the learner has seen the bar rise and fall. The bar shows the force rise while the key is held and fall when it is let go; a square fills for each tap. Nothing here is a mistake, and the step shows no failure. Facts the words must stay true to: a held key builds to full force in 2/3 s; released, the force is gone within 1/3 s and the nose stops being pulled (it does not spring back).

## 02 roll
keys: HOLD [A], THEN HOLD [D]. THE AILERONS MOVE. IN FLIGHT, THE AILERONS TILT THE WINGS.
mouse: MOVE THE MOUSE LEFT, THEN RIGHT. THE AILERONS MOVE. IN FLIGHT, THE AILERONS TILT THE WINGS.
pad: MOVE [L STICK] LEFT, THEN RIGHT. THE AILERONS MOVE. IN FLIGHT, THE AILERONS TILT THE WINGS.
stick: MOVE [STICK] LEFT, THEN RIGHT. THE AILERONS MOVE. IN FLIGHT, THE AILERONS TILT THE WINGS.
touch: SLIDE [PITCH · ROLL] LEFT, THEN RIGHT. THE AILERONS MOVE. IN FLIGHT, THE AILERONS TILT THE WINGS.
done (not shown): move the roll control past half its force, each way. The aircraft is parked, so the wings do not tilt: the learner sees the ailerons (bracketed, at the wing tips) move with the control.

## 03w why
text: AN AIRCRAFT TILTS ITS WINGS TO TURN. THE RUDDER KEEPS THE NOSE IN THE DIRECTION OF FLIGHT.
done (not shown): rudder and adverse yaw: PHAK p. 6-3, 6-4 and 6-8; the turn: p. 5-22.

## 03 yaw
keys: HOLD [Q], THEN HOLD [E]. THE RUDDER MOVES. THE NOSE WHEEL ALSO MOVES AND STEERS THE AIRCRAFT.
mouse: HOLD [Q], THEN HOLD [E]. THE RUDDER MOVES. THE NOSE WHEEL ALSO MOVES AND STEERS THE AIRCRAFT.
pad: PRESS [L2], THEN PRESS [R2]. THE RUDDER MOVES. THE NOSE WHEEL ALSO MOVES AND STEERS THE AIRCRAFT.
stick: TURN [TWIST] LEFT, THEN RIGHT. THE RUDDER MOVES. THE NOSE WHEEL ALSO MOVES AND STEERS THE AIRCRAFT.
touch: SLIDE [RUDDER] LEFT, THEN RIGHT. THE RUDDER MOVES. THE NOSE WHEEL ALSO MOVES AND STEERS THE AIRCRAFT.
done (not shown): move the rudder past half its force, each way. The aircraft is parked, so the nose does not turn: the learner sees the rudder (bracketed, on the tail fin) and the nose wheel move. The rudder pedals also steer the nose wheel, which step 06 uses.

## 04 brake
keys: HOLD [SPACE] TO APPLY THE BRAKES.
mouse: HOLD [SPACE] TO APPLY THE BRAKES.
pad: HOLD [A] TO APPLY THE BRAKES.
stick: HOLD [TRIGGER] TO APPLY THE BRAKES.
touch: HOLD [BRAKE] TO APPLY THE BRAKES.
done (not shown): hold the brakes for 0.5 s; this also releases the parking brake.

## 05 power
keys: RELEASE [SPACE] TO RELEASE THE BRAKES. THEN HOLD [R] TO OPEN THE THROTTLE FULLY.
mouse: RELEASE [SPACE] TO RELEASE THE BRAKES. THEN HOLD [R] TO OPEN THE THROTTLE FULLY.
pad: RELEASE [A] TO RELEASE THE BRAKES. THEN PRESS [R1] TWICE TO OPEN THE THROTTLE FULLY.
stick: RELEASE [TRIGGER] TO RELEASE THE BRAKES. THEN PUSH [THROTTLE] FULLY FORWARD TO OPEN THE THROTTLE FULLY.
touch: RELEASE [BRAKE] TO RELEASE THE BRAKES. THEN SLIDE [THROTTLE] TO THE TOP TO OPEN THE THROTTLE FULLY.
done (not shown): the brakes released and the throttle at 95 % or more. The learner is still holding the brake from step 04 when this step starts; the parking brake is already off (step 04 released it), and the tutorial no longer holds the throttle at idle. With the brake held the aircraft does not move, so the step waits for both.

## 05b power
keys: HOLD [R] TO OPEN THE THROTTLE FULLY. THE ENGINE THEN GIVES FULL POWER.
mouse: HOLD [R] TO OPEN THE THROTTLE FULLY. THE ENGINE THEN GIVES FULL POWER.
pad: PRESS [R1] TWICE TO OPEN THE THROTTLE FULLY. THE ENGINE THEN GIVES FULL POWER.
stick: PUSH [THROTTLE] FULLY FORWARD TO OPEN THE THROTTLE FULLY. THE ENGINE THEN GIVES FULL POWER.
touch: SLIDE [THROTTLE] TO THE TOP TO OPEN THE THROTTLE FULLY. THE ENGINE THEN GIVES FULL POWER.
done (not shown): the words of step 05 when the brakes are off.

## 06w why
text: THE WINGS LIFT ONLY WHEN AIR FLOWS OVER THEM. AIRSPEED (IAS) IS YOUR SPEED THROUGH THE AIR.
done (not shown): lift from the air that meets the wing: PHAK p. 5-1 to 5-3 and 5-25.

## 06 roll-out
keys: TAP [Q] OR [E] TO KEEP THE AIRCRAFT ON THE CENTRE LINE. THE AIRSPEED (IAS) INCREASES.
mouse: TAP [Q] OR [E] TO KEEP THE AIRCRAFT ON THE CENTRE LINE. THE AIRSPEED (IAS) INCREASES.
pad: PRESS [L2] OR [R2] A LITTLE TO KEEP THE AIRCRAFT ON THE CENTRE LINE. THE AIRSPEED (IAS) INCREASES.
stick: TURN [TWIST] A LITTLE TO KEEP THE AIRCRAFT ON THE CENTRE LINE. THE AIRSPEED (IAS) INCREASES.
touch: SLIDE [RUDDER] A LITTLE TO KEEP THE AIRCRAFT ON THE CENTRE LINE. THE AIRSPEED (IAS) INCREASES.
done (not shown): the indicated airspeed (IAS) at 50 kt. The centre of the aircraft past the pavement's edge is a mistake: one main wheel is then on the grass.

## 07w why
text: THE ANGLE OF ATTACK IS THE ANGLE BETWEEN THE WINGS AND THE AIR THAT MEETS THEM.
text: WHEN YOU RAISE THE NOSE, THE ANGLE OF ATTACK INCREASES. THE WINGS THEN GIVE MORE LIFT.
done (not shown): the angle of attack is the angle between the wing and the air that meets it: PHAK p. 5-2.

## 07 rotate
keys: WHEN THE IAS IS 55 KNOTS, TAP [S] UNTIL THE NOSE RISES.
mouse: WHEN THE IAS IS 55 KNOTS, MOVE THE MOUSE TOWARD YOU SLOWLY TO RAISE THE NOSE.
pad: WHEN THE IAS IS 55 KNOTS, PULL [L STICK] BACK SLOWLY TO RAISE THE NOSE.
stick: WHEN THE IAS IS 55 KNOTS, PULL [STICK] BACK SLOWLY TO RAISE THE NOSE.
touch: WHEN THE IAS IS 55 KNOTS, SLIDE [PITCH · ROLL] DOWN SLOWLY TO RAISE THE NOSE.
done (not shown): all wheels off the ground for 2 s. There is no speed or pitch limit; a tail strike is a crash and is a mistake.

## 08w why
text: THE ENGINE POWER MAKES THE AIRCRAFT CLIMB. THE POSITION OF THE NOSE CONTROLS THE AIRSPEED.
text: THIS AIRCRAFT CLIMBS FASTEST WHEN ITS AIRSPEED IS NEAR 75 KNOTS.
done (not shown): the climb is from the thrust that is left over: PHAK p. 5-24. The best rate of climb of the 172S is at 74 KIAS: POH section 4.

## 08 climb
keys: KEEP THE IAS NEAR 75 KNOTS. TAP [S] TO RAISE THE NOSE AND FLY SLOWER. TAP [W] TO LOWER THE NOSE AND FLY FASTER.
mouse: KEEP THE IAS NEAR 75 KNOTS. RAISE THE NOSE TO FLY SLOWER. LOWER THE NOSE TO FLY FASTER.
pad: KEEP THE IAS NEAR 75 KNOTS. RAISE THE NOSE TO FLY SLOWER. LOWER THE NOSE TO FLY FASTER.
stick: KEEP THE IAS NEAR 75 KNOTS. RAISE THE NOSE TO FLY SLOWER. LOWER THE NOSE TO FLY FASTER.
touch: KEEP THE IAS NEAR 75 KNOTS. RAISE THE NOSE TO FLY SLOWER. LOWER THE NOSE TO FLY FASTER.
done (not shown): climb to 500 ft above the runway, at any airspeed. ALT is altitude, VS is vertical speed.

## 09w why
text: TILTED WINGS TURN THE AIRCRAFT, BECAUSE A PART OF THEIR LIFT PULLS TO THE SIDE.
text: LESS LIFT THEN HOLDS THE AIRCRAFT UP. IN A TURN, RAISE THE NOSE A LITTLE TO KEEP THE ALTITUDE.
done (not shown): the horizontal part of the lift turns the aircraft, and the vertical part is then less: PHAK p. 5-22. Back pressure in the turn: p. 5-25 and 6-3.

## 09 turn
keys: TAP [D] UNTIL THE WINGS TILT 20° TO THE RIGHT.
mouse: MOVE THE MOUSE RIGHT UNTIL THE WINGS TILT 20° TO THE RIGHT.
pad: MOVE [L STICK] RIGHT UNTIL THE WINGS TILT 20° TO THE RIGHT.
stick: MOVE [STICK] RIGHT UNTIL THE WINGS TILT 20° TO THE RIGHT.
touch: SLIDE [PITCH · ROLL] RIGHT UNTIL THE WINGS TILT 20° TO THE RIGHT.
done (not shown): a bank of 20 degrees or more, either way. To the right is the Bay, and the traffic pattern of runway 31 (NASR).

## 09b pull
keys: TAP [S] TO KEEP THE NOSE UP. THE HEADING (HDG) CHANGES DURING THE TURN.
mouse: MOVE THE MOUSE TOWARD YOU A LITTLE TO KEEP THE NOSE UP. THE HEADING (HDG) CHANGES DURING THE TURN.
pad: PULL [L STICK] BACK A LITTLE TO KEEP THE NOSE UP. THE HEADING (HDG) CHANGES DURING THE TURN.
stick: PULL [STICK] BACK A LITTLE TO KEEP THE NOSE UP. THE HEADING (HDG) CHANGES DURING THE TURN.
touch: SLIDE [PITCH · ROLL] DOWN A LITTLE TO KEEP THE NOSE UP. THE HEADING (HDG) CHANGES DURING THE TURN.
done (not shown): the heading (HDG) changed by 15 degrees or more.

## 09c wings level
keys: TAP [A] OR [D] UNTIL THE WINGS ARE LEVEL. THE TURN THEN STOPS.
mouse: MOVE THE MOUSE THE OTHER WAY UNTIL THE WINGS ARE LEVEL. THE TURN THEN STOPS.
pad: MOVE [L STICK] THE OTHER WAY UNTIL THE WINGS ARE LEVEL. THE TURN THEN STOPS.
stick: MOVE [STICK] THE OTHER WAY UNTIL THE WINGS ARE LEVEL. THE TURN THEN STOPS.
touch: SLIDE [PITCH · ROLL] THE OTHER WAY UNTIL THE WINGS ARE LEVEL. THE TURN THEN STOPS.
done (not shown): the wings within 17 degrees of level. The heading after the turn is free. On keys a released roll key leaves the bank as it is, so the learner must tap the other key.

## 10 level
keys: TAP [W] UNTIL THE NOSE IS ON THE HORIZON. THE VERTICAL SPEED (VS) MUST BE NEAR 0.
mouse: MOVE THE MOUSE AWAY FROM YOU UNTIL THE NOSE IS ON THE HORIZON. THE VERTICAL SPEED (VS) MUST BE NEAR 0.
pad: PUSH [L STICK] FORWARD UNTIL THE NOSE IS ON THE HORIZON. THE VERTICAL SPEED (VS) MUST BE NEAR 0.
stick: PUSH [STICK] FORWARD UNTIL THE NOSE IS ON THE HORIZON. THE VERTICAL SPEED (VS) MUST BE NEAR 0.
touch: SLIDE [PITCH · ROLL] UP UNTIL THE NOSE IS ON THE HORIZON. THE VERTICAL SPEED (VS) MUST BE NEAR 0.
done (not shown): at 500 ft above the runway or higher, the vertical speed within 300 ft/min of zero for 1 s. TRY AGAIN starts the step at 850 ft. The altitude and heading are free.

## 11w why
text: THE TUTORIAL MOVES THE AIRCRAFT TO 3,500 FEET. THIS HEIGHT IS SAFE FOR THE NEXT STEPS.
text: THE TRIM IS ADJUSTED FOR A CLIMB. YOU MUST HOLD THE NOSE DOWN TO KEEP THE AIRCRAFT LEVEL.
text: WHEN THE TRIM IS CORRECT, YOU DO NOT NEED TO PUSH OR PULL. THE AIRCRAFT KEEPS ITS AIRSPEED.
text: 1. PUT THE NOSE ON THE HORIZON. 2. ADJUST THE THROTTLE. 3. WAIT FOR A CONSTANT AIRSPEED.
text: 4. ADJUST THE TRIM UNTIL YOU DO NOT NEED TO PUSH OR PULL.
text: DO NOT USE THE TRIM TO RAISE OR LOWER THE NOSE. USE THE TRIM ONLY TO REMOVE THE FORCE.
done (not shown): the step always starts at 3,500 ft over the salt ponds south of the Dumbarton Bridge: under the Class B airspace of San Francisco, which begins at 4,000 ft there. It starts level at 95 kt on the power for it, the trim nose up as for a climb at 75 kt. The attitude first, held with the control, then the trim, until no pressure is needed; to fly the aircraft with the trim is a common fault: AFH p. 3-10. Trim: PHAK p. 6-10.

## 11 hold
keys: TAP [W] AGAIN AND AGAIN TO KEEP THE VS NEAR 0. THE NOSE RISES WHEN YOU STOP.
mouse: MOVE THE MOUSE AWAY FROM YOU A LITTLE TO KEEP THE VS NEAR 0. THE NOSE RISES WHEN YOU STOP THE PUSH.
pad: PUSH [L STICK] FORWARD A LITTLE TO KEEP THE VS NEAR 0. THE NOSE RISES WHEN YOU STOP THE PUSH.
stick: PUSH [STICK] FORWARD A LITTLE TO KEEP THE VS NEAR 0. THE NOSE RISES WHEN YOU STOP THE PUSH.
touch: SLIDE [PITCH · ROLL] UP A LITTLE TO KEEP THE VS NEAR 0. KEEP YOUR THUMB THERE.
done (not shown): a steady push, with the vertical speed within 700 ft/min of zero, for 3 s. The learner feels what the trim is for. One who has trimmed already, and lets go in level flight for 5 s, goes on to 11c. One who trims the push away without it goes on to 11b. So does a press of level trim at once, from here and from 11b.

## 11b trim
keys: HOLD [T] TO TRIM THE NOSE DOWN. RELEASE [T] WHEN THE VS STAYS NEAR 0 AND YOU DO NOT NEED [W].
mouse: HOLD [T] TO TRIM THE NOSE DOWN. RELEASE [T] WHEN THE VS STAYS NEAR 0 AND YOU DO NOT NEED TO PUSH.
pad: HOLD [↑] ON THE D-PAD TO TRIM THE NOSE DOWN. RELEASE [↑] WHEN THE VS STAYS NEAR 0 AND YOU DO NOT NEED TO PUSH.
stick: USE [TRIM DOWN] TO TRIM THE NOSE DOWN. STOP WHEN THE VS STAYS NEAR 0 AND YOU DO NOT NEED TO PUSH.
touch: HOLD [TRIM DN]. RELEASE [TRIM DN] WHEN THE VS STAYS NEAR 0 AND YOU DO NOT NEED TO PUSH.
done (not shown): no steady force left, and the vertical speed near zero. The trim moves slowly first, then faster.

## 11c let go
keys: RELEASE [W] AND [S]. THE AIRCRAFT MUST KEEP ITS AIRSPEED FOR 5 SECONDS.
mouse: MOVE THE MOUSE TO THE CENTRE. THE AIRCRAFT MUST KEEP ITS AIRSPEED FOR 5 SECONDS.
pad: RELEASE [L STICK]. THE AIRCRAFT MUST KEEP ITS AIRSPEED FOR 5 SECONDS.
stick: RELEASE [STICK]. THE AIRCRAFT MUST KEEP ITS AIRSPEED FOR 5 SECONDS.
touch: RELEASE [PITCH · ROLL]. THE AIRCRAFT MUST KEEP ITS AIRSPEED FOR 5 SECONDS.
done (not shown): the control let go for 5 s, with the airspeed within 6 kt and the vertical speed within 700 ft/min of zero. The bar shows the time. If the nose moves, `rises` or `falls` (below) takes the place of these words. After a minute in the step, more vertical speed is near enough: twice as much after two minutes.

## 12w why
text: WHEN YOU RAISE THE NOSE, THE AIRCRAFT CLIMBS AND THE AIRSPEED DECREASES.
text: WHEN YOU LOWER THE NOSE, THE AIRCRAFT DESCENDS AND THE AIRSPEED INCREASES.
text: TO CLIMB AND KEEP THE AIRSPEED, YOU NEED MORE ENGINE POWER.
done (not shown): the exchange of height and airspeed with the elevator, and the throttle for the total: AFH chapter 4, p. 4-2 and 4-3.

## 12 trade
keys: HOLD [S] TO RAISE THE NOSE UNTIL THE IAS IS 80 KNOTS. THE ALTITUDE (ALT) INCREASES.
mouse: MOVE THE MOUSE TOWARD YOU TO RAISE THE NOSE UNTIL THE IAS IS 80 KNOTS. THE ALTITUDE (ALT) INCREASES.
pad: PULL [L STICK] BACK TO RAISE THE NOSE UNTIL THE IAS IS 80 KNOTS. THE ALTITUDE (ALT) INCREASES.
stick: PULL [STICK] BACK TO RAISE THE NOSE UNTIL THE IAS IS 80 KNOTS. THE ALTITUDE (ALT) INCREASES.
touch: SLIDE [PITCH · ROLL] DOWN TO RAISE THE NOSE UNTIL THE IAS IS 80 KNOTS. THE ALTITUDE (ALT) INCREASES.
done (not shown): the airspeed at 80 kt or less.

## 12b back
keys: NOW TAP [W] TO LOWER THE NOSE UNTIL THE IAS IS 95 KNOTS. THE ALTITUDE (ALT) DECREASES.
mouse: NOW MOVE THE MOUSE AWAY FROM YOU TO LOWER THE NOSE UNTIL THE IAS IS 95 KNOTS. THE ALTITUDE (ALT) DECREASES.
pad: NOW PUSH [L STICK] FORWARD TO LOWER THE NOSE UNTIL THE IAS IS 95 KNOTS. THE ALTITUDE (ALT) DECREASES.
stick: NOW PUSH [STICK] FORWARD TO LOWER THE NOSE UNTIL THE IAS IS 95 KNOTS. THE ALTITUDE (ALT) DECREASES.
touch: NOW SLIDE [PITCH · ROLL] UP TO LOWER THE NOSE UNTIL THE IAS IS 95 KNOTS. THE ALTITUDE (ALT) DECREASES.
done (not shown): the airspeed at 95 kt or more again.

## 13w why
text: ADJUST THE TRIM AGAIN AFTER EACH CHANGE OF AIRSPEED, ENGINE POWER, OR FLAPS.
text: AT A LOW AIRSPEED, THE WINGS NEED A LARGER ANGLE OF ATTACK. RAISE THE NOSE TO KEEP THE ALTITUDE.
done (not shown): any force that the pilot feels should be from a change that the pilot makes: AFH p. 3-10. From here on the coach asks for trim (`trim-up`, `trim-down`, below). Less airspeed needs a larger angle of attack for the same lift: PHAK p. 5-2 and 5-25.

## 13 slow
keys: HOLD [F] TO CLOSE THE THROTTLE. THE AIRSPEED THEN DECREASES.
mouse: HOLD [F] TO CLOSE THE THROTTLE. THE AIRSPEED THEN DECREASES.
pad: PRESS [L1] TWICE TO CLOSE THE THROTTLE. THE AIRSPEED THEN DECREASES.
stick: PULL [THROTTLE] FULLY BACK TO CLOSE THE THROTTLE. THE AIRSPEED THEN DECREASES.
touch: SLIDE [THROTTLE] TO THE BOTTOM TO CLOSE THE THROTTLE. THE AIRSPEED THEN DECREASES.
done (not shown): the throttle closed.

## 13b hold ALT
keys: TAP [S] TO RAISE THE NOSE AND KEEP THE ALTITUDE. CONTINUE UNTIL THE IAS IS 60 KNOTS.
mouse: MOVE THE MOUSE TOWARD YOU TO RAISE THE NOSE AND KEEP THE ALTITUDE. CONTINUE UNTIL THE IAS IS 60 KNOTS.
pad: PULL [L STICK] BACK TO RAISE THE NOSE AND KEEP THE ALTITUDE. CONTINUE UNTIL THE IAS IS 60 KNOTS.
stick: PULL [STICK] BACK TO RAISE THE NOSE AND KEEP THE ALTITUDE. CONTINUE UNTIL THE IAS IS 60 KNOTS.
touch: SLIDE [PITCH · ROLL] DOWN TO RAISE THE NOSE AND KEEP THE ALTITUDE. CONTINUE UNTIL THE IAS IS 60 KNOTS.
done (not shown): the airspeed at 60 kt or less. Below 1,500 ft above the ground the step starts again.

## 14w why
text: IF THE ANGLE OF ATTACK IS TOO LARGE, THE AIR CANNOT FOLLOW THE SHAPE OF THE WINGS.
text: THE WINGS THEN LOSE MUCH OF THEIR LIFT. THIS CONDITION IS A STALL.
done (not shown): the air separates from the wing past the critical angle of attack: PHAK p. 5-25.

## 14 stall
keys: CONTINUE TO HOLD [S] UNTIL THE SCREEN SHOWS STALL.
mouse: MOVE THE MOUSE FARTHER TOWARD YOU UNTIL THE SCREEN SHOWS STALL.
pad: CONTINUE TO PULL [L STICK] BACK UNTIL THE SCREEN SHOWS STALL.
stick: CONTINUE TO PULL [STICK] BACK UNTIL THE SCREEN SHOWS STALL.
touch: KEEP [PITCH · ROLL] DOWN UNTIL THE SCREEN SHOWS STALL.
done (not shown): the wing stalled for 0.3 s: the picture shows STALL. The stall is at 1,500 ft above the ground or more: AFH p. 5-16.

## 15w why
text: THE STALL CONTINUES WHILE YOU HOLD THE NOSE UP.
text: LOWER THE NOSE TO DECREASE THE ANGLE OF ATTACK. THE WINGS THEN GIVE SUFFICIENT LIFT AGAIN.
done (not shown): the recovery: first less angle of attack, then wings level and power: AFH p. 5-15 and 5-16.

## 15 recover
keys: HOLD [W] TO LOWER THE NOSE UNTIL THE SCREEN DOES NOT SHOW STALL.
mouse: MOVE THE MOUSE AWAY FROM YOU TO LOWER THE NOSE UNTIL THE SCREEN DOES NOT SHOW STALL.
pad: PUSH [L STICK] FORWARD TO LOWER THE NOSE UNTIL THE SCREEN DOES NOT SHOW STALL.
stick: PUSH [STICK] FORWARD TO LOWER THE NOSE UNTIL THE SCREEN DOES NOT SHOW STALL.
touch: SLIDE [PITCH · ROLL] UP TO LOWER THE NOSE UNTIL THE SCREEN DOES NOT SHOW STALL.
done (not shown): the wing not stalled for 0.5 s. A second stall brings these words back.

## 15b power
keys: NOW HOLD [R] TO OPEN THE THROTTLE FULLY.
mouse: NOW HOLD [R] TO OPEN THE THROTTLE FULLY.
pad: NOW PRESS [R1] TWICE TO OPEN THE THROTTLE FULLY.
stick: NOW PUSH [THROTTLE] FULLY FORWARD TO OPEN THE THROTTLE FULLY.
touch: NOW SLIDE [THROTTLE] TO THE TOP TO OPEN THE THROTTLE FULLY.
done (not shown): the throttle at 95 % or more.

## 15c level off
keys: WHEN THE IAS IS ABOVE 60 KNOTS, TAP [S] UNTIL THE VS IS NEAR 0.
mouse: WHEN THE IAS IS ABOVE 60 KNOTS, MOVE THE MOUSE TOWARD YOU A LITTLE UNTIL THE VS IS NEAR 0.
pad: WHEN THE IAS IS ABOVE 60 KNOTS, PULL [L STICK] BACK A LITTLE UNTIL THE VS IS NEAR 0.
stick: WHEN THE IAS IS ABOVE 60 KNOTS, PULL [STICK] BACK A LITTLE UNTIL THE VS IS NEAR 0.
touch: WHEN THE IAS IS ABOVE 60 KNOTS, SLIDE [PITCH · ROLL] DOWN A LITTLE UNTIL THE VS IS NEAR 0.
done (not shown): 60 kt or more, and no more than 300 ft/min of descent, for 1 s.

## 15d trim
text: THE THROTTLE IS FULLY OPEN, AND THE AIRCRAFT CLIMBS. KEEP THE IAS NEAR 80 KNOTS. THEN ADJUST THE TRIM.
done (not shown): no steady force for 3 s at a steady speed, or 25 s. The coach (`trim-up`, `trim-down`) names the direction and the control: it depends on the trim that the learner had in slow flight.

## 16w why
text: WHEN THE WINGS ARE LEVEL, THIS AIRCRAFT STALLS NEAR 53 KNOTS.
text: IN A TURN, THE WINGS MUST GIVE MORE LIFT. WHEN THE WINGS TILT 60°, THEY STALL NEAR 75 KNOTS.
text: FLAPS GIVE MORE LIFT. YOU CAN THEN LAND AT A LOWER AIRSPEED. FLAPS ALSO SLOW THE AIRCRAFT.
text: DO NOT SET THE FLAPS TO 10° WHEN THE AIRSPEED IS MORE THAN 107 KNOTS.
done (not shown): the stall at 2,550 lb: 53 KCAS with the wings level, 75 KCAS at 60 degrees of bank: POH figure 5-3. The load factor there is 2: PHAK p. 5-34. Flaps give more lift and more drag: PHAK p. 6-8. The limit for 10 degrees is 110 KIAS, 107 KCAS: POH section 2.

## 16 flaps
keys: TAP [S] TO RAISE THE NOSE UNTIL THE IAS IS LESS THAN 100 KNOTS.
mouse: MOVE THE MOUSE TOWARD YOU TO RAISE THE NOSE UNTIL THE IAS IS LESS THAN 100 KNOTS.
pad: PULL [L STICK] BACK TO RAISE THE NOSE UNTIL THE IAS IS LESS THAN 100 KNOTS.
stick: PULL [STICK] BACK TO RAISE THE NOSE UNTIL THE IAS IS LESS THAN 100 KNOTS.
touch: SLIDE [PITCH · ROLL] DOWN TO RAISE THE NOSE UNTIL THE IAS IS LESS THAN 100 KNOTS.
done (not shown): the airspeed at 100 kt or less, or the flaps already down.

## 16b lower
keys: PRESS [X] TO SET THE FLAPS TO 10°.
mouse: PRESS [X] TO SET THE FLAPS TO 10°.
pad: PRESS [→] ON THE D-PAD TO SET THE FLAPS TO 10°.
stick: PRESS [FLAPS DOWN] TO SET THE FLAPS TO 10°.
touch: TAP [FLAPS DN] TO SET THE FLAPS TO 10°.
done (not shown): the flap lever at 10 degrees or more.

## 16c feel
keys: THE FLAPS INCREASE THE LIFT, AND THE NOSE RISES. TAP [W] TO LOWER THE NOSE.
mouse: THE FLAPS INCREASE THE LIFT, AND THE NOSE RISES. MOVE THE MOUSE AWAY FROM YOU A LITTLE TO LOWER THE NOSE.
pad: THE FLAPS INCREASE THE LIFT, AND THE NOSE RISES. PUSH [L STICK] FORWARD A LITTLE TO LOWER THE NOSE.
stick: THE FLAPS INCREASE THE LIFT, AND THE NOSE RISES. PUSH [STICK] FORWARD A LITTLE TO LOWER THE NOSE.
touch: THE FLAPS INCREASE THE LIFT, AND THE NOSE RISES. SLIDE [PITCH · ROLL] UP A LITTLE TO LOWER THE NOSE.
done (not shown): 4 s with the flaps down, and no steady force (or 20 s). The coach asks for trim (`trim-down`).

## 16d raise
keys: PRESS [Z] TO RAISE THE FLAPS.
mouse: PRESS [Z] TO RAISE THE FLAPS.
pad: PRESS [←] ON THE D-PAD TO RAISE THE FLAPS.
stick: PRESS [FLAPS UP] TO RAISE THE FLAPS.
touch: TAP [FLAPS UP] TO RAISE THE FLAPS.
done (not shown): the flap lever up.

## 16e trim
text: THE LIFT DECREASES, AND THE NOSE FALLS. RAISE THE NOSE TO THE HORIZON. THEN ADJUST THE TRIM.
done (not shown): no steady force for 3 s, or 20 s. The coach asks for trim (`trim-up`). The autopilot of the next step moves the trim itself.

## 17 hold
keys: PRESS [\] TO START THE AUTOPILOT (AP). THE AUTOPILOT KEEPS THE ALTITUDE AND LEVELS THE WINGS.
mouse: PRESS [\] TO START THE AUTOPILOT (AP). THE AUTOPILOT KEEPS THE ALTITUDE AND LEVELS THE WINGS.
pad: HOLD [X] FOR HALF A SECOND TO START THE AUTOPILOT (AP). THE AUTOPILOT KEEPS THE ALTITUDE AND LEVELS THE WINGS.
stick: HOLD [ACTIONS] FOR HALF A SECOND TO START THE AUTOPILOT (AP). THE AUTOPILOT KEEPS THE ALTITUDE AND LEVELS THE WINGS.
touch: HOLD [ACTIONS] TO START THE AUTOPILOT (AP). THE AUTOPILOT KEEPS THE ALTITUDE AND LEVELS THE WINGS.
done (not shown): engage the autopilot (wings level, altitude hold; the throttle stays where the learner set it). AP, bracketed, lights green. Keys: a press of its key; pad: a press of X for 0.5 s (a shorter press opens the Aircraft Actions list, see 17b); touch: a press of ACTIONS for 0.5 s. A pilot's input on the stick or the trim disconnects it; it cannot engage on the ground.

## 17b hold longer
keys: (not shown)
mouse: (not shown)
pad: A SHORT PRESS OPENS THE AIRCRAFT ACTIONS LIST. HOLD [X] UNTIL THE SCREEN SHOWS AP.
stick: A SHORT PRESS OPENS THE AIRCRAFT ACTIONS LIST. HOLD [ACTIONS] UNTIL THE SCREEN SHOWS AP.
touch: A SHORT PRESS OPENS THE AIRCRAFT ACTIONS LIST. HOLD [ACTIONS] UNTIL THE SCREEN SHOWS AP.
done (not shown): shown in step 17 in place of its words after a short press opened the Aircraft Actions list. The tutorial closes the list.

## 18 menu
keys: PRESS [P] TO OPEN THE PAUSE MENU. IN THIS MENU, YOU CAN RESTART OR END THE TUTORIAL.
mouse: PRESS [P] TO OPEN THE PAUSE MENU. IN THIS MENU, YOU CAN RESTART OR END THE TUTORIAL.
pad: PRESS [START] TO OPEN THE PAUSE MENU. IN THIS MENU, YOU CAN RESTART OR END THE TUTORIAL.
stick: PRESS [PAUSE] TO OPEN THE PAUSE MENU. IN THIS MENU, YOU CAN RESTART OR END THE TUTORIAL.
touch: TAP [PAUSE] TO OPEN THE PAUSE MENU. IN THIS MENU, YOU CAN RESTART OR END THE TUTORIAL.
done (not shown): open the pause menu.

## 19w why
text: YOU WILL LAND ON RUNWAY 30 AT SAN CARLOS. FOLLOW THE LINE. FLY TOWARD THE DIAMOND ON THE LINE.
text: DECREASE THE ENGINE POWER TO DESCEND. LOWER THE NOSE TO KEEP THE AIRSPEED NEAR 90 KNOTS.
done (not shown): the way down on less power with the nose for the airspeed: AFH chapter 9, p. 9-3. The way is a straight-in final: no pattern to learn, and the longest time on final to settle. The runway, its slope of 3 degrees and its traffic pattern (right, 800 ft) are in NASR, `third_party/faa_nasr`.

## 19 join
keys: TAP [S] OR [W] TO STOP THE AUTOPILOT. THEN FOLLOW THE LINE.
mouse: CLICK THE PICTURE. THEN MOVE THE MOUSE TO STOP THE AUTOPILOT. THEN FOLLOW THE LINE.
pad: MOVE [L STICK] TO STOP THE AUTOPILOT. THEN FOLLOW THE LINE.
stick: MOVE [STICK] TO STOP THE AUTOPILOT. THEN FOLLOW THE LINE.
touch: SLIDE [PITCH · ROLL] TO STOP THE AUTOPILOT. THEN FOLLOW THE LINE.
done (not shown): the autopilot off.

## 19b less power
keys: HOLD [F] FOR A SHORT TIME TO DECREASE THE ENGINE POWER. THE AIRCRAFT THEN DESCENDS.
mouse: HOLD [F] FOR A SHORT TIME TO DECREASE THE ENGINE POWER. THE AIRCRAFT THEN DESCENDS.
pad: PRESS [L1] ONCE TO DECREASE THE ENGINE POWER. THE AIRCRAFT THEN DESCENDS.
stick: PULL [THROTTLE] BACK A LITTLE TO DECREASE THE ENGINE POWER. THE AIRCRAFT THEN DESCENDS.
touch: SLIDE [THROTTLE] DOWN A LITTLE TO DECREASE THE ENGINE POWER. THE AIRCRAFT THEN DESCENDS.
done (not shown): the throttle at three quarters or less.

## 19c follow
text: FOLLOW THE LINE TO THE RUNWAY. KEEP THE IAS NEAR 90 KNOTS. KEEP THE AIRCRAFT ON HDG {hdg}.
done (not shown): near the centre line of the final and along it, 3.5 nautical miles from the runway or less. The coach's sections (below) take this sentence's place when something is off.

## 20w why
text: YOU ARE ON THE FINAL APPROACH. THE RUNWAY IS STRAIGHT AHEAD.
text: YOU MUST NOW DECREASE THE AIRSPEED. THE FLAPS HELP YOU TO FLY SLOWLY.
done (not shown): flaps on final: AFH chapter 9, p. 9-3.

## 20 approach
keys: HOLD [F] FOR A SHORT TIME TO DECREASE THE ENGINE POWER. KEEP THE NOSE UP UNTIL THE IAS IS 95 KNOTS.
mouse: HOLD [F] FOR A SHORT TIME TO DECREASE THE ENGINE POWER. KEEP THE NOSE UP UNTIL THE IAS IS 95 KNOTS.
pad: PRESS [L1] ONCE TO DECREASE THE ENGINE POWER. KEEP THE NOSE UP UNTIL THE IAS IS 95 KNOTS.
stick: PULL [THROTTLE] BACK A LITTLE TO DECREASE THE ENGINE POWER. KEEP THE NOSE UP UNTIL THE IAS IS 95 KNOTS.
touch: SLIDE [THROTTLE] DOWN A LITTLE TO DECREASE THE ENGINE POWER. KEEP THE NOSE UP UNTIL THE IAS IS 95 KNOTS.
done (not shown): the airspeed at 95 kt or less. The limit for 10 degrees is 107.

## 20x closed
text: THE THROTTLE IS CLOSED. KEEP THE NOSE UP UNTIL THE IAS IS 95 KNOTS.
done (not shown): in place of `20` for one whose throttle is closed already.

## 20b flaps 10
keys: PRESS [X] TO SET THE FLAPS TO 10°.
mouse: PRESS [X] TO SET THE FLAPS TO 10°.
pad: PRESS [→] ON THE D-PAD TO SET THE FLAPS TO 10°.
stick: PRESS [FLAPS DOWN] TO SET THE FLAPS TO 10°.
touch: TAP [FLAPS DN] TO SET THE FLAPS TO 10°.
done (not shown): the flap lever at 10 degrees or more.

## 20c slow to 75
keys: TAP [S] TO RAISE THE NOSE UNTIL THE IAS IS 75 KNOTS. FOLLOW THE LINE.
mouse: MOVE THE MOUSE TOWARD YOU A LITTLE TO RAISE THE NOSE UNTIL THE IAS IS 75 KNOTS. FOLLOW THE LINE.
pad: PULL [L STICK] BACK A LITTLE TO RAISE THE NOSE UNTIL THE IAS IS 75 KNOTS. FOLLOW THE LINE.
stick: PULL [STICK] BACK A LITTLE TO RAISE THE NOSE UNTIL THE IAS IS 75 KNOTS. FOLLOW THE LINE.
touch: SLIDE [PITCH · ROLL] DOWN A LITTLE TO RAISE THE NOSE UNTIL THE IAS IS 75 KNOTS. FOLLOW THE LINE.
done (not shown): the airspeed at 82 kt or less, or 1.7 nautical miles to go. The POH gives 65 to 75 KIAS for an approach with the flaps up.

## 21w why
text: LAND WITH THE FLAPS AT 30° AND THE AIRSPEED AT 65 KNOTS.
text: DO NOT SET THE FLAPS TO 30° WHEN THE AIRSPEED IS MORE THAN 85 KNOTS.
text: ONE POINT ON THE GROUND DOES NOT MOVE IN THE PICTURE. THE AIRCRAFT FLIES TOWARD THIS POINT.
text: KEEP THIS POINT AT THE START OF THE RUNWAY.
text: WHEN YOU ARE 20 FEET ABOVE THE RUNWAY, CLOSE THE THROTTLE.
text: THEN RAISE THE NOSE SLOWLY. THE MAIN WHEELS MUST TOUCH THE RUNWAY FIRST.
done (not shown): the last two are for the landing, and are read here: no card stops the flight near the ground. The round out, or flare, from 10 to 20 ft: AFH p. 9-8. The aiming point: AFH chapter 9, p. 9-4. The POH gives 60 to 70 KIAS for an approach with the flaps down, and 85 as the limit.

## 21 final
keys: HOLD [F] FOR A SHORT TIME TO DECREASE THE ENGINE POWER. WAIT UNTIL THE IAS IS LESS THAN 80 KNOTS.
mouse: HOLD [F] FOR A SHORT TIME TO DECREASE THE ENGINE POWER. WAIT UNTIL THE IAS IS LESS THAN 80 KNOTS.
pad: PRESS [L1] ONCE TO DECREASE THE ENGINE POWER. WAIT UNTIL THE IAS IS LESS THAN 80 KNOTS.
stick: PULL [THROTTLE] BACK A LITTLE TO DECREASE THE ENGINE POWER. WAIT UNTIL THE IAS IS LESS THAN 80 KNOTS.
touch: SLIDE [THROTTLE] DOWN A LITTLE TO DECREASE THE ENGINE POWER. WAIT UNTIL THE IAS IS LESS THAN 80 KNOTS.
done (not shown): the airspeed at 80 kt or less.

## 21x closed
text: THE THROTTLE IS CLOSED. WAIT UNTIL THE IAS IS LESS THAN 80 KNOTS.
done (not shown): in place of `21`, as `20x`.

## 21b flaps 30
keys: PRESS [X] TWICE TO SET THE FLAPS TO 30°.
mouse: PRESS [X] TWICE TO SET THE FLAPS TO 30°.
pad: PRESS [→] ON THE D-PAD TWICE TO SET THE FLAPS TO 30°.
stick: PRESS [FLAPS DOWN] TWICE TO SET THE FLAPS TO 30°.
touch: TAP [FLAPS DN] TWICE TO SET THE FLAPS TO 30°.
done (not shown): the flap lever at 30 degrees.

## 21c aim
text: RAISE OR LOWER THE NOSE TO KEEP THE IAS AT 65 KNOTS. ADJUST THE THROTTLE TO STAY ON THE LINE.
done (not shown): 100 ft above the runway. An approach that is not stable below 300 ft is given up (step 24): AFH p. 9-6.

## 22 land
text: KEEP THE IAS AT 65 KNOTS. FOLLOW THE LINE UNTIL YOU ARE 20 FEET ABOVE THE RUNWAY.
done (not shown): about 25 ft above the ground, or three seconds from it for a fast descent.

## 22b throttle
keys: NOW HOLD [F] TO CLOSE THE THROTTLE.
mouse: NOW HOLD [F] TO CLOSE THE THROTTLE.
pad: NOW PRESS [L1] TWICE TO CLOSE THE THROTTLE.
stick: NOW PULL [THROTTLE] FULLY BACK TO CLOSE THE THROTTLE.
touch: NOW SLIDE [THROTTLE] TO THE BOTTOM TO CLOSE THE THROTTLE.
done (not shown): the throttle closed.

## 22c flare
keys: TAP [S] AGAIN AND AGAIN TO RAISE THE NOSE SLOWLY UNTIL THE WHEELS TOUCH THE RUNWAY.
mouse: MOVE THE MOUSE TOWARD YOU SLOWLY TO RAISE THE NOSE UNTIL THE WHEELS TOUCH THE RUNWAY.
pad: PULL [L STICK] BACK SLOWLY TO RAISE THE NOSE UNTIL THE WHEELS TOUCH THE RUNWAY.
stick: PULL [STICK] BACK SLOWLY TO RAISE THE NOSE UNTIL THE WHEELS TOUCH THE RUNWAY.
touch: SLIDE [PITCH · ROLL] DOWN SLOWLY TO RAISE THE NOSE UNTIL THE WHEELS TOUCH THE RUNWAY.
done (not shown): the wheels on the runway. In the air 400 m past its start (600 m if the wheels are nearly down), or beside it: a go-around (step 24).

## 23 stop
keys: THE WHEELS ARE ON THE RUNWAY. HOLD [F] TO CLOSE THE THROTTLE.
mouse: THE WHEELS ARE ON THE RUNWAY. HOLD [F] TO CLOSE THE THROTTLE.
pad: THE WHEELS ARE ON THE RUNWAY. PRESS [L1] TWICE TO CLOSE THE THROTTLE.
stick: THE WHEELS ARE ON THE RUNWAY. PULL [THROTTLE] FULLY BACK TO CLOSE THE THROTTLE.
touch: THE WHEELS ARE ON THE RUNWAY. SLIDE [THROTTLE] TO THE BOTTOM TO CLOSE THE THROTTLE.
done (not shown): the throttle closed.

## 23b brake
keys: HOLD [SPACE] TO STOP THE AIRCRAFT. TAP [Q] OR [E] TO STAY ON THE CENTRE LINE.
mouse: HOLD [SPACE] TO STOP THE AIRCRAFT. TAP [Q] OR [E] TO STAY ON THE CENTRE LINE.
pad: HOLD [A] TO STOP THE AIRCRAFT. PRESS [L2] OR [R2] A LITTLE TO STAY ON THE CENTRE LINE.
stick: HOLD [TRIGGER] TO STOP THE AIRCRAFT. TURN [TWIST] A LITTLE TO STAY ON THE CENTRE LINE.
touch: HOLD [BRAKE] TO STOP THE AIRCRAFT. SLIDE [RUDDER] A LITTLE TO STAY ON THE CENTRE LINE.
done (not shown): standing on the runway for half a second. This completes the tutorial. The wheels off the runway are a mistake: the learner starts again on short final.

## 24w why
text: IT IS NOT SAFE TO LAND FROM THIS APPROACH. CLIMB, AND THEN FLY THE APPROACH AGAIN.
text: PILOTS CALL THIS PROCEDURE A GO-AROUND. A GO-AROUND IS A NORMAL PROCEDURE.
done (not shown): the go-around, a normal manoeuvre: AFH p. 9-10 to 9-12. The card shows at the first one only.

## 24 around
keys: HOLD [R] TO OPEN THE THROTTLE FULLY. KEEP THE NOSE A LITTLE ABOVE THE HORIZON.
mouse: HOLD [R] TO OPEN THE THROTTLE FULLY. KEEP THE NOSE A LITTLE ABOVE THE HORIZON.
pad: PRESS [R1] TWICE TO OPEN THE THROTTLE FULLY. KEEP THE NOSE A LITTLE ABOVE THE HORIZON.
stick: PUSH [THROTTLE] FULLY FORWARD TO OPEN THE THROTTLE FULLY. KEEP THE NOSE A LITTLE ABOVE THE HORIZON.
touch: SLIDE [THROTTLE] TO THE TOP TO OPEN THE THROTTLE FULLY. KEEP THE NOSE A LITTLE ABOVE THE HORIZON.
done (not shown): the throttle at 95 % or more. Power, attitude, configuration, in this order: AFH p. 9-11.

## 24b flaps 20
keys: PRESS [Z] ONCE TO SET THE FLAPS TO 20°.
mouse: PRESS [Z] ONCE TO SET THE FLAPS TO 20°.
pad: PRESS [←] ON THE D-PAD ONCE TO SET THE FLAPS TO 20°.
stick: PRESS [FLAPS UP] ONCE TO SET THE FLAPS TO 20°.
touch: TAP [FLAPS UP] ONCE TO SET THE FLAPS TO 20°.
done (not shown): the flap lever at 20 degrees or less.

## 24c climb
text: CLIMB STRAIGHT AHEAD. RAISE OR LOWER THE NOSE TO KEEP THE IAS NEAR 70 KNOTS.
done (not shown): 500 ft above the runway.

## 24d flaps up
keys: PRESS [Z] TWICE TO RAISE THE FLAPS FULLY. THEN FOLLOW THE LINE BACK TO THE RUNWAY.
mouse: PRESS [Z] TWICE TO RAISE THE FLAPS FULLY. THEN FOLLOW THE LINE BACK TO THE RUNWAY.
pad: PRESS [←] ON THE D-PAD TWICE TO RAISE THE FLAPS FULLY. THEN FOLLOW THE LINE BACK TO THE RUNWAY.
stick: PRESS [FLAPS UP] TWICE TO RAISE THE FLAPS FULLY. THEN FOLLOW THE LINE BACK TO THE RUNWAY.
touch: TAP [FLAPS UP] TWICE TO RAISE THE FLAPS FULLY. THEN FOLLOW THE LINE BACK TO THE RUNWAY.
done (not shown): the flap lever up. The line then leads round the traffic pattern, on the right, to another final (step 19).

## resume
text: SELECT RESUME TO CONTINUE. THE AUTOPILOT STAYS ON.
done (not shown): choose Resume in the pause menu. The flight continues with the autopilot still on: pausing and resuming do not disconnect it (t3/wing-level-autopilot: the autopilot command is ignored while paused, and only stick or trim input disconnects it). It holds the wings level and the altitude at which it engaged. The throttle stays the learner's.

## high-power coach
keys: YOU ARE TOO HIGH. HOLD [F] UNTIL THE THROTTLE (THR) IS AT {thr} %.
mouse: YOU ARE TOO HIGH. HOLD [F] UNTIL THE THROTTLE (THR) IS AT {thr} %.
pad: YOU ARE TOO HIGH. PRESS [L1] UNTIL THE THROTTLE (THR) IS AT {thr} %.
stick: YOU ARE TOO HIGH. PULL [THROTTLE] BACK UNTIL THE THROTTLE (THR) IS AT {thr} %.
touch: YOU ARE TOO HIGH. SLIDE [THROTTLE] DOWN UNTIL THE THROTTLE IS AT {thr} %.
done (not shown): the coach's (`session/src/arrival.rs`): it takes the place of a step's words when the height, the airspeed or the track is off and does not come back by itself. `{hdg}` is the heading of the next leg. `{thr}` is the throttle setting that brings the aircraft back to the way and to its airspeed, to 5 %. Both stay the same until the pilot is there, unless they are clearly wrong. The coach waits after each correction, and longer before the reverse of it.

## high-nose coach
keys: YOU ARE TOO HIGH. TAP [W] TO LOWER THE NOSE.
mouse: YOU ARE TOO HIGH. MOVE THE MOUSE AWAY FROM YOU A LITTLE TO LOWER THE NOSE.
pad: YOU ARE TOO HIGH. PUSH [L STICK] FORWARD A LITTLE TO LOWER THE NOSE.
stick: YOU ARE TOO HIGH. PUSH [STICK] FORWARD A LITTLE TO LOWER THE NOSE.
touch: YOU ARE TOO HIGH. SLIDE [PITCH · ROLL] UP A LITTLE TO LOWER THE NOSE.
done (not shown): as `high-power`.

## low-power coach
keys: YOU ARE TOO LOW. HOLD [R] UNTIL THE THROTTLE (THR) IS AT {thr} %.
mouse: YOU ARE TOO LOW. HOLD [R] UNTIL THE THROTTLE (THR) IS AT {thr} %.
pad: YOU ARE TOO LOW. PRESS [R1] UNTIL THE THROTTLE (THR) IS AT {thr} %.
stick: YOU ARE TOO LOW. PUSH [THROTTLE] FORWARD UNTIL THE THROTTLE (THR) IS AT {thr} %.
touch: YOU ARE TOO LOW. SLIDE [THROTTLE] UP UNTIL THE THROTTLE IS AT {thr} %.
done (not shown): as `high-power`.

## low-nose coach
keys: YOU ARE TOO LOW. TAP [S] TO RAISE THE NOSE.
mouse: YOU ARE TOO LOW. MOVE THE MOUSE TOWARD YOU A LITTLE TO RAISE THE NOSE.
pad: YOU ARE TOO LOW. PULL [L STICK] BACK A LITTLE TO RAISE THE NOSE.
stick: YOU ARE TOO LOW. PULL [STICK] BACK A LITTLE TO RAISE THE NOSE.
touch: YOU ARE TOO LOW. SLIDE [PITCH · ROLL] DOWN A LITTLE TO RAISE THE NOSE.
done (not shown): as `high-power`.

## sinks coach
keys: YOU DESCEND TOO FAST. HOLD [R] UNTIL THE THROTTLE (THR) IS AT {thr} %.
mouse: YOU DESCEND TOO FAST. HOLD [R] UNTIL THE THROTTLE (THR) IS AT {thr} %.
pad: YOU DESCEND TOO FAST. PRESS [R1] UNTIL THE THROTTLE (THR) IS AT {thr} %.
stick: YOU DESCEND TOO FAST. PUSH [THROTTLE] FORWARD UNTIL THE THROTTLE (THR) IS AT {thr} %.
touch: YOU DESCEND TOO FAST. SLIDE [THROTTLE] UP UNTIL THE THROTTLE IS AT {thr} %.
done (not shown): as `high-power`.

## floats coach
keys: YOU DESCEND TOO SLOWLY. HOLD [F] UNTIL THE THROTTLE (THR) IS AT {thr} %.
mouse: YOU DESCEND TOO SLOWLY. HOLD [F] UNTIL THE THROTTLE (THR) IS AT {thr} %.
pad: YOU DESCEND TOO SLOWLY. PRESS [L1] UNTIL THE THROTTLE (THR) IS AT {thr} %.
stick: YOU DESCEND TOO SLOWLY. PULL [THROTTLE] BACK UNTIL THE THROTTLE (THR) IS AT {thr} %.
touch: YOU DESCEND TOO SLOWLY. SLIDE [THROTTLE] DOWN UNTIL THE THROTTLE IS AT {thr} %.
done (not shown): as `high-power`.

## climbs coach
keys: THE AIRCRAFT CLIMBS, AND THE IAS DECREASES. TAP [W] TO LOWER THE NOSE.
mouse: THE AIRCRAFT CLIMBS, AND THE IAS DECREASES. MOVE THE MOUSE AWAY FROM YOU A LITTLE TO LOWER THE NOSE.
pad: THE AIRCRAFT CLIMBS, AND THE IAS DECREASES. PUSH [L STICK] FORWARD A LITTLE TO LOWER THE NOSE.
stick: THE AIRCRAFT CLIMBS, AND THE IAS DECREASES. PUSH [STICK] FORWARD A LITTLE TO LOWER THE NOSE.
touch: THE AIRCRAFT CLIMBS, AND THE IAS DECREASES. SLIDE [PITCH · ROLL] UP A LITTLE TO LOWER THE NOSE.
done (not shown): the nose sets the airspeed: AFH chapter 9, p. 9-3.

## fast-power coach
keys: YOU ARE TOO FAST. HOLD [F] UNTIL THE THROTTLE (THR) IS AT {thr} %.
mouse: YOU ARE TOO FAST. HOLD [F] UNTIL THE THROTTLE (THR) IS AT {thr} %.
pad: YOU ARE TOO FAST. PRESS [L1] UNTIL THE THROTTLE (THR) IS AT {thr} %.
stick: YOU ARE TOO FAST. PULL [THROTTLE] BACK UNTIL THE THROTTLE (THR) IS AT {thr} %.
touch: YOU ARE TOO FAST. SLIDE [THROTTLE] DOWN UNTIL THE THROTTLE IS AT {thr} %.
done (not shown): as `high-power`.

## fast-nose coach
keys: YOU ARE TOO FAST. TAP [S] TO RAISE THE NOSE.
mouse: YOU ARE TOO FAST. MOVE THE MOUSE TOWARD YOU A LITTLE TO RAISE THE NOSE.
pad: YOU ARE TOO FAST. PULL [L STICK] BACK A LITTLE TO RAISE THE NOSE.
stick: YOU ARE TOO FAST. PULL [STICK] BACK A LITTLE TO RAISE THE NOSE.
touch: YOU ARE TOO FAST. SLIDE [PITCH · ROLL] DOWN A LITTLE TO RAISE THE NOSE.
done (not shown): as `high-power`.

## slow-power coach
keys: YOU ARE TOO SLOW. HOLD [R] UNTIL THE THROTTLE (THR) IS AT {thr} %.
mouse: YOU ARE TOO SLOW. HOLD [R] UNTIL THE THROTTLE (THR) IS AT {thr} %.
pad: YOU ARE TOO SLOW. PRESS [R1] UNTIL THE THROTTLE (THR) IS AT {thr} %.
stick: YOU ARE TOO SLOW. PUSH [THROTTLE] FORWARD UNTIL THE THROTTLE (THR) IS AT {thr} %.
touch: YOU ARE TOO SLOW. SLIDE [THROTTLE] UP UNTIL THE THROTTLE IS AT {thr} %.
done (not shown): as `high-power`.

## slow-nose coach
keys: YOU ARE TOO SLOW. TAP [W] TO LOWER THE NOSE.
mouse: YOU ARE TOO SLOW. MOVE THE MOUSE AWAY FROM YOU A LITTLE TO LOWER THE NOSE.
pad: YOU ARE TOO SLOW. PUSH [L STICK] FORWARD A LITTLE TO LOWER THE NOSE.
stick: YOU ARE TOO SLOW. PUSH [STICK] FORWARD A LITTLE TO LOWER THE NOSE.
touch: YOU ARE TOO SLOW. SLIDE [PITCH · ROLL] UP A LITTLE TO LOWER THE NOSE.
done (not shown): as `high-power`.

## left coach
keys: TAP [A] TO TURN LEFT. WHEN THE SCREEN SHOWS HDG {hdg}, LEVEL THE WINGS.
mouse: MOVE THE MOUSE LEFT TO TURN LEFT. WHEN THE SCREEN SHOWS HDG {hdg}, LEVEL THE WINGS.
pad: MOVE [L STICK] LEFT TO TURN LEFT. WHEN THE SCREEN SHOWS HDG {hdg}, LEVEL THE WINGS.
stick: MOVE [STICK] LEFT TO TURN LEFT. WHEN THE SCREEN SHOWS HDG {hdg}, LEVEL THE WINGS.
touch: SLIDE [PITCH · ROLL] LEFT TO TURN LEFT. WHEN THE SCREEN SHOWS HDG {hdg}, LEVEL THE WINGS.
done (not shown): as `high-power`.

## right coach
keys: TAP [D] TO TURN RIGHT. WHEN THE SCREEN SHOWS HDG {hdg}, LEVEL THE WINGS.
mouse: MOVE THE MOUSE RIGHT TO TURN RIGHT. WHEN THE SCREEN SHOWS HDG {hdg}, LEVEL THE WINGS.
pad: MOVE [L STICK] RIGHT TO TURN RIGHT. WHEN THE SCREEN SHOWS HDG {hdg}, LEVEL THE WINGS.
stick: MOVE [STICK] RIGHT TO TURN RIGHT. WHEN THE SCREEN SHOWS HDG {hdg}, LEVEL THE WINGS.
touch: SLIDE [PITCH · ROLL] RIGHT TO TURN RIGHT. WHEN THE SCREEN SHOWS HDG {hdg}, LEVEL THE WINGS.
done (not shown): as `high-power`.

## trim-up coach
keys: YOU KEEP THE NOSE UP WITH [S]. HOLD [G] TO TRIM THE NOSE UP UNTIL YOU DO NOT NEED [S].
mouse: YOU MUST PULL TO KEEP THE NOSE UP. HOLD [G] TO TRIM THE NOSE UP UNTIL YOU DO NOT NEED TO PULL.
pad: YOU MUST PULL TO KEEP THE NOSE UP. HOLD [↓] ON THE D-PAD TO TRIM THE NOSE UP UNTIL YOU DO NOT NEED TO PULL.
stick: YOU MUST PULL TO KEEP THE NOSE UP. USE [TRIM UP] TO TRIM THE NOSE UP UNTIL YOU DO NOT NEED TO PULL.
touch: YOU MUST PULL TO KEEP THE NOSE UP. HOLD [TRIM UP] UNTIL YOU DO NOT NEED TO PULL.
done (not shown): the coach's (`session/src/trimming.rs`), when nothing else is more off: the learner has held a steady pull for 3 s at a steady speed, not in a turn. It shows in steps 13, 15, 16, 19, 20, 21 and 24, not below 200 ft on final. It goes away when the trim is right, or after 10 s without an answer. It comes again only after another change of speed, power or flaps, or if the trim goes past.

## trim-down coach
keys: YOU KEEP THE NOSE DOWN WITH [W]. HOLD [T] TO TRIM THE NOSE DOWN UNTIL YOU DO NOT NEED [W].
mouse: YOU MUST PUSH TO KEEP THE NOSE DOWN. HOLD [T] TO TRIM THE NOSE DOWN UNTIL YOU DO NOT NEED TO PUSH.
pad: YOU MUST PUSH TO KEEP THE NOSE DOWN. HOLD [↑] ON THE D-PAD TO TRIM THE NOSE DOWN UNTIL YOU DO NOT NEED TO PUSH.
stick: YOU MUST PUSH TO KEEP THE NOSE DOWN. USE [TRIM DOWN] TO TRIM THE NOSE DOWN UNTIL YOU DO NOT NEED TO PUSH.
touch: YOU MUST PUSH TO KEEP THE NOSE DOWN. HOLD [TRIM DN] UNTIL YOU DO NOT NEED TO PUSH.
done (not shown): as `trim-up`, for a steady push.

## release-up coach
keys: RELEASE [G]. YOU DO NOT NEED MORE TRIM.
mouse: RELEASE [G]. YOU DO NOT NEED MORE TRIM.
pad: RELEASE [↓] ON THE D-PAD. YOU DO NOT NEED MORE TRIM.
stick: RELEASE [TRIM UP]. YOU DO NOT NEED MORE TRIM.
touch: RELEASE [TRIM UP]. YOU DO NOT NEED MORE TRIM.
done (not shown): after `trim-up`, for one who still holds the trim 0.6 s after those words: for as long as it runs, and for a second. The longer it is held, the faster it runs, so a late release goes far past.

## release-down coach
keys: RELEASE [T]. YOU DO NOT NEED MORE TRIM.
mouse: RELEASE [T]. YOU DO NOT NEED MORE TRIM.
pad: RELEASE [↑] ON THE D-PAD. YOU DO NOT NEED MORE TRIM.
stick: RELEASE [TRIM DOWN]. YOU DO NOT NEED MORE TRIM.
touch: RELEASE [TRIM DN]. YOU DO NOT NEED MORE TRIM.
done (not shown): as `release-up`, after `trim-down`.

## rises coach
keys: THE NOSE RISES. TAP [W] TO KEEP THE VS NEAR 0. THEN HOLD [T] FOR A SHORT TIME TO TRIM THE NOSE DOWN.
mouse: THE NOSE RISES. MOVE THE MOUSE AWAY FROM YOU TO KEEP THE VS NEAR 0. THEN HOLD [T] FOR A SHORT TIME TO TRIM THE NOSE DOWN.
pad: THE NOSE RISES. PUSH [L STICK] FORWARD TO KEEP THE VS NEAR 0. THEN HOLD [↑] FOR A SHORT TIME TO TRIM THE NOSE DOWN.
stick: THE NOSE RISES. PUSH [STICK] FORWARD TO KEEP THE VS NEAR 0. THEN USE [TRIM DOWN] TO TRIM THE NOSE DOWN.
touch: THE NOSE RISES. SLIDE [PITCH · ROLL] UP TO KEEP THE VS NEAR 0. THEN HOLD [TRIM DN] FOR A SHORT TIME.
done (not shown): in step 11 only: the control let go, or a push that is still held, and the trim still too much nose up. It goes away when the vertical speed is near zero and no force is left. `falls` does not follow it for 10 s, nor while the trim runs, and the reverse.

## falls coach
keys: THE NOSE FALLS. TAP [S] TO KEEP THE VS NEAR 0. THEN HOLD [G] FOR A SHORT TIME TO TRIM THE NOSE UP.
mouse: THE NOSE FALLS. MOVE THE MOUSE TOWARD YOU TO KEEP THE VS NEAR 0. THEN HOLD [G] FOR A SHORT TIME TO TRIM THE NOSE UP.
pad: THE NOSE FALLS. PULL [L STICK] BACK TO KEEP THE VS NEAR 0. THEN HOLD [↓] FOR A SHORT TIME TO TRIM THE NOSE UP.
stick: THE NOSE FALLS. PULL [STICK] BACK TO KEEP THE VS NEAR 0. THEN USE [TRIM UP] TO TRIM THE NOSE UP.
touch: THE NOSE FALLS. SLIDE [PITCH · ROLL] DOWN TO KEEP THE VS NEAR 0. THEN HOLD [TRIM UP] FOR A SHORT TIME.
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
keys: CONTINUE [ENTER]
mouse: CONTINUE [ENTER]
pad: CONTINUE [A]
stick: CONTINUE [TRIGGER]
touch: TAP HERE TO CONTINUE
done (not shown): under a card. A tap or a click on the card does it too. The button must be pressed after the card shows.

## again
text: TRY AGAIN.
done (not shown): shown for 1 s after a mistake (`Mistake` in `tutorial.rs`); then the step starts again from its start position.

## end
text: YOU ARE AT SAN CARLOS. YOU COMPLETED THE FULL FLIGHT. WELL DONE!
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
