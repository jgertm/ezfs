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

## break-1 toward it
text: AN ENEMY COMES FAST FROM BEHIND. TURN HARD TOWARD IT, NOW.
done (not shown): the enemy no longer points at the aircraft, for 1.5 s.

## break-2 on your own
text: YOUR TURN, WITHOUT THE MARK. DO NOT GET HIT.
done (not shown): as the step before.

## high-yo-yo HIGH YO-YO
text: HIGH YO-YO
done (not shown): the name of the lesson.

## high-yo-yo-1 up
text: TOO FAST TO TURN WITH THE ENEMY. PULL THE NOSE UP, HIGH OVER ITS TURN.
done (not shown): the height is won, or part of it and the closure is gone.

## high-yo-yo-2 down
text: ROLL TOWARD THE ENEMY. LET THE NOSE COME DOWN BEHIND IT.
done (not shown): behind the enemy, in range, as fast as it, for 2 s.

## high-yo-yo-3 on your own
text: YOUR TURN, WITHOUT THE MARK. STAY BEHIND THE ENEMY.
done (not shown): as the step before, any way that works.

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

## again-hit
text: YOU ARE HIT. TRY AGAIN.

## again-overshot
text: YOU FLEW PAST THE ENEMY. TRY AGAIN.

## again-crashed
text: CRASHED. TRY AGAIN.

## again-stalled
text: STALLED. TRY AGAIN.

## again-lost
text: THE ENEMY IS GONE. AGAIN.

## good
text: GOOD.
done (not shown): one of the five times is done.

## end
text: LESSON DONE.
