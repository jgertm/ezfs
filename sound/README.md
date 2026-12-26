# Aircraft sound

The synthesizer makes the sound of an aircraft from its state. It plays no recordings.

| Term | Meaning |
|---|---|
| Cycle | Two turns of the crankshaft of a piston engine |
| Order | A tone at a whole number of times the cycle frequency |
| Clatter | The noise of the valves as they close |
| Third octave | A frequency band. Three bands double the frequency. |
| Chase | The position of the chase camera |
| Band | A narrow range of frequencies that is louder than the ranges beside it |
| Haze | The noise around a compressor tone |
| Buzz | Tones at the multiples of the speed of a fan, from the shocks at its blade tips |
| Lining | The material in a nacelle that absorbs sound |
| Roar | A band of jet engine noise that does not follow the engine speed |
| Hiss | The broadband noise of the blades of a rotor |
| Blow | The short increase of the hiss as a blade comes toward the listener |
| Slap | The sound of a blade that meets the vortex from the tip of a different blade |

## Start in a browser

A browser lets the page make sound only after a key, a click, or a tap. Chrome also accepts a button of a gamepad.
[sound.js](../web/sound.js) tries again until the sound runs.
Firefox does not accept a gamepad. The picture then shows `CLICK FOR SOUND` until a click or a key.

## Compare with recordings

Each aircraft has a comparison target. It uses idle and full power, and the chase and cockpit positions.
For a helicopter it uses idle, the hover, the cruise in the cockpit, and a flight past a camera on the ground.
The `recordings.toml` file of the aircraft gives the video and the times for each case.
The `videos` of the aircraft in its `BUILD.bazel` file list the same videos.
The build gets the sound of each video from YouTube one time. After that, the sound comes from the cache.

1. Run `bazelisk run --config=rbe //assets/aircraft/f4u:f4u_sound -- --out <dir>`.
2. Open `index.html` in the output directory.
3. Change the `[sound]` table in `flight.toml`.
4. Run the target again with a new output directory. Add `--before <dir>` with the first output directory.

A button on the page plays two sounds in turn, two seconds each. The page shows the name of the sound that you hear.

| Button | Loudness | Frequencies |
|---|---|---|
| Recording ⇄ This change | The same for both sounds | Below 10 kHz |
| main ⇄ This change | As in the simulator | All |

The page also shows these plots:

- A spectrogram of each clip, with the synthesizer directly below the recording
- A table of the bands, with the level and the cause of each band
- The third-octave spectra
- The sound level around the aircraft, for the propeller and the engine

The output directory also has a film, `by_turns.mp4`. It plays the recording and the synthesizer in turns of two seconds, equally loud.
A label shows REAL or GAME, and the case. Each case plays two times with the turns exchanged. You thus hear each moment from both.
A recording must be two seconds long or more.

The output directory also has the clips as WAV files, and the data of the page in `<id>.sound.json`.
A pull request compares this file with the file of `main`. See the [comparisons](../comparisons/README.md).

If a video is not available and the cache does not have it, the build fails. Use a different video.
YouTube can refuse a request without a signed-in user. If the cache loses a recording then, the build cannot get it again.

The `speed` of a recording is its propeller speed as heard, in rev/min. The comparison uses this speed.
In the simulator, the propeller speed can be different. Its pitch can thus be different from the comparison.

The `airspeed` of a recording is an airspeed in metres per second. The comparison at full power flies at this airspeed.
Without it, the comparison uses the speed of the best climb.

The `pass` of a recording is a table for a level flight over the camera: the speed, the height of the rotor hub, and the time in the clip.
A camera follows the level as the aircraft comes and goes. The film thus makes each second equally loud.

The `distance` of a recording is the distance to a distant aircraft, in metres. Air absorbs high frequencies.
The comparison applies the same absorption to the synthesizer. The simulator does not.

The `colour` of a recording is a list of resonances of the camera and its mount. Each one has a frequency in Hz, a gain in dB, and a Q.
The comparison applies them to the synthesizer. The simulator does not.
Use `colour` only for narrow resonances. Correct a broad difference in the `[sound]` table.
The `low_cut` of a recording is a frequency in Hz. Below it, the camera hears little.

The `angle` of a recording is the direction from the nose to the camera, in degrees. Without it, the comparison uses the chase camera.

The `ground` of a recording is the [reflection of the ground](src/ground.rs) at the camera. The reflection makes bands, which move with the aircraft.
It has the height of the `microphone` in metres, and the flow `resistivity` of the ground in Pa s/m².
A thin soft ground on a hard ground has the thickness `layer` in metres.
Its `source` is a list of the time in seconds, the distance in metres, and the height in metres.
The `air` between a distant aircraft and the camera has a `temperature` in °C. It absorbs the high frequencies.
Its `turbulence` makes the reflection less exact with distance and frequency. Its `flutter` is the variation of the level at 2 kHz, in dB.

A `[[recording.band]]` table gives the frequency, the width, the time, and the cause of a band.
The page compares the mean level in the band with the mean level in the two ranges beside it.
Put a band from the engine or the cockpit in the `[sound]` table. Put a band from the location in the recording.

A camera changes the level, the low frequencies, and the frequencies above approximately 10 kHz of a recording. Use a recording for the tones and the shape of the spectrum.
Use published levels for the loudness. Do not add a recording to the repository, because its author owns it.

## The rhythm of an idle

At idle, the cylinders of a piston engine differ, and each cycle repeats the same pattern. The phases of the orders make this rhythm.
An `[[sound.exhaust.piston.idle]]` table contains the pattern: first for the chase position, then for the cockpit.
One table without a second one is for both positions.

1. Build `//assets/aircraft/f4u:all` and `//assets/aircraft/f4u:f4u_recordings` with `--config=rbe`.
2. Run this command.

```sh
bazelisk run --config=rbe //sound:rhythm -- --flight bazel-bin/assets/aircraft/f4u/flight.json \
    --model bazel-bin/assets/aircraft/f4u/f4u.glb \
    --list assets/aircraft/f4u/recordings.toml \
    --recordings bazel-bin/assets/aircraft/f4u/f4u_recordings/*.audio
```

3. Check that the levels of the last round are less than 2 dB from the recording.
4. Copy the tables that it prints into `flight.toml`.
5. Listen to the comparison again.

The tool starts from the idle tables of the aircraft, or from `orders` if it has none.
The tool prints how much of the power is the same in every cycle. A low value shows an irregular engine or a bad recording.
A recording of a different aircraft of the same type has a different pattern.

## The ground observer

The ground observer stands still while the aircraft passes. The pitch thus decreases during the pass (the Doppler effect).
Each shot has a fixed gain. At the closest point of the pass, the aircraft is as loud as from a distance of two wingspans.
The gain is 3 dB lower than that, because the ground reflection adds power.
The sound becomes louder and then quieter through the shot. This gain is in addition to the level of the aircraft.

## The guns

Each shot of the simulation makes its own sound at its own time. The [sound of a round](../combat/src/heard.rs) gives the shots to the synthesizer.
A shot comes to the listener by different [ways](src/gunfire.rs), each with its own delay:

| Way | Heard |
|---|---|
| Report | The blast at the muzzle. It is loudest ahead of the gun. |
| Echo | The report from the ground, quieter and duller |
| Crack | The shock wave of a round that is faster than sound, only ahead of the gun |
| Crack from the ground | The same shock wave from the ground |
| Structure | The recoil and the bolt, only in the cockpit |

The calibre, the muzzle energy, the speed, and the rate of the gun set the levels, the lengths, and the times.
A round that bursts on a target has a sound of its own, from that place.

Between 40 m and 160 m, the sound changes from near to far. Four effects make the far sound:

| Effect | Result |
|---|---|
| Air | It absorbs high frequencies, as ISO 9613-1 gives. |
| Turbulence | It changes the level of each shot. The change increases with distance. |
| Position of each gun | The shots come at uneven times, and the cracks have different levels. |
| Scatter from the land | A roll follows each shot. It fills the time between the crack and the report, and continues after the last shot. |

At a time t after a shot from a distance R, the energy that remains in the roll is in proportion to 1/(R + ct)².
The roll of a far gun thus lasts longer. The A-10 recording gives the constant of this law.

1. Run `bazelisk run --config=rbe //sound:guns -- --out <dir>`.
2. Open `index.html` in the output directory.

The page plays the F4U's guns beside recordings of real guns. The [list of cases](guns.toml) gives the videos.
It shows a spectrogram, the level in time, and the third octaves of each sound.
The `camera` of a case applies the limit and the low frequencies of the camera to the synthesizer. The simulator does not.
The [A-10 recording](../third_party/gun_recordings/MODULE.bazel) is in the public domain.
No recording of a 20 mm M2 or Hispano gun was found from near its target. The cockpit and the chase position also have none.
Use `--before <dir>` with the output of a different run. The page then tells which cases have the same samples.

## The end of a flight

After a crash, the sounds decrease by 22 dB. The synthesizer then adds one low hit when the cause appears.
The hit is not a sound of the world. Its level is the same for each aircraft and view. The [flight session](../session/README.md#the-end-of-a-flight) gives the times.

## Another aircraft

[ears.rs](src/ears.rs) adds the sound of a second aircraft of the same type to that of the aircraft of the player.
In the cockpit, this sound comes through the canopy. Without a second aircraft, it has no cost.

## The ground reflection

Outside, the ground returns the sound of the aircraft a little later. The two sounds make bands, which move with the aircraft and the camera.

- The delay is that of the mirror image of the aircraft in the ground. It uses the terrain slope and the travel time of the sound.
- [`ground.rs`](src/ground.rs) gives the reflection for each frequency, from the flow resistivity of the ground. It names the sources.
- The surface is grass, a hard surface, or water. It comes from the terrain tiles, the runway in use, and the map tiles.
- The reflection becomes weaker with height. It ends at a delay of 0.34 s, which is a height of approximately 60 m above both.
- Turbulence makes the bands less exact with distance. One recording of a T-38 gives its strength.
- When the camera cuts, the old reflection fades into the new one in 20 ms.

`//sound:synth_test` compares the frequencies of the dips with the mirror image, and the delay with a search for the shortest path.
It also compares the levels above grass with ISO 9613-2. They agree within 7 dB in each octave.

To hear a low pass with and without the reflection, build the aircraft and run this command.

```sh
bazelisk run --config=rbe //sound:pass -- --flight bazel-bin/assets/aircraft/pc21/flight.json \
    --model bazel-bin/assets/aircraft/pc21/pc21.glb --speed 120 --out <dir>
```

The reflection has these limits:

- It has the direction of the direct sound. A propeller or a jet is louder in some directions.
- It comes from one point of the aircraft: the propeller, or the nozzles of the jets.
- Hills, buildings, and trees do not block a sound or reflect it.
- Snow, sand, and forest are the same as grass. Where the tiles have no ground cover, a paved area is also grass.
- It is for the aircraft. The shots of the guns have [their own echo](#the-guns). Hits and explosions have none.

## The rotors of a helicopter

[rotor.rs](src/rotor.rs) makes the sound of the main rotor and the tail rotor. The `rotors` list in the `[sound]` table has a record for each.

| Value | Effect |
|---|---|
| `unsteady` | How much the thrust of a blade changes in a turn |
| `slap` | The size of the slap |
| `noise` | The level of the hiss, in dB above the published method |
| `inside` | The part of the pressure that comes into the cabin through gaps |

The main rotor has a passing frequency of approximately 18 Hz, which small loudspeakers do not play.
The blows of the hiss carry its beat. They are strong beside the disc and absent below it.
The `structure_transfer` value gives the pressure of the rotor wake on the cabin. It is highest in the hover.

## The level in the game

Aircraft differ in loudness by approximately 25 dB. A quiet aircraft would be too weak at the volume for a loud one.
The `recording_level` of each aircraft in `flight.toml` thus increases its sound: first outside, then in the cockpit.
At full power, each aircraft is as loud as the F4U. The comparison does not include this level.
In slow cruise, the T-38A is approximately 22 dB quieter outside than the F4U. A jet with an afterburner has a larger range.

## Limits

The noise of a turbojet uses the same two methods as a turbine exhaust. The simulation supplies the state of the engine.
`//sound:synth_test` compares it with a J85 at 122 m ([NASA TP-3053](https://ntrs.nasa.gov/citations/19910010510), figure 21).
From 90 to 160 degrees from the intake, the levels agree within 2 dB. Nearer the intake, they are up to 6 dB low.
There, the measurements contain internal noise and shock noise, which the model omits.
The model also omits the crackle of an afterburner. The change of its direction with the speed of the jet is an estimate.
Behind an afterburner, the low frequencies are louder, and shocks add high frequencies. One recording of a T-38 gives this change.
The noise of a turbofan has three parts: the core, the jet of the core, and the cold jet around it.
The loss of core noise in the turbines comes from [NASA/TM-20220008026](https://ntrs.nasa.gov/citations/20220008026). Each jet mixes by itself, which is an estimate.
`//sound:synth_test` compares the 737-800 and the CRJ-700 with their certified noise. They agree within 4 dB.
The [fan](src/fan.rs) uses the method of [NASA TM X-71763](https://ntrs.nasa.gov/citations/19750017876) for its tones, its noise, and its buzz.
The buzz starts when the air at the blade tips is faster than sound. There is thus no buzz at idle or on the approach.
The method has no linings. Their loss comes from the certified noise and from recordings. One value applies to all frequencies.
The losses of the compressor sound and of the harmonics above the second are estimates. The number of compressor blades is also an estimate.
Two jets, one around the other, are 5 dB quieter than their sum. This value is an estimate.
The air absorbs the sound of the fan with distance, but not that of the jets.
Recordings of the 737-800 give the frequencies that its cockpit passes. The CRJ-700 uses the same values, because no clean recording of its cockpit was found.
At idle, the cabin air is as loud as the engines in the cockpit. Its level is an estimate.
The fan and the compressor have the position of the nozzle. The reverser does not change the direction of the fan noise.
At idle outside, the model is approximately 7 dB from the recordings. Real engines have more tones there.
The first two jets have their own tones. More jets make these tones louder. A jet without fuel is audible until it is below its idle speed.
Outside, the sound of a jet aircraft is 20 dB below the calculated level. An afterburner is otherwise louder than the output permits.
The compressor of a jet makes tones, their haze, and a hiss. The gearbox of each engine makes two tones, which change at the gear shift.
Recordings of the T-38 at idle give the levels and frequencies. The cause of the tone at 87 times the shaft speed is not known.
The T-38 has roars at 160 Hz and 1,800 Hz. Their cause is not known. Their level follows the core noise, which is an estimate.
In the simulator, the whine is loudest at half speed, because the recordings at full power have none. Its decrease is an estimate.

The synthesizer estimates piston and turbine exhaust levels. The turbine core spectrum has a fixed 400 Hz peak.
The jet model uses an estimated peak Strouhal number of 0.2.
The order levels of a piston engine come from recordings. They do not change with direction.
The F4U and the Bf 109 have a second set of levels, with phases, at idle. The other piston engines use one set at all powers.
The idle sets of the F4U come from two aircraft: one for the chase position and one for the cockpit.
The Bf 109 has only an idle set for the chase position. No recording of its cockpit was found.
The cockpit set also has a rumble, a different noise spectrum, and a weaker propeller. They come from a helmet camera.
The camera can have a part in this spectrum.
The change from the idle set to the full power set is an estimate. It ends at half of the rated torque.
The noise of a piston exhaust pulses with the orders at idle. The depth of the pulses is an estimate.
The unsteady thrust of a propeller at rest comes from recordings for the PC-21 and the F4U. Other aircraft use an estimate.
At idle, each pulse is longer and its noise is lower. These changes are estimates.
The strongest orders make the note of the engine. Two aircraft of one type can have different notes.
The orders of the F4U come from one aircraft in the cockpit and one aircraft in flight.
The tones stop at order 48. The variation of each order and of each cycle is an estimate.
The valve clatter of a piston engine uses an estimated ring of the engine structure. Its level comes from recordings.
The level decreases quickly below full speed. Recordings at idle do not have clear valve strikes.
The model does not include the supercharger, the propeller gears, or the other parts of the engine mechanism.

The source of the PC-21 shaft tone is not known. Its frequency is twice the gas generator speed.
The PC-21 idles at a higher propeller speed than the aircraft in the recordings.
Its exhaust noise is 10 dB below the published methods outside, because it hides the propeller at their level.
The whine is 30 dB weaker behind the engine. This value is an estimate.

The cabin uses fitted transfer functions. The F4U uses the canopy dimensions of the Cessna.
The tones that the slipstream causes in the cockpit use a fixed decrease with frequency.
The tones that turbulence causes on the ground use an estimated thrust variation.
The tones that the wing and the cowling cause in flight use an estimated thrust variation. One recording gives it.
The load of the blades at ground idle is an estimate.
The noise of a piston exhaust uses an estimated decrease above 4500 Hz.
The F4U cockpit has resonances from one recording. The camera can cause a part of them.
The [rain](src/model.rs) uses one measurement of heavy rain on glass. Its levels in other rain, on other skins, and in flight follow scale laws.
The model omits helmet attenuation, and the cabin resonances of the other propeller aircraft.

Blade forces use an estimated radial distribution.
The first tone is weak behind the propeller. Point forces can overestimate sound near the blade tips.

For the ground observer, the position of the aircraft includes the travel time of the sound. This is exact only for a straight flight at a constant speed.
A power change is heard immediately at all distances.
The model limits the flight speed to Mach 0.95. It does not include a sonic boom, or the silence ahead of a supersonic aircraft.

The [blast waves](src/blasts.rs) of guns and explosions have the shape and the scale law of published models.
Their levels are estimates, because the real pressure is much higher than a loudspeaker can give.
Above 20 Pa the level increases more slowly than the pressure.
The echo uses one flat surface below the listener. Its loss is an estimate near the gun, and that of grass far from it.
The scatter uses one constant for all land. Real hills give separate echoes, and water gives a shorter roll.
The turbulence is that of a day near the ground. A far gun has no wind or temperature layers, which can hide or amplify it.
The explosion of a target has no absorption and no roll.
The levels of the recoil and the bolt in the cockpit are estimates.
All guns of the aircraft have one position for the sound. Far from them, only the times and the levels include their places. The wind does not change the travel time.

For the aircraft, except for its fans, the model omits atmospheric absorption and the jet noise of a piston exhaust.
Compressor blade count, gas-generator speed, blade thickness, and canopy properties use estimates.
The vortex-noise method comes from helicopter rotors and has an accuracy of approximately 10 dB.
A helicopter has one main rotor and one tail rotor. The belts and the gearboxes have no tones of their own.
The size of the slap and the place where it occurs are estimates. The wake does not have the shape of its vortices.
