//! The tutorial panel's sentence in lines: its words, where each goes,
//! and how wide the panel is. Apart from `tutorial.rs`, so that a plain
//! test (`//app:tutorial_words_test`) holds every step's words for every
//! family to `LINES` lines on every screen the game is made for.

/// The most lines a step's sentence takes on any screen.
pub const LINES: usize = 3;

/// How far below the top of the safe area the panel starts, font
/// pixels.
pub const TOP: f32 = 6.0;

/// Whether a step's panel has a foot under its words: the two squares
/// of a control moved both ways, the squares and bar of the taps, or the bar
/// of the trim.
pub fn foot(done: &session::tutorial::Done) -> bool {
    use session::tutorial::Done;
    matches!(done, Done::BothWays(..) | Done::Taps { .. } | Done::Trimmed { .. })
}

/// The band a step's panel takes at the top with the touch controls,
/// font pixels: `TOP`, then `LINES` lines (`tutorial::draw`: 8 + 16 + 6
/// + 3 × 16 + 10), and a foot of 14 for the squares or the bar.
pub fn band(foot: bool) -> f32 {
    TOP + 40.0 + 16.0 * LINES as f32 + if foot { 14.0 } else { 0.0 }
}

/// The band a card takes at the top with the touch controls: the lines of a
/// step, and a foot of 22 for what goes on.
pub fn card_band() -> f32 {
    band(false) + 22.0
}

/// The row of a panel's title, font pixels.
pub const TITLE: f32 = 22.0;

/// What the coach's gauges add to a lesson's panel, font pixels: the names,
/// the values `beside` them or below, and the scales.
pub fn gauges(beside: bool) -> f32 {
    24.0 + if beside { 0.0 } else { BELOW }
}
pub const BELOW: f32 = 11.0;

/// The gauges' names (`lessons::coach::PARTS`), the widest value of each, and the width of each in a
/// panel `inner` wide.
/// The break turn's (`lessons::broke`) are two.
pub const COACH: [(&str, &str); 3] = [("ALTITUDE", "-9999 FT"), ("AIRSPEED", "999 KT"), ("AIM", "-180°")];
pub const BREAK: [(&str, &str); 2] = [("DISTANCE", "9950 FT"), ("G", "-9.9")];
/// The tutorial's on the way to a runway (`session::arrival`).
pub const ARRIVAL: [(&str, &str); 3] = [("ALTITUDE", "9990 FT"), ("AIRSPEED", "999 KT"), ("HEADING", "360°")];
pub const GAP: f32 = 14.0;
pub fn gauge(inner: f32, u: f32, many: usize) -> f32 {
    (inner - (many as f32 - 1.0) * GAP * u) / many as f32
}

/// Whether the names and the widest values fit beside each other in a gauge
/// `wide` wide.
pub fn beside(gauges: &[(&str, &str)], wide: f32, size: f32, u: f32) -> bool {
    let font = render::ui::Font::DepartureMono;
    gauges.iter().all(|(name, most)| font.width(name, size) + 6.0 * u + font.width(most, size) <= wide)
}

/// A word of the panel's sentence: a keycap's name or a plain word, and
/// whether it follows the last with no space, as punctuation after a
/// keycap does.
pub struct Word<'a> {
    pub text: &'a str,
    pub cap: bool,
    pub joined: bool,
}

impl Word<'_> {
    /// How wide the word is. The sentence is in the player's language
    /// before it is split; the name in a keycap is not.
    pub fn width(&self, size: f32, u: f32) -> f32 {
        let font = render::ui::Font::DepartureMono;
        if self.cap { font.width(self.text, size) + 8.0 * u } else { font.width_said(self.text, size) }
    }
}

/// The words of `sentence`, a `[name]` a keycap.
pub fn split(sentence: &str) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    for (i, part) in sentence.split(['[', ']']).enumerate() {
        if i % 2 == 1 {
            out.push(Word { text: part, cap: true, joined: false });
        } else {
            for (j, word) in part.split_whitespace().enumerate() {
                out.push(Word { text: word, cap: false, joined: i > 0 && j == 0 && !part.starts_with(' ') });
            }
        }
    }
    out
}

/// The panel's width in a column `column` wide, both in the font's
/// pixels `u`: 460 at most, 19 clear of the column's sides.
pub fn width(column: f32, u: f32) -> f32 {
    (460.0 * u).min(column - 2.0 * 19.0 * u)
}

/// The width the sentence has inside a panel `width` wide.
pub fn inner(width: f32, u: f32) -> f32 {
    width - 24.0 * u
}

/// Whether the word at `i` is the number of a later step of a procedure:
/// "2." after a full stop.
fn step(words: &[Word], i: usize) -> bool {
    let number = words[i].text.strip_suffix('.').is_some_and(|n| n.parse::<u32>().is_ok());
    i > 0 && number && !words[i].cap && words[i - 1].text.ends_with('.')
}

/// The sentence laid out in lines inside `width`, each step of a procedure
/// on a line of its own: each word's place from the first line's left, and
/// the number of lines.
pub fn lay_out(words: &[Word], width: f32, size: f32, u: f32) -> (Vec<(f32, usize)>, usize) {
    let space = 7.0 * u;
    let (mut x, mut line, mut out) = (0.0, 0, Vec::new());
    for (i, word) in words.iter().enumerate() {
        let w = word.width(size, u);
        let gap = if i == 0 || word.joined { 0.0 } else { space };
        if step(words, i) || x > 0.0 && x + gap + w > width && !word.joined {
            (x, line) = (0.0, line + 1);
        } else {
            x += gap;
        }
        out.push((x, line));
        x += w;
    }
    (out, line + 1)
}

/// The end's line in lines that fit a screen `screen` wide, 19 clear of
/// each side: whole words, as the panel lays them out.
pub fn end_lines(text: &str, screen: f32, size: f32, u: f32) -> Vec<String> {
    let words = split(text);
    let (places, n) = lay_out(&words, screen - 2.0 * 19.0 * u - 16.0 * u, size, u);
    let mut lines = vec![String::new(); n];
    for (word, &(_, l)) in words.iter().zip(&places) {
        if !lines[l].is_empty() {
            lines[l].push(' ');
        }
        lines[l].push_str(word.text);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use input::touch::{Layout, Mode, reach};
    use input::family::Family as Pad;
    use session::arrival::Advice;
    use session::tutorial::{Family, STEPS, for_pad, said, sections, words};

    /// The screens without touch: a desktop's window, a small one, and
    /// the Deck's; a pad in a small window too.
    const SCREENS: [(&str, f32, Family); 8] = [
        ("desktop", 1440.0, Family::Keys),
        ("desktop", 1440.0, Family::Mouse),
        ("small window", 800.0, Family::Keys),
        ("small window", 800.0, Family::Mouse),
        ("Deck", 1280.0, Family::Pad),
        ("small window", 800.0, Family::Pad),
        ("Deck", 1280.0, Family::Stick),
        ("small window", 800.0, Family::Stick),
    ];

    /// The sentences that take more than `LINES` lines today, by screen
    /// and step: the words want cutting. The test fails when one of
    /// these fits, so that the list only shrinks.
    const LONG: &[(&str, &str)] = &[];

    /// Runs `test` in English and in each other language: the build gives
    /// their catalogues (`LANGUAGES`).
    fn in_each_language(test: impl Fn(&str)) {
        test("en");
        for path in std::env::var("LANGUAGES").expect("LANGUAGES is set by the build").split(' ') {
            lang::set(Some((path, &std::fs::read_to_string(path).unwrap()))).unwrap();
            test(path);
        }
        lang::set(None).unwrap();
    }

    #[test]
    fn each_step_of_a_procedure_starts_a_line() {
        let lines = |text: &str| end_lines(text, 1000.0, 8.0, 1.0);
        assert_eq!(lines("1. PUT THE NOSE DOWN. 2. WAIT."), ["1. PUT THE NOSE DOWN.", "2. WAIT."]);
        assert_eq!(lines("KEEP THE VS NEAR 0. THEN TRIM."), ["KEEP THE VS NEAR 0. THEN TRIM."]);
    }

    /// The names and the values of the coach's gauges, on two lines if need be.
    #[test]
    fn the_coach_s_gauges_fit_on_every_screen() {
        in_each_language(gauges_fit);
    }

    fn gauges_fit(language: &str) {
        let touch = reach::devices().into_iter().map(|d| {
            let r = Layout::on(d.screen, d.width, d.height, d.insets, Mode::Flight).band(band(true) as f64);
            (d.name, (r.right - r.left) as f32)
        });
        let font = render::ui::Font::DepartureMono;
        // With the touch controls the title's row is theirs.
        assert!(TOP + 40.0 + 16.0 * LINES as f32 + gauges(false) - TITLE <= band(true));
        for (name, column) in SCREENS.into_iter().map(|(n, c, _)| (n, c)).chain(touch) {
            for all in [&COACH[..], &BREAK[..], &ARRIVAL[..]] {
                let wide = gauge(inner(width(column, 1.0), 1.0), 1.0, all.len());
                for what in all.iter().flat_map(|(name, most)| [name, most]) {
                    assert!(font.width(what, 8.0) <= wide, "{language}, {name}: {what} does not fit in {wide}");
                }
                assert!(!name.starts_with("Deck") || beside(all, wide, 8.0, 1.0), "{name}: one line");
            }
        }
    }

    /// Every sentence of the fighter lessons (`lessons::words`), each
    /// control named as every pad prints it, in `LINES` lines.
    #[test]
    fn every_lesson_s_sentence_fits_on_every_screen() {
        in_each_language(lessons_fit);
    }

    fn lessons_fit(language: &str) {
        let pads = [Pad::Deck, Pad::Xbox, Pad::PlayStation, Pad::Nintendo, Pad::Generic];
        let touch = reach::devices().into_iter().map(|d| {
            let r = Layout::on(d.screen, d.width, d.height, d.insets, Mode::Flight).band(band(true) as f64);
            (d.name, (r.right - r.left) as f32, Family::Touch)
        });
        let screens: Vec<_> = SCREENS.into_iter().chain(touch).collect();
        let mut faults = Vec::new();
        for (name, column, family) in &screens {
            for (id, words) in lessons::words::all(*family) {
                let words = &words.replace("{much}", "9950 FT").replace("{time}", "99").replace("{side}", "RIGHT").replace("{g}", "9.9").replace("{of}", "9.9");
                let words = &lang::say(words);
                let named = if *family == Family::Pad { pads.iter().map(|&p| for_pad(words, p)).collect() } else { vec![words.to_string()] };
                let lines = named.iter().map(|w| lay_out(&split(w), inner(width(*column, 1.0), 1.0), 8.0, 1.0).1).max().unwrap_or(0);
                if lines > LINES {
                    faults.push(format!("{language}, {name}, {family:?}, {id}: {lines} lines: {words}"));
                }
            }
        }
        assert!(faults.is_empty(), "{}", faults.join("\n"));
    }

    /// The lines of each step's sentence for `family`: the intro in a
    /// column `intro` wide, the others in one `steps` wide, CSS pixels,
    /// one font pixel a CSS pixel.
    /// On a pad, each sentence as each family of pad names its buttons
    /// (`tutorial::for_pad`). Those of a step's later phases and its cards
    /// have the step's name.
    fn lines(intro: f32, steps: impl Fn(bool) -> f32, cards: f32, family: Family) -> Vec<(&'static str, usize, String)> {
        let pads = [Pad::Deck, Pad::Xbox, Pad::PlayStation, Pad::Nintendo, Pad::Generic];
        let mut out = Vec::new();
        for s in STEPS.iter().filter(|s| s.only.is_none_or(|only| only == family)) {
            let coached = session::tutorial::coached(s);
            let column = if s.name == "intro" { intro } else { steps(foot(&s.done) || coached) };
            let sentences = sections(s.id).chain(session::tutorial::closed(s.id)).filter_map(|x| said(x, family)).map(|w| (w.to_string(), column));
            // On the way all of the coach's; elsewhere those on the trim.
            let trims = s.trims.is_some() || s.name == "trim";
            let advice = Advice::ALL.into_iter().filter(|a| coached || trims && a.part() == 3).filter_map(|a| words(a.section(), family)).map(|w| (w.replace("{hdg}", "360").replace("{thr}", "100"), column));
            let cards = session::tutorial::cards(s.id).map(|w| (w.to_string(), cards));
            for (sentence, column) in sentences.chain(advice).chain(cards) {
                let sentence = lang::say(&sentence).into_owned();
                let named: Vec<String> = if family == Family::Pad { pads.iter().map(|&p| for_pad(&sentence, p)).collect() } else { vec![sentence.clone()] };
                let n = named.iter().map(|w| lay_out(&split(w), inner(width(column, 1.0), 1.0), 8.0, 1.0).1).max().unwrap_or(0);
                out.push((s.name, n, sentence));
            }
        }
        out
    }

    #[test]
    fn every_sentence_fits_on_every_screen() {
        in_each_language(sentences_fit);
    }

    fn sentences_fit(language: &str) {
        let mut screens: Vec<(String, Option<Layout>, f32, Family)> = SCREENS.iter().map(|&(n, w, f)| (n.to_string(), None, w, f)).collect();
        for d in reach::devices() {
            screens.push((d.name.to_string(), Some(Layout::on(d.screen, d.width, d.height, d.insets, Mode::Flight)), d.width as f32, Family::Touch));
        }
        let mut faults = Vec::new();
        for (name, layout, w, family) in &screens {
            let across = |r: input::touch::Rect| (r.right - r.left) as f32;
            let intro = layout.as_ref().map_or(*w, |l| across(l.panel()));
            let steps = |foot: bool| layout.as_ref().map_or(*w, |l| across(l.band(band(foot) as f64)));
            let cards = layout.as_ref().map_or(*w, |l| across(l.band(card_band() as f64)));
            for (step, n, sentence) in lines(intro, steps, cards, *family) {
                let known = LONG.contains(&(name.as_str(), step));
                if (n > LINES) != known {
                    faults.push(format!("{language}, {name}, {family:?}, {step}: {n} lines{}: {sentence}", if known { ", listed as too long" } else { "" }));
                }
            }
        }
        // The end's line, centred over the picture: `LINES` at most.
        for (name, layout, w, family) in &screens {
            let screen = layout.as_ref().map_or(*w, |l| l.width as f32);
            let text = lang::say(words("end", *family).unwrap_or_else(|| session::tutorial::text("end", 0)));
            let n = end_lines(&text, screen, 8.0, 1.0).len();
            if n > LINES {
                faults.push(format!("{language}, {name}, {family:?}, end: {n} lines: {text}"));
            }
        }
        assert!(faults.is_empty(), "{}", faults.join("\n"));
    }
}
