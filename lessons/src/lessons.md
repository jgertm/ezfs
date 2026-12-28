# ezfs fighter lessons: the script

This file is the source of every string the learner sees in the fighter lessons.
`lessons/src/words.rs` reads it when the program is built. The format is that of
[the first-flight tutorial](../../session/src/tutorial.md): do not change headings; you may change the words after
`keys:`, `mouse:`, `pad:`, `stick:`, `touch:`, and `text:` (the same words on every device).
Keep each `[NAME]` as it is. The game shows the name that the device in use prints there.
A text has at most three lines on each screen (`//app:tutorial_words_test`). Obey the [player words](../../app/player-words.md).
Lines that start with `done (not shown):` tell the editor what ends a step.

## guns GUNS
text: GUNS
done (not shown): the name of the lesson in the menu and on its panel.

## guns-1 close in
text: FLY TO THE GOLD MARK BEHIND THE ENEMY.
done (not shown): nearer than 1.6 times the range where the guns meet: 490 m in the Corsair.

## guns-2 aim and fire
keys: KEEP THE DOT OF THE SIGHT ON THE ENEMY. FIRE SHORT BURSTS WITH [SPACE].
mouse: KEEP THE DOT OF THE SIGHT ON THE ENEMY. FIRE SHORT BURSTS WITH [LEFT BUTTON].
pad: KEEP THE DOT OF THE SIGHT ON THE ENEMY. FIRE SHORT BURSTS WITH [A].
stick: KEEP THE DOT OF THE SIGHT ON THE ENEMY. FIRE SHORT BURSTS WITH [TRIGGER].
touch: KEEP THE DOT OF THE SIGHT ON THE ENEMY. FIRE SHORT BURSTS WITH [FIRE].
done (not shown): the enemy is shot down.

## guns-3 on your own
text: NOW FLY WITHOUT THE GOLD MARK. SHOOT DOWN THE ENEMY. THIS ENEMY TURNS HARDER.
done (not shown): the enemy is shot down.

## pursuit PURSUIT
text: PURSUIT
done (not shown): the name of the lesson.

## pursuit-1 ahead
text: AIM AHEAD OF THE ENEMY, INSIDE ITS TURN. THE DISTANCE TO THE ENEMY THEN DECREASES.
done (not shown): nearer than 2.2 times the range where the guns meet.

## pursuit-2 behind
text: YOU ARE NEAR ENOUGH. NOW AIM BEHIND THE ENEMY TO STAY BEHIND IT.
done (not shown): behind the enemy, in range, as fast as it, for 2 s.

## pursuit-3 on your own
text: NOW FLY WITHOUT THE GOLD MARK. FLY NEARER TO THE ENEMY. THEN STAY BEHIND THE ENEMY.
done (not shown): as the step before.

## turn TURN WELL
text: TURN WELL
done (not shown): the name of the lesson.

## turn-1 the best turn
text: OPEN THE THROTTLE FULLY. TURN HARD TO GET BEHIND THE ENEMY. DO NOT LOSE TOO MUCH AIRSPEED.
done (not shown): so far round behind the enemy that it is ahead.

## turn-2 on your own
text: NOW FLY WITHOUT THE GOLD MARK. TURN HARD TO GET BEHIND THE ENEMY.
done (not shown): as the step before.

## break BREAK TURN
text: BREAK TURN
done (not shown): the name of the lesson.

## break-why
text: THE ENEMY ATTACKS FROM BEHIND. TURN HARD ACROSS ITS PATH. THE ENEMY THEN FLIES PAST YOU.
done (not shown): before the first repetition, while the flight stands.

## break-1 wait
keys: PRESS [C] TO LOOK BACK. WAIT UNTIL THE ENEMY IS 1,500 FT AWAY.
mouse: PRESS [C] TO LOOK BACK. WAIT UNTIL THE ENEMY IS 1,500 FT AWAY.
pad: PRESS [Y] TO LOOK BACK. WAIT UNTIL THE ENEMY IS 1,500 FT AWAY.
stick: PRESS [VIEW] TO LOOK BACK. WAIT UNTIL THE ENEMY IS 1,500 FT AWAY.
touch: TAP [VIEW] TO LOOK BACK. WAIT UNTIL THE ENEMY IS 1,500 FT AWAY.
done (not shown): the enemy is nearer than 1,500 ft, or the player turns.

## break-2 toward it
text: NOW TURN HARD {side}, TOWARD THE ENEMY.
done (not shown): the enemy has flown past: the aircraft is more than 63° off its nose.

## break-3 back
text: THE ENEMY FLIES PAST YOU. NOW TURN BACK {side} TO GET BEHIND THE ENEMY.
done (not shown): behind the enemy, before the nose and in range, for 1.5 s.

## break-behind
text: THE ENEMY IS AHEAD OF YOU. NOW STAY BEHIND THE ENEMY.
done (not shown): the second half of the step before.

## break-4 on your own
text: NOW FLY WITHOUT THE GOLD MARK. WAIT UNTIL THE ENEMY IS NEAR. THEN TURN HARD TOWARD THE ENEMY.
done (not shown): as the step before.

## break-harder
text: YOU PULL ONLY {g} G. THE AIRCRAFT CAN PULL {of} G. PULL HARDER.
done (not shown): the game puts numbers and sides in the place of the names in braces.

## broke-early
text: YOU TURNED WHEN THE ENEMY WAS {much} AWAY. WAIT UNTIL THE ENEMY IS 1,500 FT AWAY.
done (not shown): after a repetition or a mistake, as the four that follow.

## broke-wrong
text: YOU TURNED AWAY FROM THE ENEMY. TURN TOWARD THE ENEMY.

## broke-late
text: YOU TURNED WHEN THE ENEMY WAS {much} AWAY. TURN BEFORE THE DISTANCE IS 1,000 FT.

## broke-gently
text: YOU PULLED ONLY {g} G. THE AIRCRAFT CAN PULL {of} G. PULL HARDER.

## broke-well
text: YOU TURNED WHEN THE ENEMY WAS {much} AWAY. YOU PULLED {g} G. THE MAXIMUM WAS {of} G.

## high-yo-yo HIGH YO-YO
text: HIGH YO-YO
done (not shown): the name of the lesson.

## high-yo-yo-1 up
text: YOU ARE TOO FAST TO TURN WITH THE ENEMY. RAISE THE NOSE AND CLIMB ABOVE THE ENEMY.
done (not shown): the height is won, or part of it and the closure is gone.

## high-yo-yo-2 down
text: ROLL TOWARD THE ENEMY. THEN LOWER THE NOSE TO DESCEND BEHIND THE ENEMY.
done (not shown): behind the enemy, in range, as fast as it, for 2 s.

## high-yo-yo-2-then down there
text: YOU ARE LOW ENOUGH. STOP THE DESCENT. NOW STAY BEHIND THE ENEMY.
done (not shown): as the step before. These words replace it when most of the height is gone.

## high-yo-yo-3 on your own
text: NOW FLY WITHOUT THE GOLD MARK. STAY BEHIND THE ENEMY.
done (not shown): as the step before, any way that works.

## low-yo-yo LOW YO-YO
text: LOW YO-YO
done (not shown): the name of the lesson.

## low-yo-yo-1 down
text: OPEN THE THROTTLE FULLY. DESCEND A LITTLE TO INCREASE YOUR AIRSPEED.
done (not shown): as fast as the enemy, or 0.4 of the radius of its turn below it.

## low-yo-yo-2 inside
text: YOU ARE FAST ENOUGH. STOP THE DESCENT. FLY INSIDE THE TURN OF THE ENEMY.
done (not shown): nearer than 0.7 times the distance at the start.

## low-yo-yo-3 up
text: YOU ARE NEAR ENOUGH. RAISE THE NOSE TO CLIMB BEHIND THE ENEMY.
done (not shown): behind the enemy, nearer than the radius of its turn.

## low-yo-yo-4 on your own
text: NOW FLY WITHOUT THE GOLD MARK. FLY NEARER TO THE ENEMY. THEN STAY BEHIND THE ENEMY.
done (not shown): as the step before.

## barrel-roll BARREL ROLL
text: BARREL ROLL
done (not shown): the name of the lesson.

## barrel-roll-1 up and over
text: THE ENEMY TURNS BACK. RAISE THE NOSE, AND ROLL OVER THE PATH OF THE ENEMY.
done (not shown): the height is won, or part of it and the closure is gone.

## barrel-roll-2 down
text: NOW DESCEND ON THE OTHER SIDE OF THE PATH, BEHIND THE ENEMY.
done (not shown): behind the enemy, in range, as fast as it, for 1.5 s.

## barrel-roll-2-then down there
text: YOU ARE LOW ENOUGH. STOP THE DESCENT. NOW STAY BEHIND THE ENEMY.
done (not shown): as the step before. These words replace it when most of the height is gone.

## barrel-roll-3 on your own
text: NOW FLY WITHOUT THE GOLD MARK. DO NOT FLY PAST THE ENEMY.
done (not shown): as the step before.

## scissors SCISSORS
text: SCISSORS
done (not shown): the name of the lesson.

## scissors-1 turn back
text: DECREASE THE THROTTLE TO GET BEHIND THE ENEMY. TURN BACK EACH TIME YOU CROSS ITS PATH.
done (not shown): the enemy is ahead.

## scissors-1-then slow
text: YOU ARE SLOW ENOUGH. TURN BACK EACH TIME YOU CROSS THE PATH OF THE ENEMY.
done (not shown): as the step before. These words replace it when the aircraft is slower than the enemy.

## scissors-2 behind it
text: THE ENEMY IS AHEAD OF YOU. NOW STAY BEHIND THE ENEMY.
done (not shown): behind the enemy, in range, as fast as it, for 1.5 s.

## scissors-3 on your own
text: NOW FLY WITHOUT THE GOLD MARK. GET BEHIND THE ENEMY.
done (not shown): as the step before.

## merge MERGE
text: MERGE
done (not shown): the name of the lesson.

## merge-1 lead turn
text: THE ENEMY FLIES STRAIGHT TOWARD YOU. TURN TOWARD ITS TAIL BEFORE YOU PASS THE ENEMY.
done (not shown): the enemy is ahead.

## merge-1-then passed
text: YOU PASSED THE ENEMY. CONTINUE TO TURN TOWARD ITS TAIL.
done (not shown): as the step before. These words replace it when the enemy has passed.

## merge-2 behind it
text: THE ENEMY IS AHEAD OF YOU. NOW STAY BEHIND THE ENEMY.
done (not shown): the enemy before the nose, in range, and the player behind it, for 1.5 s.

## merge-3 on your own
text: NOW FLY WITHOUT THE GOLD MARK. GET BEHIND THE ENEMY.
done (not shown): as the step before.

## fight FREE FIGHT
text: FREE FIGHT
done (not shown): the name of the lesson.

## fight-1 use it all
text: THIS FIGHT DOES NOT HAVE A GOLD MARK. SHOOT DOWN THE ENEMY.
done (not shown): the enemy is shot down.

## fight-done
text: THE FIGHT TIME WAS {time}. {hits} OF YOUR {rounds} ROUNDS HIT THE ENEMY. {taken} ROUNDS HIT YOU.
done (not shown): the end of the free fight. The game puts numbers in the place of the names in braces.

## hint-stall
text: THE WINGS STALL. PULL LESS.

## hint-close
text: YOU ARE TOO NEAR. FLY ABOVE THE ENEMY.

## hint-fast
text: YOU ARE TOO FAST. DECREASE THE THROTTLE OR RAISE THE NOSE.

## hint-far
text: YOU ARE TOO FAR BEHIND. OPEN THE THROTTLE FULLY. LOWER THE NOSE A LITTLE.

## hint-fire
keys: THE ENEMY IS IN RANGE. PRESS [SPACE] TO FIRE.
mouse: THE ENEMY IS IN RANGE. PRESS [LEFT BUTTON] TO FIRE.
pad: THE ENEMY IS IN RANGE. PRESS [A] TO FIRE.
stick: THE ENEMY IS IN RANGE. PRESS [TRIGGER] TO FIRE.
touch: THE ENEMY IS IN RANGE. TAP [FIRE] TO FIRE.

## hint-slow
text: YOU ARE TOO SLOW TO TURN HARD. PULL LESS.

## hint-harder
text: PULL HARDER.

## again-beaten
text: THE ENEMY IS BEHIND YOU. TRY AGAIN.

## again-hit
text: THE ENEMY HIT YOU. TRY AGAIN.

## again-overshot
text: YOU FLEW PAST THE ENEMY. TRY AGAIN.

## again-crashed
text: YOU CRASHED. TRY AGAIN.

## again-stalled
text: THE WINGS STALLED. TRY AGAIN.

## again-deep
text: YOU ARE TOO LOW. TRY AGAIN.

## again-away
text: YOU ARE TOO FAR FROM THE ENEMY. TRY AGAIN.

## again-early
text: YOU TURNED TOO EARLY. THE ENEMY CAN FOLLOW YOU. TRY AGAIN.

## again-late
text: YOU TURNED TOO LATE. THE ENEMY CAN HIT YOU. TRY AGAIN.

## again-wrong
text: YOU TURNED AWAY FROM THE ENEMY. TURN TOWARD THE ENEMY. TRY AGAIN.

## again-followed
text: THE ENEMY FOLLOWED YOU. TURN HARDER. TRY AGAIN.

## again-lost
text: THE ENEMY CRASHED. TRY AGAIN.

## coach-good
text: YOUR ALTITUDE, AIRSPEED, AND AIM ARE GOOD. DO NOT CHANGE THEM.
done (not shown): the height, the airspeed and the nose are in their ranges.

## coach-keep
text: YOUR CORRECTION IS GOOD. CONTINUE.
done (not shown): one is off, but the player does what brings it back.

## coach-throttle-back
text: YOU ARE {much} TOO FAST. DECREASE THE THROTTLE.

## coach-climb
text: YOU ARE {much} TOO FAST. RAISE THE NOSE.

## coach-full-throttle
text: YOU ARE {much} TOO SLOW. OPEN THE THROTTLE FULLY.

## coach-ease-for-speed
text: YOU ARE {much} TOO SLOW. TURN LESS.

## coach-less-bank
text: YOU ARE {much} TOO LOW. DECREASE THE BANK.

## coach-nose-up
text: YOU ARE {much} TOO LOW. RAISE THE NOSE.

## coach-nose-down
text: YOU ARE {much} TOO HIGH. LOWER THE NOSE.

## coach-turn-harder
text: THE NOSE POINTS {much} TOO FAR BEHIND THE ENEMY. TURN HARDER.

## coach-ease-the-turn
text: THE NOSE POINTS {much} TOO FAR AHEAD OF THE ENEMY. TURN LESS.

## cost-none
text: YOU MADE NO LARGE ERROR.
done (not shown): after a repetition. The others say which of the three cost the most.

## cost-high
text: YOUR LARGEST ERROR WAS THE ALTITUDE. YOU WERE {much} TOO HIGH FOR {time} SECONDS.

## cost-low
text: YOUR LARGEST ERROR WAS THE ALTITUDE. YOU WERE {much} TOO LOW FOR {time} SECONDS.

## cost-fast
text: YOUR LARGEST ERROR WAS THE AIRSPEED. YOU WERE {much} TOO FAST FOR {time} SECONDS.

## cost-slow
text: YOUR LARGEST ERROR WAS THE AIRSPEED. YOU WERE {much} TOO SLOW FOR {time} SECONDS.

## cost-ahead
text: YOUR LARGEST ERROR WAS THE AIM. THE NOSE WAS {much} TOO FAR AHEAD FOR {time} SECONDS.

## cost-behind
text: YOUR LARGEST ERROR WAS THE AIM. THE NOSE WAS {much} TOO FAR BEHIND FOR {time} SECONDS.

## good
text: GOOD.
done (not shown): one of the five times is done.

## end
text: THE LESSON IS COMPLETE.
