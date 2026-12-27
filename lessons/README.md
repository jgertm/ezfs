# Fighter lessons

A fighter lesson teaches one manoeuvre against a computer enemy. The enemy makes the situation that the manoeuvre is for.
The crate `lessons` holds the lessons as data, the script of the enemy, and the checks that find what the player did. It has no drawing or browser code.
[lesson.rs](../app/src/lesson.rs) draws the panel and the lines, and starts a lesson from the menu or from the address.

| Term | Meaning |
|---|---|
| Lesson | One manoeuvre, flown five times, or one fight |
| Repetition | The manoeuvre once, from its start. The first three have the mark and the lines. The last two are free tries. |
| Step | One idea, with one or two sentences and one thing to do |
| Free try | A repetition without the mark and the lines |
| Mark | The gold diamond in the world, to which the player flies |
| Closure | How fast the range to the enemy decreases |
| Turn radius | The radius of the circle that the enemy flies |
| Overshoot | The player flies past the enemy, ahead of its wings, in range of the guns |
| Load factor | The lift divided by the weight, g |
| Gauge | A small scale in the panel, with the range in green |

## The lessons

| Lesson | Enemy | The player must | A mistake |
|---|---|---|---|
| Guns (`guns`) | Turns wide and level, then harder and to the other side | Come near, hold the sight on, and shoot it down | Overshoot |
| Pursuit (`pursuit`) | Turns hard and level. The player comes from behind, too fast. | Aim ahead of it to come nearer, then behind it to stay there for 6 s | Overshoot |
| Turn well (`turn`) | Turns on the other side of the circle | Pull hard at full power, without a stall, until the enemy stays before the nose for 1.5 s | Stall |
| Break turn (`break`) | Comes fast from behind, and shoots from 1,000 ft | Wait until it is at 1,500 ft, turn hard toward it until it flies past, then turn back and stay behind it for 1.5 s | A turn from more than 1,800 ft, no turn before 600 ft, a turn away from it, a turn that it can follow for 14 s, or two hits |
| High yo-yo (`high-yo-yo`) | Turns hard and level. The player comes from behind, much too fast. | Go up over the turn, then come down behind the enemy and stay there for 2 s | Overshoot |
| Low yo-yo (`low-yo-yo`) | Turns level, near its best. The player is far round behind it, and slow. | Make a short and shallow dive, stay inside its turn below it, then come up behind it, nearer than 0.85 of its turn radius | Overshoot |
| Barrel roll (`barrel-roll`) | Turns, then turns back after 1.5 s. The player is near and too fast. | Pull up and roll over its path, then come down behind it and stay there for 1.5 s | Overshoot |
| Scissors (`scissors`) | Beside the player. Weaves over one course, across the player's path. | Fly slower and turn back at each pass, until the enemy is ahead for 1.5 s | Far out ahead of the enemy |
| Merge (`merge`) | Comes head-on, a little to the side. After the pass, it turns to the player. | Turn before the pass, until the enemy is ahead for 1.5 s | The enemy points at the player from behind |
| Free fight (`fight`) | Fights by its own mind, with little skill | Shoot it down. One fight, without a mark. The panel then shows the time and the hits. | Shot down |

A crash and a stall of 4 s are mistakes in each lesson. After a mistake, the same repetition starts again in 1 s.
An enemy that is shot down ends the repetition.

The next repetition starts 1.3 s after the last one is done, at the same place. The panel shows the number of the repetition.
Each repetition changes the side of the turn, the distance, and the speed a little. The [noise](../noise/README.md) gives these changes for the place.
The words of a step show in the first repetition, in the first free try, and after a mistake. In the break turn, they show in each repetition with the mark.

The words of a step change when the player has done the first thing that they ask for: the pass in Merge, the low speed in Scissors, and the way down in High yo-yo and Barrel roll.

## Speeds and distances

No speed or distance is a number for an aircraft type. [limits.rs](src/limits.rs) finds these from the flight model at the height of the lesson:

- The stall speed.
- The corner speed, which gives the smallest turn at the load factor of a hard turn.
- The quickest turn that full power holds.
- The highest speed that the lesson uses.

The distances are parts of the turn radius or of the distance where the guns converge.
A lesson needs guns. The menu asks for a different aircraft if the selected aircraft has none.
A lesson starts over the selected runway. The ground within 5 km decides its height.

## The enemy

The enemy uses the same flight model and the same controls as in [Air Combat](../combat/README.md#the-enemies).
[script.rs](src/script.rs) tells it where to fly (`Role::Told`).
In the break turn, it aims ahead of the player, and pulls less than the player can. It is always faster than the player.
Thus it can follow a gentle turn, but flies past a player who turns hard. It then flies straight on and becomes slower.
It shoots also when Enemies shoot is off in the menu. In the other lessons, it waits in a wide and slow turn while the player is far behind.

## The mark

[guide.rs](src/guide.rs) puts the mark where the manoeuvre goes, for the speed and the position of the player at that moment.
When the mark is out of the picture or behind the text panel, the picture holds it at the edge. A pointer then shows the direction to it.
A test pilot flies each lesson to the mark, in the full flight model. The test thus shows that the mark is correct.

`bazelisk test //lessons:flown_test` flies each lesson at three places in each armed aircraft with four pilots.

| Pilot | Function | Must |
|---|---|---|
| Follows | Flies to the mark. Pulls less when the view becomes dark. | Complete all five repetitions without a mistake |
| Clumsy | Looks at the mark once each second, and pulls less | Complete all five repetitions, with one mistake at most |
| Pulls | Uses full power and pulls directly to the enemy. Shoots without lead. | Not complete a second repetition in 4 minutes |
| Brakes | The same, but as slow as the enemy | Not complete a second repetition in 4 minutes |

In Low yo-yo, Scissors, and Merge, the manoeuvre saves time. A bad pilot can complete them, but must take 1.3 times as long as Follows.
Other pilots replace the last two in some lessons. In Pursuit, only Pulls must fail, because a pilot who controls the speed can also succeed.

| Lesson | Pilot | Function |
|---|---|---|
| Turn well | Hauls | Holds the stick fully back. The wing stalls. |
| Turn well, break turn, merge | Gentle | Flies to the mark, but pulls 1.6 g at most |
| Break turn | Hasty, Tardy, Astray | Turns at once, turns at 770 ft, or turns away from the enemy |
| Break turn, scissors, free fight | Runs | Flies straight at full power |
| Merge | Late | Flies straight until the enemy has passed, then pulls to it |

The view of the two good pilots must not become [dark](../session/README.md#the-pilots-eyes).

## The break turn

[broke.rs](src/broke.rs) measures the break turn: the distance where it starts, its side, and its load factor. A turn of more than 1.5 g for 0.3 s starts it.
A red line goes from the enemy to the point where it must aim. The line becomes thick at 1,000 ft, where the enemy can shoot.

| Gauge | Range before 1,500 ft | Range after it |
|---|---|---|
| DISTANCE | From 1,000 to 1,500 ft. It stops at the distance where the turn starts. | The same |
| G | Less than 1.5 g | From 0.7 of the load factor that the wing gives at this speed, up to all of it |

After a repetition or a mistake, the panel shows the distance and the largest load factor, or what to do better.
`flown_test` flies pilots who turn too early, too late, too gently, and to the wrong side. The panel must name each mistake.

## The coach

The coach ([coach.rs](src/coach.rs)) compares the player with three ranges. `Lesson::coached` starts it for a lesson. Pursuit, the two yo-yos, and the barrel roll have it.

| Gauge | Value | Middle of the range | Width |
|---|---|---|---|
| ALTITUDE | The height above the enemy | The height of the mark | 0.06 of the sum of turn radius and distance. Too much speed permits more height, and too little speed permits less. |
| AIRSPEED | The indicated airspeed | The speed at the mark | 0.1 of the speed of the enemy. Far away, the player can be faster by the speed that a closed throttle still removes. |
| AIM | The angle from the enemy to the nose. It is more than zero ahead of the enemy in its turn. | The direction to the mark | 13° and more when the enemy is near |

In the dive of the low yo-yo, the ranges are different:

- ALTITUDE: from 0.07 to 0.55 of the turn radius below the enemy.
- AIRSPEED: from 0.85 to 1.2 of the speed of the enemy.
- AIM: also behind the enemy, by 29°, or by 52° for a player who is slower than the enemy.

In the high yo-yo and the barrel roll, they are also different:

- On the way up, ALTITUDE is good from a quarter of the height of the mark. AIM is wider by 57° to each side.
- On the way down, ALTITUDE is also good at the height of the enemy. Near the enemy, AIM is also good behind it, by 29° more.

The ranges thus change with the distance, the speed of the enemy, and its turn.
The mark goes ahead of the enemy or behind it, as in the pursuit curves of the source. The good pilots of the test set the widths.

The panel shows one sentence for the value that is the farthest out of its range. The sentence gives the correction and the quantity.

The panel says that all three are good only while each one is in its range. If a value is out by too little to matter, the panel shows the words of the step.

1. The coach ignores a value that returns to its range in 4 s.
2. It ignores a value that the player already corrects. An example is a closed throttle at too much speed.
3. It gives too much speed before too small a turn, because a fast aircraft turns wide.
4. If the player is too fast and too low, it says to raise the nose. If the player is too slow and too high, it says to lower it.
5. It keeps a sentence for 2.5 s at minimum. A different value replaces it only if that value is 1.4 times as important.

In a lesson with the coach, a try ends when it is lost. The player is then more than 1.2 turn radii below the enemy, or 1.9 times as far from it as at the start.

After a repetition, the panel shows the value that cost the most, with its mean error and its time.
In a free try, the gauges continue. The coach then uses the marks of the guided steps, one after the other.

`flown_test` also flies pilots with one fault: too fast, too high, too low, too far ahead, or too gentle. The coach must name that fault.
It must correct a good pilot for less than 0.3 of the time.
In Low yo-yo, one pilot dives too deep with a throttle of 0.85. The coach must say so in 4 s. The same pilot must complete the lesson if it obeys the coach 1.5 s late. This is also true in High yo-yo.

## Change the words

[lessons.md](src/lessons.md) holds each string. Its format is at its top.
`//app:tutorial_words_test` checks that each sentence has at most two lines on each screen.

## Limits

- The barrel roll starts near the enemy and takes 6 to 15 s. A player who dives first cannot always correct it, also with the words of the coach.
- In the high yo-yo, a pilot who closes the throttle early and adds power at the correct time can also stay behind the enemy. This pilot has less speed and height after it. The free try accepts this.
- In the flight model, a turn at the stall limit is almost as quick as the best turn, if the wing does not stall. The Corsair turns at 0.251 rad/s and 0.255 rad/s.
  Thus Turn well teaches full power and a pull without a stall, not a best speed.
- The climb of the low yo-yo must wait until the enemy is near. A player who climbs as soon as the speed is sufficient loses the speed again, and does not come nearer.
- The low yo-yo saves time only if the player starts slower than the enemy. At the same speed, a level turn to the enemy is as quick. The lesson thus starts slow.
- The enemy in Scissors flies straight when the player is behind it. An enemy that continued to weave would be harder to hold.
- The lessons do not use the wind. The air is calm, at noon.

## Source

The manoeuvres follow the public flight training instruction CNATRA P-821 (T-2C), chapters 9 and 10: [guns envelope](https://navyflightmanuals.tpub.com/P-821/), pursuit curves (figures 9-10 to 9-13), turn rate (figure 9-8), and high yo-yo (page 10-32).
The break turn follows section 1014, Flight Path Overshoot. It gives the distance of 1,500 ft, and the turn back after the attacker flies past.
The low yo-yo and the barrel roll follow page 10-33 (figure 10-16 and displacement rolls). The scissors and the early turn at the merge follow page 10-36.
