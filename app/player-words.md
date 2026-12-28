# Player words

These rules apply to each word that a player can see. They use ASD-STE100 Simplified Technical English.
The [words check](player_words_check.py) reads the two tables on this page.

## Rules

1. Use the technical names in the table. Give each thing one name.
2. Give an instruction in the imperative. Give one instruction in each sentence.
3. Use a maximum of 20 words in an instruction and 25 words in a description.
4. Keep the articles in a sentence. A label, a row, or an instrument legend is a name without an article.
5. Use the words of the aircraft manual on an instrument and in a warning of a real aircraft.
6. Do not add a message that tells the player what the screen already shows.
7. Do not give advice on the flight screen. An instrument line names the state: LOW POWER, not MORE THROTTLE.
   The tutorial and the lessons give instructions.

## Complete sentences

A short text is not sufficient. Each text except a label, a row, or a legend is a complete sentence.

1. Say what the player does, with which control, and what the player then sees.
2. Give each verb a definite object. Give each sentence its verb and its articles.
3. Put a condition first.
4. Give the steps of a procedure in order, with one action in each step.
5. Do not use a figure of speech, slang, or a colon in place of a verb.
6. Do not use "it" or "this" without a clear noun.
7. If a text does not fit, use two texts or remove a thought. Do not remove words from a sentence.
8. Write for a person who has never flown. Keep the facts and the numbers.

| Bad | Good |
|---|---|
| SET THE NOSE. SET THE POWER. WAIT FOR THE SPEED. THEN TRIM. | 1. PUT THE NOSE ON THE HORIZON. 2. ADJUST THE THROTTLE. 3. WAIT FOR A CONSTANT AIRSPEED. 4. ADJUST THE TRIM UNTIL YOU DO NOT NEED TO PUSH OR PULL. |
| TOO HIGH. TAP [W]: LOWER THE NOSE. | YOU ARE TOO HIGH. TAP [W] TO LOWER THE NOSE. |
| THE AIR LETS GO OF THE WINGS. | THE AIR CANNOT FOLLOW THE SHAPE OF THE WINGS. |

Do not change a word that a licence or an aviation standard prescribes.
The crash causes keep the end `-ed`. Resume, New round, Exit, and Auto rudder are fixed row names.

## Technical names

| Name | Meaning |
|---|---|
| Airspeed (IAS) | The speed through the air. IAS is the name on the instrument. |
| Aircraft Actions | The list of aircraft controls that shows during the flight. |
| Airport list | The data of all airports. |
| Bank | The angle of the wings to the horizon. |
| Camera | The place of the view: chase, cockpit, ground observer, or locked. |
| Centre view | Turns the view to the front again. |
| Change | A new value in the menu that the flight does not use yet. |
| Enemy | An aircraft that the player fights. |
| Engine power | What the engine gives. The throttle controls it. |
| Gamepad | A device with two sticks and buttons. |
| Joystick | A device with one stick and a trigger. |
| Level trim | The function that sets the trim for level flight. |
| Look | Turns the view. |
| Mark | The gold sign that a lesson shows. |
| Pause menu | The menu that stops the flight. |
| Recording | The data of a recorded flight. |
| Rudder trim, aileron trim, pitch trim | The trims of the three axes. |
| Step | One position of the flap lever. |
| Target | A balloon, a zeppelin, or an enemy. |
| Throttle | The control that sets the engine power. |

## Other words

| Do not use | Use |
|---|---|
| add power | increase the throttle |
| a moment | a short time |
| afresh | restart |
| choose | select |
| controller | gamepad |
| downloading | download |
| had now | available |
| let go | release |
| lets go | releases |
| loading airports | wait for |
| notch | step |
| recenter | centre |
| reduce power | decrease the throttle |
| speedbrake | airbrake |
| staged | changed |
| throttle back | decrease the throttle |
| trades | changes |
| world-wide | for the full world |
| your turn | now fly |

## German

Each new or changed text needs its German text. Without it, the build of `//lang` fails and gives the file to change.
See the [languages](../lang/README.md).

1. Write for an elderly person who has never flown and who reads no English.
2. Use complete, natural sentences. Do not translate word for word.
3. Use the informal "du", as to a member of the family. Use the short imperative, such as "Zieh" and "Drück".
   The build [fails on a formal address](../lang/README.md#formal-address).
4. Give the reason or the effect if a technical name is not clear from the sentence.
5. Write ä, ö, ü, and ß. The menu font changes ß to SS in capitals.
6. Use a decimal comma. Keep knots and feet, because the instruments show them.
7. Use one German name for each English name.

| English | German |
|---|---|
| Aileron | Querruder |
| Airbrake | Bremsklappe |
| Airspeed (IAS) | Tempo |
| Aircraft Actions | Mehr Funktionen |
| Altitude | Höhe |
| Angle of attack | Anstellwinkel |
| Autopilot | Autopilot (AP) |
| Autothrottle | Automatisches Gas, Autogas |
| Bank | Schräglage |
| Brake | Bremse |
| Camera | Kamera |
| Centre view | Blick voraus |
| Crosswind, headwind | Seitenwind, Gegenwind |
| D-pad | Steuerkreuz |
| Diamond | Raute |
| Elevator | Höhenruder |
| Enemy | Gegner |
| Engine power | Motorleistung |
| Fighter lessons | Luftkampfübungen |
| Final approach | Endanflug |
| Flaps | Klappen |
| Gear | Fahrwerk |
| Go-around | Durchstarten |
| Gold mark | Goldene Marke |
| Haze | Dunst |
| Heading | Kurs |
| Level trim | Automatisch trimmen, Auto-Trimmung |
| Marine layer | Seenebel |
| Rudder | Seitenruder |
| Runway | Landebahn |
| Stall | Strömungsabriss |
| Stick | Steuerknüppel |
| Throttle | Gas |
| Trim | Trimmung |
| Tutorial | Flugstunde |
| Vertical speed | Steigen |
| Weight & balance | Beladung |
