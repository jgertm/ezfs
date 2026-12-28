//! Original stroke lettering for the printed dials and electronic display.
//! Each pair is a pen position on a 6 by 8 design grid. Spaces lift the pen.
use super::Frame;

#[derive(Clone, Copy, Debug)]
pub enum Font {
    DepartureMono,
    Dial,
    Display,
}

pub(super) fn display_chars(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().flat_map(char::to_uppercase)
}

impl Font {
    fn strokes(self, c: char) -> &'static str {
        // Printed numerals have curved bowls, a footed one and an open four.
        // The LCD uses wider cells, square bowls and chamfered corners.
        match (self, c) {
            (Self::Dial, '0') => "20405162665748281706021220",
            (Self::Dial, '1') => "123038 1858",
            (Self::Dial, '2') => "02112040516263540868",
            (Self::Dial, '3') => "021120405162534434 4455665748281706",
            (Self::Dial, '4') => "5058 50150565",
            (Self::Dial, '5') => "60100323435465665748281706",
            (Self::Dial, '6') => "512011020607184858676654341405",
            (Self::Dial, '7') => "006028",
            (Self::Dial, '8') => "2040516253442413021120 24445566665748281706051424",
            (Self::Dial, '9') => "1848576662615140201102031324445463",
            // Apart from a 5: the airports' indicators have both.
            (Self::Display, 'S') => "615010010314546567581807",
            (_, '0' | 'O') => "105061675818070110",
            (_, '1') => "123038",
            (_, '2') => "011050616253150868",
            (_, '3') => "005061635434 5465675808",
            (_, '4') => "5058 50150565",
            (_, '5' | 'S') => "600004546567581807",
            (_, '6') => "50100107185867655404",
            (_, '7') => "006028",
            (_, '8') => "105061635414030110 145465675818070514",
            (_, '9') => "6454140301105061675818",
            (_, 'A') => "083068 1555",
            (_, 'D') => "08004061674808",
            (_, 'F') => "080060 0444",
            (_, 'G') => "611001071858676434",
            (_, 'H') => "0008 6068 0464",
            (_, 'I') => "1050 3038 1858",
            (_, 'K') => "0008 600468",
            (_, 'L') => "000868",
            (_, 'M') => "0800346068",
            (_, 'N') => "08006860",
            (_, 'P') => "08005061635404",
            (_, 'T') => "0060 3038",
            (_, 'V') => "003860",
            (_, '+') => "043464 3137",
            (_, '-') => "0464",
            (_, 'B') => "0800405162534404 445566575808",
            (_, 'C') => "61105020110107185867",
            (_, 'E') => "60000868 0444",
            (_, 'J') => "6067581807",
            (_, 'Q') => "105061675818070110 4468",
            (_, 'R') => "08005061635404 3468",
            (_, 'U') => "000718586760",
            (_, 'W') => "0018345860",
            (_, 'X') => "0068 6008",
            (_, 'Y') => "003460 3438",
            (_, 'Z') => "00600868",
            (_, ':') => "3233 3637",
            (_, '.') => "27373828",
            (_, '/') => "0860",
            (_, '%') => "0020220200 4666684846 6008",
            (_, ' ') => "",
            _ => "0110506162533435 3738",
        }
    }

    pub fn centered(
        self,
        frame: &mut Frame,
        x: f32,
        y: f32,
        height: f32,
        text: &str,
        color: [f32; 4],
    ) {
        self.draw(frame, x - self.width(text, height) * 0.5, y, height, text, color);
    }

    /// How wide `text` is drawn: the menu's font says it in the player's
    /// language (`lang::say`), and the panels of a cockpit keep theirs.
    pub fn width(self, text: &str, height: f32) -> f32 {
        match self {
            Self::DepartureMono => self.width_said(&lang::say(text), height),
            _ => self.width_said(text, height),
        }
    }

    /// The width of a text that is in the player's language, as a word or a line of one is.
    pub fn width_said(self, text: &str, height: f32) -> f32 {
        let count = display_chars(text).count();
        if count == 0 { return 0.; }
        match self.stroke_metrics() {
            Some((width, advance, _)) => height * (advance * (count - 1) as f32 + width),
            None => height * 7. / 8. * count as f32,
        }
    }

    fn stroke_metrics(self) -> Option<(f32, f32, f32)> {
        match self {
            Self::DepartureMono => None,
            Self::Dial => Some((0.60, 0.83, 0.135)),
            Self::Display => Some((0.68, 0.93, 0.115)),
        }
    }

    /// Draw from the left edge and cap line, in frame coordinates.
    pub fn draw(self, frame: &mut Frame, mut left: f32, y: f32, height: f32, text: &str, color: [f32; 4]) {
        let Some((width, advance, weight)) = self.stroke_metrics() else {
            return frame.said(left, y, height, &lang::say(text), color);
        };
        for c in display_chars(text) {
            for path in self.strokes(c).split_ascii_whitespace() {
                let mut points = path.as_bytes().chunks_exact(2).map(|p| {
                    [
                        left + f32::from(p[0] - b'0') * height * width / 6.,
                        y + f32::from(p[1] - b'0') * height / 8.,
                    ]
                });
                if let Some(mut last) = points.next() {
                    for next in points {
                        frame.smooth_line(last, next, (height * weight).max(1.05), color);
                        last = next;
                    }
                }
            }
            left += height * advance;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Font;

    /// What the panels write with strokes: none of it comes out as "?".
    #[test]
    fn the_stroke_fonts_have_the_characters_of_the_panels() {
        for font in [Font::Dial, Font::Display] {
            for c in "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ+-./%".chars() {
                assert_ne!(font.strokes(c), font.strokes('?'), "{font:?} {c}");
            }
        }
    }
}
