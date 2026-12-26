# Fighter lessons

A fighter lesson teaches one manoeuvre against a computer enemy. The enemy makes the situation that the manoeuvre is for.
The crate `lessons` holds the lessons as data, the script of the enemy, and the checks that find what the player did. It has no drawing or browser code.
[lesson.rs](../app/src/lesson.rs) draws the panel and the lines, and starts a lesson from the menu or from the address.

| Term | Meaning |
|---|---|
| Lesson | One manoeuvre, flown five times |
| Repetition | The manoeuvre once, from its start. The first three have the mark and the lines. The last two are free tries. |
| Step | One idea, with one or two sentences and one thing to do |
| Free try | A repetition without the mark and the lines |
| Mark | The gold diamond in the world, to which the player flies |
| Closure | How fast the range to the enemy decreases |
| Turn radius | The radius of the circle that the enemy flies |
| Overshoot | The player flies past the enemy, ahead of its wings, in range of the guns |
| Load factor | The lift divided by the weight, g |

## The lessons

| Lesson | Enemy | The player must | A mistake |
|---|---|---|---|
| Guns (`guns`) | Turns wide and level, then harder and to the other side | Come near, hold the sight on, and shoot it down | Overshoot |
| High yo-yo (`high-yo-yo`) | Turns hard and level. The player comes from behind, much too fast. | Go up over the turn, then come down behind the enemy and stay there for 2 s | Overshoot |

A crash and a stall of 4 s are mistakes in each lesson. After a mistake, the same repetition starts again in 1 s.
An enemy that is shot down ends the repetition.

The next repetition starts 1.3 s after the last one is done, at the same place. The panel shows the number of the repetition.
Each repetition changes the side of the turn, the distance, and the speed a little. The [noise](../noise/README.md) gives these changes for the place.
The words of a step show in the first repetition, in the first free try, and after a mistake.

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
[script.rs](src/script.rs) tells it where to fly (`Role::Told`). It waits in a wide and slow turn while the player is far behind.

## The mark

[guide.rs](src/guide.rs) puts the mark where the manoeuvre goes, for the speed and the position of the player at that moment.
When the mark is out of the picture or behind the text panel, the picture holds it at the edge. A pointer then shows the direction to it.
A test pilot flies each lesson to the mark, in the full flight model. The test thus shows that the mark is correct.

`bazelisk test //lessons:flown_test` flies each lesson at three places in each armed aircraft with four pilots.

| Pilot | Function | Must |
|---|---|---|
| Follows | Flies to the mark | Complete all five repetitions without a mistake |
| Clumsy | Looks at the mark once each second, and pulls less | Complete all five repetitions, with one mistake at most |
| Pulls | Uses full power and pulls directly to the enemy. Shoots without lead. | Not complete a second repetition in 4 minutes |
| Brakes | The same, but as slow as the enemy | Not complete a second repetition in 4 minutes |

## Change the words

[lessons.md](src/lessons.md) holds each string. Its format is at its top.
`//app:tutorial_words_test` checks that each sentence has at most two lines on each screen.

## Limits

- In the high yo-yo, a pilot who closes the throttle early and adds power at the correct time can also stay behind the enemy. This pilot has less speed and height after it. The free try accepts this.
- The lessons do not use the wind. The air is calm, at noon.

## Source

The manoeuvres follow the public flight training instruction CNATRA P-821 (T-2C), chapters 9 and 10: [guns envelope](https://navyflightmanuals.tpub.com/P-821/), pursuit curves, and high yo-yo (page 10-32).
