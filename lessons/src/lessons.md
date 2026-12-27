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
text: FLY TO THE GOLD MARK, CLOSE BEHIND THE ENEMY.
done (not shown): nearer than 1.6 times the range where the guns meet: 490 m in the Corsair.

## guns-2 aim and fire
keys: KEEP THE DOT OF THE SIGHT ON THE ENEMY. FIRE SHORT BURSTS WITH [SPACE].
mouse: KEEP THE DOT OF THE SIGHT ON THE ENEMY. FIRE SHORT BURSTS WITH [LEFT BUTTON].
pad: KEEP THE DOT OF THE SIGHT ON THE ENEMY. FIRE SHORT BURSTS WITH [A].
stick: KEEP THE DOT OF THE SIGHT ON THE ENEMY. FIRE SHORT BURSTS WITH [TRIGGER].
touch: KEEP THE DOT OF THE SIGHT ON THE ENEMY. FIRE SHORT BURSTS WITH [FIRE].
done (not shown): the enemy is shot down.

## guns-3 on your own
text: YOUR TURN, WITHOUT THE MARK. THIS ENEMY TURNS HARDER.
done (not shown): the enemy is shot down.

## pursuit PURSUIT
text: PURSUIT
done (not shown): the name of the lesson.

## pursuit-1 ahead
text: AIM AHEAD OF THE ENEMY, INSIDE ITS TURN. YOU COME NEARER.
done (not shown): nearer than 2.2 times the range where the guns meet.

## pursuit-2 behind
text: NOW AIM BEHIND IT. YOU STAY BEHIND.
done (not shown): behind the enemy, in range, as fast as it, for 2 s.

## pursuit-3 on your own
text: YOUR TURN, WITHOUT THE MARK. COME NEAR, THEN STAY BEHIND.
done (not shown): as the step before.

## turn TURN WELL
text: TURN WELL
done (not shown): the name of the lesson.

## turn-1 the best turn
text: TURN AFTER THE ENEMY AT FULL POWER. PULL HARD, BUT KEEP YOUR SPEED.
done (not shown): so far round behind the enemy that it is ahead.

## turn-2 on your own
text: YOUR TURN, WITHOUT THE MARK. GET ROUND BEHIND THE ENEMY.
done (not shown): as the step before.

## break BREAK TURN
text: BREAK TURN
done (not shown): the name of the lesson.

## break-why
text: IT COMES TO SHOOT. A HARD TURN ACROSS ITS PATH MAKES IT MISS AND FLY PAST.
done (not shown): before the first repetition, while the flight stands.

## break-1 wait
keys: LOOK BACK WITH [C]. WAIT UNTIL IT IS AT 1,500 FT.
mouse: LOOK BACK WITH [C]. WAIT UNTIL IT IS AT 1,500 FT.
pad: LOOK BACK WITH [Y]. WAIT UNTIL IT IS AT 1,500 FT.
stick: LOOK BACK WITH [VIEW]. WAIT UNTIL IT IS AT 1,500 FT.
touch: LOOK BACK WITH [VIEW]. WAIT UNTIL IT IS AT 1,500 FT.
done (not shown): the enemy is nearer than 1,500 ft, or the player turns.

## break-2 toward it
text: NOW! TURN HARD {side}, TOWARD IT.
done (not shown): the enemy has flown past: the aircraft is more than 63° off its nose.

## break-3 back
text: IT FLIES PAST. TURN BACK {side}, TO BEHIND IT.
done (not shown): behind the enemy, before the nose and in range, for 1.5 s.

## break-behind
text: THE ENEMY IS AHEAD. NOW STAY BEHIND IT.
done (not shown): the second half of the step before.

## break-4 on your own
text: YOUR TURN, WITHOUT THE MARK. WAIT, BREAK, TURN BACK.
done (not shown): as the step before.

## break-harder
text: PULL HARDER: {g} OF {of} G.
done (not shown): the game puts numbers and sides in the place of the names in braces.

## broke-early
text: YOU BROKE AT {much}. WAIT UNTIL 1,500.
done (not shown): after a repetition or a mistake, as the four that follow.

## broke-wrong
text: YOU TURNED AWAY FROM IT. TURN TOWARD IT.

## broke-late
text: YOU BROKE AT {much}. BREAK FROM 1,500 TO 1,000.

## broke-gently
text: YOU PULLED {g} OF {of} G. PULL HARDER.

## broke-well
text: YOU BROKE AT {much} AND PULLED {g} OF {of} G.

## high-yo-yo HIGH YO-YO
text: HIGH YO-YO
done (not shown): the name of the lesson.

## high-yo-yo-1 up
text: TOO FAST TO TURN WITH THE ENEMY. PULL THE NOSE UP, HIGH OVER ITS TURN.
done (not shown): the height is won, or part of it and the closure is gone.

## high-yo-yo-2 down
text: ROLL TOWARD THE ENEMY. LET THE NOSE COME DOWN BEHIND IT.
done (not shown): behind the enemy, in range, as fast as it, for 2 s.

## high-yo-yo-2-then down there
text: LOW ENOUGH. NOW STAY BEHIND THE ENEMY.
done (not shown): as the step before. These words replace it when most of the height is gone.

## high-yo-yo-3 on your own
text: YOUR TURN, WITHOUT THE MARK. STAY BEHIND THE ENEMY.
done (not shown): as the step before, any way that works.

## low-yo-yo LOW YO-YO
text: LOW YO-YO
done (not shown): the name of the lesson.

## low-yo-yo-1 down
text: DIP A LITTLE, AT FULL POWER. THE SPEED CUTS THE CORNER.
done (not shown): as fast as the enemy, or 0.4 of the radius of its turn below it.

## low-yo-yo-2 inside
text: FAST ENOUGH. NO LOWER. TURN INSIDE THE ENEMY.
done (not shown): nearer than 0.7 times the distance at the start.

## low-yo-yo-3 up
text: NEAR ENOUGH. NOSE UP, TO BEHIND THE ENEMY.
done (not shown): behind the enemy, nearer than the radius of its turn.

## low-yo-yo-4 on your own
text: YOUR TURN, WITHOUT THE MARK. CATCH THE ENEMY.
done (not shown): as the step before.

## barrel-roll BARREL ROLL
text: BARREL ROLL
done (not shown): the name of the lesson.

## barrel-roll-1 up and over
text: THE ENEMY TURNS BACK. PULL UP, AND ROLL OVER ITS PATH.
done (not shown): the height is won, or part of it and the closure is gone.

## barrel-roll-2 down
text: COME DOWN ON THE OTHER SIDE, BEHIND THE ENEMY.
done (not shown): behind the enemy, in range, as fast as it, for 1.5 s.

## barrel-roll-2-then down there
text: LOW ENOUGH. NOW STAY BEHIND THE ENEMY.
done (not shown): as the step before. These words replace it when most of the height is gone.

## barrel-roll-3 on your own
text: YOUR TURN, WITHOUT THE MARK. DO NOT FLY PAST THE ENEMY.
done (not shown): as the step before.

## scissors SCISSORS
text: SCISSORS
done (not shown): the name of the lesson.

## scissors-1 turn back
text: LESS POWER. TURN BACK EACH TIME YOU CROSS. WHO IS SLOWER WINS.
done (not shown): the enemy is ahead.

## scissors-1-then slow
text: SLOW ENOUGH. TURN BACK EACH TIME YOU CROSS.
done (not shown): as the step before. These words replace it when the aircraft is slower than the enemy.

## scissors-2 behind it
text: THE ENEMY IS AHEAD. NOW STAY BEHIND IT.
done (not shown): behind the enemy, in range, as fast as it, for 1.5 s.

## scissors-3 on your own
text: YOUR TURN, WITHOUT THE MARK. GET BEHIND THE ENEMY.
done (not shown): as the step before.

## merge MERGE
text: MERGE
done (not shown): the name of the lesson.

## merge-1 lead turn
text: THE ENEMY COMES HEAD-ON. TURN TO ITS TAIL BEFORE YOU PASS IT.
done (not shown): the enemy is ahead.

## merge-1-then passed
text: YOU PASSED IT. KEEP THE TURN, TO ITS TAIL.
done (not shown): as the step before. These words replace it when the enemy has passed.

## merge-2 behind it
text: THE ENEMY IS AHEAD. NOW STAY BEHIND IT.
done (not shown): the enemy before the nose, in range, and the player behind it, for 1.5 s.

## merge-3 on your own
text: YOUR TURN, WITHOUT THE MARK. GET BEHIND THE ENEMY.
done (not shown): as the step before.

## fight FREE FIGHT
text: FREE FIGHT
done (not shown): the name of the lesson.

## fight-1 use it all
text: ONE FIGHT, NO MARK. SHOOT THE ENEMY DOWN.
done (not shown): the enemy is shot down.

## fight-done
text: TIME {time}. {hits} OF {rounds} ROUNDS HIT. {taken} HITS ON YOU.
done (not shown): the end of the free fight. The game puts numbers in the place of the names in braces.

## hint-stall
text: THE WING STALLS. PULL LESS.

## hint-close
text: TOO CLOSE. BREAK OFF OVER THE ENEMY.

## hint-fast
text: TOO FAST. LESS POWER, OR NOSE UP.

## hint-far
text: YOU FALL BEHIND. FULL POWER, NOSE DOWN A LITTLE.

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
text: YOU ARE HIT. TRY AGAIN.

## again-overshot
text: YOU FLEW PAST THE ENEMY. TRY AGAIN.

## again-crashed
text: CRASHED. TRY AGAIN.

## again-stalled
text: STALLED. TRY AGAIN.

## again-deep
text: FAR TOO LOW. TRY AGAIN.

## again-away
text: TOO FAR FROM THE ENEMY. TRY AGAIN.

## again-early
text: TOO EARLY. IT CAN FOLLOW YOU. TRY AGAIN.

## again-late
text: TOO LATE. IT HITS YOU FROM HERE. TRY AGAIN.

## again-wrong
text: WRONG WAY. TURN TOWARD THE ENEMY. TRY AGAIN.

## again-followed
text: IT FOLLOWED YOU. TURN HARDER. TRY AGAIN.

## again-lost
text: THE ENEMY IS GONE. AGAIN.

## coach-good
text: ALL THREE GOOD. HOLD THEM.
done (not shown): the height, the airspeed and the nose are in their ranges.

## coach-keep
text: IT COMES BACK. KEEP DOING THAT.
done (not shown): one is off, but the player does what brings it back.

## coach-throttle-back
text: {much} TOO FAST. THROTTLE BACK.

## coach-climb
text: {much} TOO FAST. NOSE UP.

## coach-full-throttle
text: {much} TOO SLOW. FULL THROTTLE.

## coach-ease-for-speed
text: {much} TOO SLOW. EASE THE TURN.

## coach-less-bank
text: {much} TOO LOW. LESS BANK.

## coach-nose-up
text: {much} TOO LOW. NOSE UP.

## coach-nose-down
text: {much} TOO HIGH. NOSE DOWN.

## coach-turn-harder
text: NOSE {much} TOO FAR BEHIND. TURN HARDER.

## coach-ease-the-turn
text: NOSE {much} TOO FAR AHEAD. EASE THE TURN.

## cost-none
text: NO MISTAKE COST YOU MUCH.
done (not shown): after a repetition. The others say which of the three cost the most.

## cost-high
text: ALTITUDE COST THE MOST: {much} TOO HIGH FOR {time} S.

## cost-low
text: ALTITUDE COST THE MOST: {much} TOO LOW FOR {time} S.

## cost-fast
text: AIRSPEED COST THE MOST: {much} TOO FAST FOR {time} S.

## cost-slow
text: AIRSPEED COST THE MOST: {much} TOO SLOW FOR {time} S.

## cost-ahead
text: AIM COST THE MOST: {much} TOO FAR AHEAD FOR {time} S.

## cost-behind
text: AIM COST THE MOST: {much} TOO FAR BEHIND FOR {time} S.

## good
text: GOOD.
done (not shown): one of the five times is done.

## end
text: LESSON DONE.
