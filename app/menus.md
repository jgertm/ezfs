# Menus

The pause menu and the Aircraft Actions list use the same rules on every device.
The code is in [pause.rs](src/pause.rs), [editors.rs](src/editors.rs), and the [user interface frame](../render/src/ui.rs).

For the words on the screen, see the [player words](player-words.md).

## Text and panels

All menu text uses Departure Mono at one size: 11 CSS px, with an 8 px cap height.
The text size is a whole number of device pixels (`pause::text_size`).
The instrument readouts are two times this size.

A light scrim covers the paused picture. Text is always on a panel.
On a desktop, a bar at the top shows PAUSED, the path to the screen, the number of staged screens, and the flight time in UTC.
The menu panel is 440 font pixels wide and ends after its last row.
Keycaps at the bottom show the keys or the gamepad buttons in use.
With touch controls, the panel is the column between the controls, at most 480 CSS px wide.

## Rows

A row shows its value at the right and the unit after the value.
An amber value and an amber mark show a staged change. Resume applies staged changes.
An amber value without a mark shows a value outside a limit.
An on-off value shows as an ON | OFF switch (`Frame::switch`).
A loading station with a limit has a meter under the row. The meter is amber above the limit.
When a label and its value do not fit on one line, the value goes on a second line.
A label wraps onto the lines that the row has space for (`pause::row_lines`). A longer label continues in more rows.

There is no Back row. Esc, gamepad B, the touch BACK control, and the path in the top bar go back one screen.
A row that opens a screen tells tests which screen it opens (`data-pause`, `actions[].screen`).

## Paused

Paused has a Mode row: Free flight or Air Combat. In Air Combat, it also has New round, below Resume, and Enemy fire.
The Mode row asks for a different aircraft if the selected aircraft has no guns.
Fighter lessons opens the list of the [lessons](../lessons/README.md). A lesson that is complete has the word DONE. The list has End lesson while a lesson runs.
At the end of a lesson, the list opens at the next lesson.
Paused has four groups: Resume; the five settings screens, each with its value; the two restarts of Free flight; and Controls, Sound, Damage, Full screen, About, and Credits.
Exit is the last row. It ends the native program, or closes a page that has a window of its own, such as the Deck bundle.
A page in a browser tab has no Exit row, because it cannot close the tab.
When a change is staged, Resume shows as Apply changes and resume. Discard changes shows the number of staged screens.
A restart applies staged changes, restarts the flight, and resumes.
About shows the short commit identifier of the build (`//web:commit`). A site without a commit, such as `//server:packed`, shows no identifier.
Full screen shows only when the page can go full screen and is not full screen.

## The tutorial's prompt

The prompt is a small TUTORIAL chip at the top of the picture ([tutorial.rs](src/tutorial.rs)).
It shows on each visit until the player completes the last step of the tutorial, also while the player flies.
A click or a tap on it starts the tutorial. The keycap in it names the control that opens Paused, which has a TUTORIAL row.
It does not show with a menu, a tutorial, a lesson, Air Combat, or a recorded flight, or if the aircraft is not the 172.
SKIP and END TUTORIAL do not complete the tutorial. The last step ends when the aircraft stops on the runway at San Carlos.
The game keeps nothing before that. The address keeps the step, so a reload continues there. The TUTORIAL row in Paused starts any step.
The browser keeps the completion in its local storage. The native program keeps it with the gamepad settings.
An address with a date or a time shows no prompt.

## Controls

Controls opens Gamepad and Keys.

## Map

Paused shows a [moving map](../chart/README.md) to the right of the menu panel (`pause::map_place`).
The map shows only when it has a minimum of 160 font pixels in width and height.
With touch controls, the map shows only in landscape orientation. It is not on a phone in portrait orientation.
With touch controls in landscape, the panel and the map are one group in the middle of the screen. The map is from 3:4 to 4:3.
If the screen is too narrow for that group, the map is in the panel to the right of the rows.
The map cuts each symbol, line, and label at its frame.
The map does not show when Airport, a pad editor, or a preview is open.
The map shows 20 NM across its width at first. The current heading of the aircraft is at the top.
The map gets its data from the chart tiles near the aircraft. The page asks for them when the flight is ready, before the far scenery is complete.
A map that the player moves gets the chart tiles and the terrain tiles there.

The player moves and zooms the map (`roam`). The width goes from 1 NM to 80 NM.

| Input | Move | Zoom | Set the marker | Fly there |
|---|---|---|---|---|
| Mouse | Drag | Wheel | Click | A button of the marker, or a double click |
| Touch | One finger | Two fingers | Tap | A button of the marker, or a double tap |
| Keys | | `+` and `-` | | |
| Gamepad | Right stick | L2 and R2 | A | A |

The right stick of a gamepad shows a cross-hair. The marker goes to the cross-hair.
Escape or B removes the marker. The target button or Home puts the aircraft in the middle again.

Fly here puts the flight in the air at the marker, [clear of the ground and of all buildings](../session/src/teleport.rs).
If the marker is at a runway, a second button starts the flight at that end of the runway, as the Airport screen does.
Both apply the staged changes and resume. The flight continues when the terrain and the buildings there are loaded.
Fly here ends a recorded flight. The map sets no marker in Air Combat or in the tutorial.

## Tables

Nearby, Keys, Credits, a credited source, and Rust crates are tables (`pause::tables`).
Each column is as wide as its longest cell. The flexible column gets the remaining width.
A list that is longer than its panel shows a scroll track and a count.
On a screen where no row does an action, the arrows move through all rows.

## Editors

Left and right step a value by the step of its field (`editors::step`), for example 10° for wind direction and 100 m for haze height.
A picker turns in both directions: the haze type and the weather preset.
A date or a time changes part by part in its row: left and right select the part, up and down step it.
Other values use a key grid of 11 columns under the field. A keyboard types into the field directly.
An airport code shows the airport that it finds while you type. The code is looked up when you finish it.

## Panels beside the rows

On a desktop, Aircraft shows the picture, type, and speeds of the selected aircraft.
Airport shows the runways from their surveyed ends, the selected runway end, and the wind.
Weight & balance shows the centre of gravity envelope and the loading point.
These shapes use filled polygons (`Frame::polygon`).

## Aircraft Actions

The list title is ACTIONS and the aircraft type.
It shows only the controls that the aircraft has, in three groups: levers; lights and fuel; flaps and trims.
The Autopilot row opens the [autopilot's panel](../session/README.md#panel) in place of the list. The title then has AUTOPILOT too.
The Auto rudder row is the switch of the [automatic rudder](../session/README.md#automatic-rudder). A helicopter does not have the row.
On a keyboard, `1` opens the list. The arrow keys, Enter, and Backspace operate it while it is open.
A small grey word before a value shows its state. A row whose value has no function at this time is dim.
The focused value is amber. Tests find rows by action (`actions_row`, `actions_rows`).

## Loading and errors

The loading screen is HTML in [page.html](../web/page.html), at the menu text size.
It goes when the near scenery is there and the camera has the exposure for the light.
It shows the step, the progress of the step, and a bar of 24 cells for the full start.
Under the bar, it shows the step number of the three steps (download, compile, draw) and the site.
Without a connection, it shows `No connection` as the step.
A failed start or a stop of the program shows the message, Reload, and Default start. It shows the first error, because a later error can hide the cause. Default start opens the page without address settings.
Without WebGPU, the message is three readouts: what the simulator needs, which browsers have it, and the state of this browser.
The OpenStreetMap notice is on a small panel at the bottom of the screen, also with the touch controls.
The frame rate shows only with `?telemetry`.

## Lost connection

One rule in [connection.rs](src/platform/connection.rs) applies to each data file. It is the exception to the rule that a failed action is not retried.

| Result of a request | Action |
|---|---|
| No answer, a cut answer, or no data for 30 s | Ask again after 1 s, 2 s, 4 s, 8 s, and then each 16 s. Ask at once when the browser is online again. |
| Status 5xx | Ask again three times. Then stop as for a wrong answer. |
| Other error status, or a broken file | Do not ask again. If the flight needs the file, stop with the reason. |

- The flight holds while it waits for a file that it needs. The strip then shows `NO CONNECTION`.
- A file that the flight does not need shows no message.
- A menu that waits for a file shows `No connection`. Back stops the wait.
- Each request that the program makes again writes one line in the log. With `?telemetry`, the session record also has the line.
- The rule does not apply to the program files, which the browser loads. Reload the page after a drop during that download.
