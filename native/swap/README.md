# Swap

A player flies the native program. A swap starts a newer version of the program, and the same flight goes on in it.
The player presses nothing. The place, the speed, the aircraft, the camera, the weather, the trims, and the menu stay.
A lesson, the tutorial, and a round of Air Combat go on with their step and their score.

## Terms

| Term | Meaning |
|---|---|
| Old program | The program that flies when the swap starts. |
| New program | The program that takes the flight over. |
| Handover | The flight as JSON, with all that the new program needs. `app/src/native/handover.rs` gives its fields. |
| Gap | The time from the last frame that moves in the old program to the first picture of the new program. |

## Swap on a Steam Deck

1. Run `bazelisk run //deck:swap -- deck@steamdeck.local` to fly the published version.
2. Run `bazelisk run -c opt --config=rbe //deck:swap_checkout -- deck@steamdeck.local` to fly the version of this checkout.
3. Read the answer of the program. The last line is `swapped in <gap>`, or `failed` and the reason.

The Deck downloads and unpacks the version at the lowest priority for the processor and the disk. `--rate` limits the download to 8 MB/s.
The command installs a published version for the subsequent starts also. A version of a checkout flies only until the program ends.
If no program runs, the command asks for no swap.
The Deck keeps the installed version and each version that runs. It stores the files that they share one time. The command removes the other versions.
A version that has no swap cannot be asked. Start a version with a swap one time first.

## Steps

1. The command writes the path of the new program to the socket `swap.sock` in the data directory of the old program.
2. The old program starts the new program with `--take-over`. The two programs speak through the standard input and output of the new program.
3. The new program loads the same place at the lowest priority, with no window and no sound. The old program tells it each second where the flight is.
4. The old program shows `NEW VERSION`. It waits until the flight is quiet for one second, 60 s at most.
5. The old program holds the flight and sends the last handover.
6. The new program takes back the usual priority, opens its window, and says when the window has a picture.
7. The old program closes its window, completes its session record, and ends.
8. The new program holds the flight for 1.5 s more. The flight then goes on.

A flight is quiet in the pause menu, during the words of a lesson, and when it stands on the ground.
In the air, it is quiet above 100 m if the guns do not fire, the aircraft does not turn fast, and the ground is more than 20 s away.
`Sim::quiet` gives the limits.

The new program is a child of the old one. Steam thus sees one game until the last program ends.

A button, a switch, or a trigger that the player holds at the takeover does nothing until the player lets go and presses it again.
A button that the player presses while the flight stands does nothing either. The guns do not fire, and the gear stays. Only the pause button works at any time.
If the player moves the gear lever in that time, the gear follows at the next movement of the lever.

The new program does not know how the throttle lever moved during the gap.
The throttle thus runs to a lever that moved, at the rate that it uses for a lever that takes it (`input/src/lever.rs`).

## Failures

The old program keeps the flight until the new program has a picture.
If the new program ends, writes no sense, does not load in 180 s, or does not draw in 10 s, the old program stops it and flies on.
If the player takes another aircraft or changes a setting during the load, the old program starts the new program again, 4 times at most.

A field that is missing in the handover takes its default. A field that the new program does not know has no effect.
If the new program cannot read the flight, it starts a plain flight at the same place and says `NEW FLIGHT`.
Raise `FORMAT` in `session/src/snapshot.rs` when the meaning of a stored value changes. The new program then does not read the old flight as its own.

## Access

Only the user of the old program can open the socket: its mode is 600. The program opens no network port.
The web page has no swap. A program that nobody asks starts nothing, downloads nothing, and shows nothing.

## Session record

The new program starts a session record after the old program has completed its own. The `follows` field of the header names the session before.

## Limits

- Only Linux has a swap.
- These cases have no test: a start by Steam, the Steam overlay, Exit in the Steam menu, and a real controller.
- A test on a Deck used a program in place of `reaper`, the parent that Steam gives to each game.
- While the new program loads, some frames of the old one take longer. Over San Francisco on a Deck, 30 to 60 frames of about 500 were late.
- The two programs are in memory together during the load.
- Sounds, smoke, broken parts on the ground, and rounds that have hit start afresh.
- A program with `--stop-after` or `--replay` cannot be asked.

## Tests

| Test | What it checks |
|---|---|
| `//native/swap:swap_test` | Real processes swap a flight two times. Broken programs leave the flight with the old program. |
| `//app:headless_handover_test` | A flight, a round, and a lesson are the same in both programs one or two seconds after the handover. |
| `//deck:install_test` | The command installs a version, keeps the files of a version that runs, and asks the program. |
