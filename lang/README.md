# Languages

The simulator has its texts in English in the code. `?lang=de` in the address shows them in German.
A catalogue gives the text of a language for each English text. The program and the page translate a text only when they show it.
The simulation, the records, the settings, and the page data do not depend on the language.
Without `lang`, the program loads no catalogue.

| Term | Meaning |
|---|---|
| Catalogue | The texts of one language: the files `<code>/*.txt`. |
| Place | A pair of braces in a text, which a number or a name replaces. |
| Composed text | A text that the program makes from parts. No source file has it whole. |

## Catalogue format

The first line of a pair is the English text, as the source has it. The next line has `= ` and the other text.
A line that starts with `# ` is a comment.

```
Reload the page after {} s.
= Lade die Seite nach {} s neu.
```

- Keep each place with its name. You can change the sequence of places that have different names.
- Write the names in brackets, such as `[W]`, as they are. The program draws each one as a keycap.
- Write `what|text` if one English text has two meanings. The code gives `what` to `lang::say_as`.
- The pair `decimal mark` gives the decimal mark of the numbers.

| File | Texts |
|---|---|
| `game.txt` | Menus, buttons, the flight screen, messages, and the pages |
| `composed.txt` | Composed texts |
| `tutorial.txt` | The tutorial |
| `lessons.txt` | The fighter lessons |
| `credits.txt` | The credits |

## Formal address

The German texts use the informal "du". The file `de/formal.words` has the words of the formal address, such as "Sie" and "Ihnen".
The build fails if a text has one of them with a capital letter at the start.
In a text in capitals, `SIE` can also be a thing. A line `= <phrase>` in that file permits the word in that phrase.
The page has its texts from the catalogue. Thus, the check includes the page.
A language without this file has no such check.

## Add or change a text

1. Change the English text in its source.
2. Build `//lang:all`. The build fails and gives the text that is missing, its source line, and the catalogue file to change.
3. Add the pair to that file. Obey the [German player words](../app/player-words.md#german).
4. If no player sees the text, add it to `not-for-players.txt`.
5. If the text is a composed text, add it to `composed.txt`. The check cannot find it in the sources.
6. Run `//app:tutorial_words_test` and the `//app:headless_*_de_test` tests.

`//render:glyphs_checked` fails if the font of the menus does not have a letter of a catalogue.

## Add a language

1. Add its code and its name to `LANGUAGES` in [defs.bzl](defs.bzl).
2. Write the catalogue in `<code>/`.
3. Add its technical names to the [player words](../app/player-words.md).

## Look at the pictures

Run `bazelisk test --config=rbe //app:language_pictures_de_test`. It saves pictures of the page at the sizes of tablets and phones.
It fails if a label leaves its touch control.

## Limits

- The instruments in a cockpit keep the legends of the aircraft manual.
- The names of aircraft, airports, and places stay as they are.
- The names in the credits stay as they are. `lang::names` keeps the number in `CC0 1.0` from a decimal comma.
- The notices that a licence prescribes stay in English.
- An error message for a developer stays in English. A sentence in the language comes before it.
