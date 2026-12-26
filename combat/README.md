# Air Combat

Air Combat is the second game mode. The player shoots down balloons, zeppelins, and enemy aircraft with the guns of the aircraft.
The crate `combat` holds the rules, the targets, the enemy pilots, and the rounds in flight. It also gives the shots and the hits to the synthesizer. It has no drawing or browser code.

| Term | Meaning |
|---|---|
| Target | A balloon or a zeppelin that floats at a fixed position, or an enemy |
| Enemy | An aircraft of the same type as the player's, with a pilot of its own |
| Skill | A number from 0 for a beginner to 1 for an ace |
| Wave | Enemies that come together |
| Gate | A position 7 km from the middle of the field, where a wave starts |
| Round | One game, from its start to its result |
| Shell | One projectile from a gun |
| Tracer | A shell with a light that shows its path |
| Sight | The ring on the display that shows where the shells go |
| Radar | The small map of the targets around the aircraft |
| Locked view | The cockpit view that keeps the selected target in the middle |

## Rules

A round has eight balloons, two zeppelins, and five waves of enemies. It ends when all of them are down.
The next wave comes 3 s after the last enemy of a wave goes down. The player's aircraft then has full tanks, and all of its damage starts to heal.

| Wave | Enemies | Skill | Enemies that attack at the same time |
|---|---|---|---|
| 1 | 2 | 0 to 0.3 | 1 |
| 2 | 2 | 0.2 to 0.4 | 1 |
| 3 | 2 | 0.35 to 0.5 | 1 |
| 4 | 3 | 0.5 to 0.6 | 2 |
| 5 | 3 | 0.6 to 0.7 | 2 |

An aircraft without guns cannot play. The menu then asks the player to select a different aircraft.

| Event | Points |
|---|---|
| A balloon goes down | 100 |
| A zeppelin goes down | 500 |
| An enemy goes down | 1000 |
| All targets are down | 5000 at time zero. This bonus decreases evenly to zero at 20 minutes. |

A balloon takes 6 hits of a 20 mm shell. A zeppelin takes 70 hits.
An enemy takes 3 hits, or fewer if it loses a part that it needs. The aircraft of the player takes 10 hits.
Hits take no more than a quarter of the player's health at once, and then a fifth in each second. The first burst is thus a warning.
Each hit on an aircraft wears the part that it meets, and the aircraft then flies as its [damage](../sim/src/damage.rs) lets it.
A hit near a tank or on an engine can start a fire.
A hit of a 0.50-inch bullet counts as 0.35 of a 20 mm shell. This is the ratio of the muzzle energies.
A hit of a 7.62 mm bullet counts as 0.16. This is twice the ratio, because the pod has only one gun.
A crash into the ground or into a target ends the round. The score then has no bonus.
The ammunition does not end.

A target that goes down less than 30 s after the one before it counts for more: two times its points, then three, to five times.

## Damage and healing

[health.rs](src/health.rs) keeps the damage of the enemies' rounds apart from the damage that the pilot causes.

| After the last hit | The aircraft |
|---|---|
| 0 s to 7 s | Stays as it is. A fire burns on. |
| 7 s | The fires go out in less than 3 s. Each part starts to heal. |
| 25 s | Is whole |

A new hit stops the healing, and the 7 s start again.
A part that came off grows back from its inner end in 4 s. Its forces and its mass increase evenly from zero.
Rounds can take off a wing tip, a control surface, a flap, or a gear leg. They wear all other parts only in part.
The aircraft is lost when the hits, less what has healed, reach the limit. Only fire in a short time does this.
Damage from an overload or a collision does not heal before the next wave. Damage does not heal in free flight.

## The field

`field` puts the targets near the selected runway, at any airport. The world seed and the runway give the positions.
A round at a runway thus always has the same targets, and a player can improve a time.
The aircraft starts in trimmed flight above the runway threshold. Two balloons and a zeppelin are ahead of it.
The first wave patrols beyond the zeppelin. Each later wave starts at the nearest gate that is 5 km or more from the player.
The middle of each target is 400 m to 900 m above the highest ground or water within 300 m.

## The enemies

[enemy.rs](src/enemy.rs) is the pilot. The aircraft of the enemy flies by the same flight model as that of the player.
The pilot has only the stick, the pedals, the trim, the throttle, and the airbrake. It decides 10 times per second, and moves the controls 50 times per second.

| State | The enemy |
|---|---|
| Patrol | Comes to a player who is more than 3 km away, and then flies a circle at a constant height |
| Attack | Turns to the player, gets behind, and shoots in bursts from 350 m to 650 m or more |
| Evade | Turns hard across the line to a player that aims at it from behind |

The other enemies of a wave stay on patrol.
An enemy does not see through the ground, a cloud, the marine layer, a building, hard rain, or thick haze ([look.rs](src/look.rs)). It then does not shoot.
At night an enemy sees a dark aircraft from approximately 400 m, and from 2 km below a full moon.
It sees the lights and the fire of the guns from as far away as by day. A round thus starts with the lights off.
It also does not see a player who is more than 1500 m behind its wings. A beginner sees 600 m behind.
It then follows for 1 s to 8 s to where the player should be, and then goes back to its patrol.
An enemy turns away from a player who comes head-on 3 s before they meet. It goes on with a turn that it is in, or turns right. A beginner turns away sooner, and then shows its tail.
A beginner also notices an attack late, and turns less hard in a jet.
A hard turn makes an enemy tired: a beginner after 12 s, an ace after 36 s. It then rests for 7 s, and turns at 1.6 g or less. It turns harder if the ground is in its way.
A player who holds on in a turn thus gets a shot. The aircraft of the enemy does not change.
An enemy that stays behind the player for 7 s is settled. It then turns as hard as an ace, aims better, and shoots long bursts with short pauses.
An enemy with a skill below 0.5 settles only in part. A beginner does not settle.
A player who turns away from its guns shakes it off in 1 s.
An enemy keeps 200 m above the ground ahead of it. This has priority over all other functions.
It uses no more than 92 % of the load and the speed that its airframe permits.

The pilot aims with the calculation of the sight of the player, and with an error that changes with time.
The skill sets the error, the time to react, the hardest turn, the range, and the length of a burst.
A burst starts when the aim is good. The enemy then looks for 2 s to 10 s before the next one.
An enemy with weaker guns than the six of the Corsair shoots longer bursts, up to twice as long.
It opens fire from farther away when the two aircraft come together fast.

A wreck falls by the same flight model, slides, and lies on the ground. The wreck of an enemy is visible to 3 km.

The menu row Enemies shoot stops the fire of the enemies. They then fly as before.

The player hears the engine of the nearest enemy from 1200 m. The level and the Doppler shift are those of the [sound model](../sound/README.md).

## The guns

An aircraft can have more than one [armament](../assets/aircraft/README.md#armaments). The player selects one in the Aircraft menu.
A change during a round keeps the round. Shells in flight stay the shells that the old guns fired.

Nothing synchronises the guns with each other. The guns of the Bf 109 have two kinds of rounds and one trigger. Each gun has its own rate between the published limits, and small changes between its shots.
The guns thus start almost together, and then go in and out of step. The world seed gives the rates and the changes.

| Armament | Rate of each gun | Source |
|---|---|---|
| F4U-1: six 0.50-inch AN/M2 machine guns | 750 to 850 rounds per minute | Aircrewman's Gunnery Manual, U.S. Navy, 1944 |
| F4U-1: four 20 mm AN-M2 cannon | 600 to 700 rounds per minute | TM 9-227, 1943 |
| Bf 109 E-3: two 20 mm MG FF | 520 to 540 rounds per minute | Wikipedia, MG FF cannon |
| Bf 109 E-3: two 7.92 mm MG 17 through the propeller | 970 to 1015 rounds per minute | U.S. Army, Catalogue of Enemy Ordnance Materiel, 1945: 1000 |
| T-38A: a 7.62 mm minigun in a pod | 3920 to 4080 rounds per minute | U.S. Army FM 1-40, 1973 |

Each shell has the speed of the aircraft, drag, gravity, wind, and dispersion ([armament.rs](../sim/src/armament.rs)).
A hit test uses the full path of a shell in each step.

The times of flight of the 0.50-inch bullet agree with the table in AAF Manual 200-1 to 10 ms, to a range of 3000 ft.
The times of flight of the 7.62 mm bullet agree with the table in FT 7.62-A-2 to 5 %, to a range of 1000 m.
The time of flight of the 20 mm shell to 1000 yards is approximately 1.45 s in the model. TM 9-1901 (1944) gives approximately 1.66 s.
The model uses the drag that the Ballistic Research Laboratories published in 1950. The cause of the difference is not known.

## Controls and display

| Function | Keyboard | Mouse | Gamepad | Touch |
|---|---|---|---|---|
| Fire | Space | Left button | A | FIRE |
| Select the next target | Tab | | B | Tap the radar |
| Select a target | | | | Tap its box |
| Select the locked view: the next camera after the cockpit | C | | Y | VIEW |
| Start a new round after the result | Enter | | View | Tap the result |

On the ground, Space and A apply the brakes.
Before the result, Enter and View do nothing. New round in the pause menu starts a new round at any time.
The sight shows where the shells go at the distance of the selected target. It includes drop, drag, wind, and the speed of the aircraft. For an enemy, it also includes the movement of the target.
The sight is a small cross when the target is out of range, which is 914 m for the machine guns, 1000 m for the cannon, and 600 m for the Bf 109. It is gold when the shells will hit.
An arrow points to the selected target when the target is not in the picture.
The name and the distance of the target are beside the arrow.
The next target is the target nearest to the centre of the view. If you select again in less than 3 s, the selection moves outwards from there.
The radar shows an enemy as a dart. The line in front of the dart points in its direction of flight.
A blue enemy is more than 300 ft higher than the aircraft. An orange enemy is more than 300 ft lower. A white enemy is near the same height.
Chevrons above or below the dart show the same. Two chevrons show a difference of more than 2000 ft.
The HEALTH bar is empty when the aircraft is lost. It is red at each hit and when little is left. It is gold while the aircraft heals.
The edges of the picture turn red at each hit on the aircraft.
An enemy leaves thin smoke, then thick smoke, and then flames as it takes hits. The player hears each hit on a target.

## The locked view

The pinky button of a VKB STECS throttle turns the view on from each camera, and turns it off. The head then turns ahead.
The head of the pilot turns to the selected target and stays on it ([head.rs](../session/src/head.rs)).

- The head turns 150° to each side, up to straight overhead, and 15° to 40° down.
- At a limit, the head waits at the edge. When the target comes in on the other side, the head turns there past the nose.
- The head looks ahead when there is no target, or when the target is 2.5 s below the limit.
- The mouse, the right stick, or a finger moves the view aside. The view goes back to the target when the player releases it.
- In this view, the next target goes through all targets before one comes again.

A small attitude indicator shows when the view is more than 35° from the nose. The arrow on its edge points to the nose.
The speed is on its left and the altitude is on its right.

## Limits

- The Talon turns in a wide circle and has one gun. An enemy thus takes one to three minutes.
- The guns have no recoil. The mass of the ammunition does not decrease.
- The shells have no spin, so they do not drift.
- The convergence distance, the tracer ratio, the change of rate between shots, and the number of hits are estimates.
- The cannon use the dispersion of a 0.50-inch gun.
- Wind does not move the balloons and the zeppelins. They do not shoot.
- An enemy sees through a building that is more than 600 m from the player, through trees, and through what is thinner than 1 m.
- The light of a town does not help an enemy to see at night. A cloud above does not make the night darker.
- The enemies in the Talon seldom hit a player who turns hard.
- An enemy meets the turbulence, the thermals, and the rain that are about the player, not those about itself.
- A hard turn does not decrease the [sight](../session/README.md#the-pilots-eyes) of an enemy pilot.
- An enemy does not land, and it always has the aircraft and the armament of the player.
- Only one enemy engine makes a sound at a time. All enemy guns sound from the enemy that fired last.
- The propeller of an enemy is a disc. A part that breaks off an enemy disappears.
- The error of the aim, the time to react, and the skill of an enemy are estimates.
- The targets and the enemies have no shadow. Fire and explosions do not light other objects.
- The light of tracers and fire is relative to the exposure. Clouds do not hide them.
- The sound levels of the guns and explosions are estimates ([sound](../sound/README.md#limits)).

## Pictures

The gallery scenes `combat-balloon`, `combat-zeppelin`, and `combat-guns` show the targets and the effects.
The address key `fight` gives a round after a number of seconds of fire. See [start.rs](../app/src/start.rs).
