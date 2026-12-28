# ezfs fighter lessons: the script

This file is the source of every string the learner sees in the fighter lessons.
`lessons/src/words.rs` reads it when the program is built. The format is that of
[the first-flight tutorial](../../session/src/tutorial.md): do not change headings; you may change the words after
`keys:`, `mouse:`, `pad:`, `stick:`, `touch:`, and `text:` (the same words on every device).
Keep each `[NAME]` as it is. The game shows the name that the device in use prints there.
A sentence has at most two lines on a Steam Deck.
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
text: NOW FLY WITHOUT THE MARK. THIS ENEMY TURNS HARDER.
done (not shown): the enemy is shot down.

## pursuit PURSUIT
text: PURSUIT
done (not shown): the name of the lesson.

## pursuit-1 ahead
text: AIM AHEAD OF THE ENEMY, INSIDE ITS TURN. THE DISTANCE DECREASES.
done (not shown): nearer than 2.2 times the range where the guns meet.

## pursuit-2 behind
text: NOW AIM BEHIND THE ENEMY. THIS KEEPS YOU BEHIND IT.
done (not shown): behind the enemy, in range, as fast as it, for 2 s.

## pursuit-3 on your own
text: NOW FLY WITHOUT THE MARK. GO NEAR THE ENEMY. THEN STAY BEHIND IT.
done (not shown): as the step before.

## turn TURN WELL
text: TURN WELL
done (not shown): the name of the lesson.

## turn-1 the best turn
text: TURN BEHIND THE ENEMY AT FULL THROTTLE. PULL HARD, BUT KEEP SPEED.
done (not shown): so far round behind the enemy that it is ahead.

## turn-2 on your own
text: NOW FLY WITHOUT THE MARK. TURN BEHIND THE ENEMY.
done (not shown): as the step before.

## break BREAK TURN
text: BREAK TURN
done (not shown): the name of the lesson.

## break-why
text: THE ENEMY ATTACKS. TURN HARD ACROSS ITS PATH. THEN IT FLIES PAST YOU.
done (not shown): before the first repetition, while the flight stands.

## break-1 wait
keys: LOOK BACK WITH [C]. WAIT UNTIL THE ENEMY IS AT 1,500 FT.
mouse: LOOK BACK WITH [C]. WAIT UNTIL THE ENEMY IS AT 1,500 FT.
pad: LOOK BACK WITH [Y]. WAIT UNTIL THE ENEMY IS AT 1,500 FT.
stick: LOOK BACK WITH [VIEW]. WAIT UNTIL THE ENEMY IS AT 1,500 FT.
touch: LOOK BACK WITH [VIEW]. WAIT UNTIL THE ENEMY IS AT 1,500 FT.
done (not shown): the enemy is nearer than 1,500 ft, or the player turns.

## break-2 toward it
text: NOW! TURN HARD {side}, TOWARD THE ENEMY.
done (not shown): the enemy has flown past: the aircraft is more than 63° off its nose.

## break-3 back
text: THE ENEMY FLIES PAST. TURN BACK {side}, BEHIND IT.
done (not shown): behind the enemy, before the nose and in range, for 1.5 s.

## break-behind
text: THE ENEMY IS AHEAD. NOW STAY BEHIND IT.
done (not shown): the second half of the step before.

## break-4 on your own
text: NOW FLY WITHOUT THE MARK. WAIT. BREAK. THEN TURN BACK.
done (not shown): as the step before.

## break-harder
text: PULL HARDER: {g} OF {of} G.
done (not shown): the game puts numbers and sides in the place of the names in braces.

## broke-early
text: YOU BROKE AT {much}. WAIT UNTIL 1,500 FT.
done (not shown): after a repetition or a mistake, as the four that follow.

## broke-wrong
text: YOU TURNED AWAY FROM THE ENEMY. TURN TOWARD IT.

## broke-late
text: YOU BROKE AT {much}. BREAK BETWEEN 1,500 AND 1,000 FT.

## broke-gently
text: YOU PULLED {g} OF {of} G. PULL HARDER.

## broke-well
text: YOU BROKE AT {much} AND PULLED {g} OF {of} G.

## high-yo-yo HIGH YO-YO
text: HIGH YO-YO
done (not shown): the name of the lesson.

## high-yo-yo-1 up
text: YOU ARE TOO FAST FOR THIS TURN. RAISE THE NOSE ABOVE THE ENEMY.
done (not shown): the height is won, or part of it and the closure is gone.

## high-yo-yo-2 down
text: ROLL TOWARD THE ENEMY. LOWER THE NOSE BEHIND IT.
done (not shown): behind the enemy, in range, as fast as it, for 2 s.

## high-yo-yo-2-then down there
text: YOU ARE LOW ENOUGH. NOW STAY BEHIND THE ENEMY.
done (not shown): as the step before. These words replace it when most of the height is gone.

## high-yo-yo-3 on your own
text: NOW FLY WITHOUT THE MARK. STAY BEHIND THE ENEMY.
done (not shown): as the step before, any way that works.

## low-yo-yo LOW YO-YO
text: LOW YO-YO
done (not shown): the name of the lesson.

## low-yo-yo-1 down
text: GO DOWN A LITTLE AT FULL THROTTLE. YOUR AIRSPEED INCREASES.
done (not shown): as fast as the enemy, or 0.4 of the radius of its turn below it.

## low-yo-yo-2 inside
text: YOU ARE FAST ENOUGH. DO NOT GO LOWER. TURN INSIDE THE ENEMY.
done (not shown): nearer than 0.7 times the distance at the start.

## low-yo-yo-3 up
text: YOU ARE NEAR ENOUGH. RAISE THE NOSE. GO BEHIND THE ENEMY.
done (not shown): behind the enemy, nearer than the radius of its turn.

## low-yo-yo-4 on your own
text: NOW FLY WITHOUT THE MARK. GO NEAR THE ENEMY, BEHIND IT.
done (not shown): as the step before.

## barrel-roll BARREL ROLL
text: BARREL ROLL
done (not shown): the name of the lesson.

## barrel-roll-1 up and over
text: THE ENEMY TURNS BACK. PULL UP AND ROLL OVER ITS PATH.
done (not shown): the height is won, or part of it and the closure is gone.

## barrel-roll-2 down
text: GO DOWN ON THE OTHER SIDE, BEHIND THE ENEMY.
done (not shown): behind the enemy, in range, as fast as it, for 1.5 s.

## barrel-roll-2-then down there
text: YOU ARE LOW ENOUGH. NOW STAY BEHIND THE ENEMY.
done (not shown): as the step before. These words replace it when most of the height is gone.

## barrel-roll-3 on your own
text: NOW FLY WITHOUT THE MARK. DO NOT FLY PAST THE ENEMY.
done (not shown): as the step before.

## scissors SCISSORS
text: SCISSORS
done (not shown): the name of the lesson.

## scissors-1 turn back
text: DECREASE THE THROTTLE. TURN BACK EACH TIME YOU CROSS. FLY SLOWER.
done (not shown): the enemy is ahead.

## scissors-1-then slow
text: YOU ARE SLOW ENOUGH. TURN BACK EACH TIME YOU CROSS.
done (not shown): as the step before. These words replace it when the aircraft is slower than the enemy.

## scissors-2 behind it
text: THE ENEMY IS AHEAD. NOW STAY BEHIND IT.
done (not shown): behind the enemy, in range, as fast as it, for 1.5 s.

## scissors-3 on your own
text: NOW FLY WITHOUT THE MARK. GO BEHIND THE ENEMY.
done (not shown): as the step before.

## merge MERGE
text: MERGE
done (not shown): the name of the lesson.

## merge-1 lead turn
text: THE ENEMY COMES HEAD-ON. TURN TOWARD ITS TAIL BEFORE YOU PASS IT.
done (not shown): the enemy is ahead.

## merge-1-then passed
text: YOU PASSED THE ENEMY. CONTINUE THE TURN TOWARD ITS TAIL.
done (not shown): as the step before. These words replace it when the enemy has passed.

## merge-2 behind it
text: THE ENEMY IS AHEAD. NOW STAY BEHIND IT.
done (not shown): the enemy before the nose, in range, and the player behind it, for 1.5 s.

## merge-3 on your own
text: NOW FLY WITHOUT THE MARK. GO BEHIND THE ENEMY.
done (not shown): as the step before.

## fight FREE FIGHT
text: FREE FIGHT
done (not shown): the name of the lesson.

## fight-1 use it all
text: THERE IS NO MARK. SHOOT DOWN THE ENEMY.
done (not shown): the enemy is shot down.

## fight-done
text: TIME {time}. {hits} OF {rounds} ROUNDS HIT. {taken} HITS ON YOU.
done (not shown): the end of the free fight. The game puts numbers in the place of the names in braces.

## hint-stall
text: THE WING STALLS. PULL LESS.

## hint-close
text: TOO NEAR. FLY OVER THE ENEMY.

## hint-fast
text: TOO FAST. DECREASE THE THROTTLE, OR RAISE THE NOSE.

## hint-far
text: TOO FAR BEHIND. SET FULL THROTTLE. LOWER THE NOSE A LITTLE.

## hint-fire
keys: IN RANGE. FIRE WITH [SPACE].
mouse: IN RANGE. FIRE WITH [LEFT BUTTON].
pad: IN RANGE. FIRE WITH [A].
stick: IN RANGE. FIRE WITH [TRIGGER].
touch: IN RANGE. FIRE WITH [FIRE].

## hint-slow
text: TOO SLOW TO TURN. PULL LESS.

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
text: THE WING STALLED. TRY AGAIN.

## again-deep
text: YOU ARE TOO LOW. TRY AGAIN.

## again-away
text: YOU ARE TOO FAR FROM THE ENEMY. TRY AGAIN.

## again-early
text: YOU TURNED TOO EARLY. THE ENEMY CAN FOLLOW YOU. TRY AGAIN.

## again-late
text: YOU TURNED TOO LATE. THE ENEMY CAN HIT YOU. TRY AGAIN.

## again-wrong
text: WRONG DIRECTION. TURN TOWARD THE ENEMY. TRY AGAIN.

## again-followed
text: THE ENEMY FOLLOWED YOU. TURN HARDER. TRY AGAIN.

## again-lost
text: THE ENEMY IS GONE. TRY AGAIN.

## coach-good
text: ALL THREE ARE GOOD. HOLD THEM.
done (not shown): the height, the airspeed and the nose are in their ranges.

## coach-keep
text: THIS IS CORRECT. CONTINUE.
done (not shown): one is off, but the player does what brings it back.

## coach-throttle-back
text: {much} TOO FAST. DECREASE THE THROTTLE.

## coach-climb
text: {much} TOO FAST. RAISE THE NOSE.

## coach-full-throttle
text: {much} TOO SLOW. SET FULL THROTTLE.

## coach-ease-for-speed
text: {much} TOO SLOW. TURN LESS.

## coach-less-bank
text: {much} TOO LOW. DECREASE THE BANK.

## coach-nose-up
text: {much} TOO LOW. RAISE THE NOSE.

## coach-nose-down
text: {much} TOO HIGH. LOWER THE NOSE.

## coach-turn-harder
text: THE NOSE IS {much} TOO FAR BEHIND. TURN HARDER.

## coach-ease-the-turn
text: THE NOSE IS {much} TOO FAR AHEAD. TURN LESS.

## cost-none
text: YOU MADE NO LARGE ERROR.
done (not shown): after a repetition. The others say which of the three cost the most.

## cost-high
text: LARGEST ERROR: ALTITUDE, {much} TOO HIGH FOR {time} S.

## cost-low
text: LARGEST ERROR: ALTITUDE, {much} TOO LOW FOR {time} S.

## cost-fast
text: LARGEST ERROR: AIRSPEED, {much} TOO FAST FOR {time} S.

## cost-slow
text: LARGEST ERROR: AIRSPEED, {much} TOO SLOW FOR {time} S.

## cost-ahead
text: LARGEST ERROR: AIM, {much} TOO FAR AHEAD FOR {time} S.

## cost-behind
text: LARGEST ERROR: AIM, {much} TOO FAR BEHIND FOR {time} S.

## good
text: GOOD.
done (not shown): one of the five times is done.

## end
text: LESSON DONE.
