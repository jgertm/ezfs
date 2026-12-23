# Air Combat

Air Combat is the second game mode. The player shoots down floating targets with the guns of the aircraft.
The crate `combat` holds the rules, the targets, and the rounds in flight. It has no drawing, sound, or browser code.

| Term | Meaning |
|---|---|
| Target | A balloon or a zeppelin that floats at a fixed position |
| Round | One game, from its start to its result |
| Shell | One projectile from a gun |
| Tracer | A shell with a light that shows its path |
| Sight | The ring on the display that shows where the shells go |
| Radar | The small map of the targets around the aircraft |

## Rules

A round has eight balloons and two zeppelins. It ends when all of them are down.
An aircraft without guns cannot play. The menu then asks the player to select a different aircraft.

| Event | Points |
|---|---|
| A balloon goes down | 100 |
| A zeppelin goes down | 500 |
| All targets are down | 2000 at time zero. This bonus decreases evenly to zero at six minutes. |

A balloon takes 6 hits of a 20 mm shell. A zeppelin takes 70 hits.
A crash into the ground or into a target ends the round. The score then has no bonus.
The ammunition does not end.

## The field

`field` puts the targets near the selected runway, at any airport. The world seed and the runway give the positions.
A round at a runway thus always has the same targets, and a player can improve a time.
The aircraft starts in trimmed flight above the runway threshold. Two balloons and a zeppelin are ahead of it.
The middle of each target is 400 m to 900 m above the highest ground or water within 300 m.

## The guns

Each aircraft gives its guns in the `[armament]` table of its [flight model file](../assets/aircraft/README.md#guns).
Each shell has the speed of the aircraft, drag, gravity, wind, and dispersion ([armament.rs](../sim/src/armament.rs)).
A hit test uses the full path of a shell in each step.

The time of flight to 1000 yards is approximately 1.45 s in the model. TM 9-1901 (1944) gives approximately 1.66 s.
The model uses the drag that the Ballistic Research Laboratories published in 1950. The cause of the difference is not known.

## Controls and display

| Function | Keyboard | Mouse | Gamepad | Touch |
|---|---|---|---|---|
| Fire | Space | Left button | A | FIRE |
| Select the next target | Tab | | B | Tap the radar |
| Select a target | | | | Tap its box |
| Start a new round after the result | Enter | | View | Tap the result |

On the ground, Space and A apply the brakes.
Before the result, Enter and View do nothing. New round in the pause menu starts a new round at any time.
The sight shows where the shells go at the distance of the selected target. It includes drop, drag, wind, and the speed of the aircraft.
The sight is a small cross when the target is more than 1000 m away. It is gold when the shells will hit.
An arrow points to the selected target when the target is not in the picture.

## Limits

- The guns have no recoil. The mass of the guns and of the ammunition is not included.
- The shells have no spin, so they do not drift.
- The convergence distance, the tracer ratio, and the number of hits are estimates. The dispersion is that of a 0.50-inch gun.
- Wind does not move the targets. The targets do not shoot.
- The targets have no shadow. Fire and explosions do not light other objects.
- The light of tracers and fire is relative to the exposure. Clouds do not hide them.
- The sound levels of the guns and explosions are estimates ([sound](../sound/README.md#limits)).

## Pictures

The gallery scenes `combat-balloon`, `combat-zeppelin`, and `combat-guns` show the targets and the effects.
The address key `fight` gives a round after a number of seconds of fire. See [start.rs](../app/src/start.rs).
