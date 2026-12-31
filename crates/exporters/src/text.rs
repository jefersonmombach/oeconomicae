//! Text in the PDF's built-in fonts: its bytes in `WinAnsiEncoding`, how wide it is, and where
//! it breaks into lines. Every reader has Helvetica, so no font goes in the file.

/// A cell never takes more lines than this; the last one then ends in an ellipsis.
const MAX_LINES: usize = 6;
const ELLIPSIS: u8 = 0x85;

/// Widths of the characters 32 to 126, in thousandths of the font size (Adobe's metrics).
const REGULAR: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
const BOLD: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667,
    611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556,
    278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];

/// `text` in `WinAnsiEncoding`: a control character becomes a space, and one the encoding does
/// not have (an emoji, say) a question mark.
pub fn encode(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| match c {
            ' '..='~' => c as u8,
            '\u{a0}'..='\u{ff}' => u8::try_from(u32::from(c)).unwrap_or(b'?'),
            '€' => 0x80,
            '…' => ELLIPSIS,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            '–' => 0x96,
            '—' => 0x97,
            c if c.is_control() => b' ',
            _ => b'?',
        })
        .collect()
}

/// The unaccented letter as wide as `byte`, when it is an accented one.
const fn base_letter(byte: u8) -> u8 {
    match byte {
        0xc0..=0xc5 => b'A',
        0xc7 => b'C',
        0xc8..=0xcb => b'E',
        0xcc..=0xcf => b'I',
        0xd1 => b'N',
        0xd2..=0xd6 => b'O',
        0xd9..=0xdc => b'U',
        0xdd => b'Y',
        0xe0..=0xe5 => b'a',
        0xe7 => b'c',
        0xe8..=0xeb => b'e',
        // In Helvetica an accented i is as wide as an I.
        0xec..=0xef => b'I',
        0xf1 => b'n',
        0xf2..=0xf6 => b'o',
        0xf9..=0xfc => b'u',
        0xfd | 0xff => b'y',
        // A no-break space and a middle dot.
        0xa0 | 0xb7 => b' ',
        0x96 => b'0',
        byte => byte,
    }
}

/// How wide encoded `text` is at `size` points.
pub fn width(text: &[u8], bold: bool, size: f32) -> f32 {
    let widths = if bold { &BOLD } else { &REGULAR };
    let total: f32 = text
        .iter()
        .map(|byte| match base_letter(*byte) {
            0x97 | ELLIPSIS => 1000.0,
            byte => byte
                .checked_sub(b' ')
                .and_then(|index| widths.get(usize::from(index)))
                .map_or(556.0, |width| f32::from(*width)),
        })
        .sum();
    total * size / 1000.0
}

/// Breaks `text` into lines no wider than `room`, between words or, in a word longer than a
/// line, anywhere. At least one line, at most [`MAX_LINES`].
pub fn wrap(text: &str, bold: bool, size: f32, room: f32) -> Vec<Vec<u8>> {
    let mut lines: Vec<Vec<u8>> = Vec::new();
    let mut line: Vec<u8> = Vec::new();
    for word in encode(text).split(|byte| *byte == b' ') {
        if word.is_empty() {
            continue;
        }
        if lines.len() > MAX_LINES {
            break;
        }
        let mut longer = line.clone();
        if !longer.is_empty() {
            longer.push(b' ');
        }
        longer.extend_from_slice(word);
        if width(&longer, bold, size) <= room {
            line = longer;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        for byte in word {
            line.push(*byte);
            if line.len() > 1 && width(&line, bold, size) > room {
                line.pop();
                lines.push(std::mem::replace(&mut line, vec![*byte]));
                if lines.len() > MAX_LINES {
                    break;
                }
            }
        }
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    if lines.len() > MAX_LINES {
        lines.truncate(MAX_LINES);
        if let Some(last) = lines.last_mut() {
            last.push(ELLIPSIS);
            while last.len() > 1 && width(last, bold, size) > room {
                last.pop();
                last.pop();
                last.push(ELLIPSIS);
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portuguese_text_keeps_its_letters_and_the_rest_becomes_a_question_mark() {
        assert_eq!(
            encode("Pão — nº 1\n🛒"),
            [
                b'P', 0xe3, b'o', b' ', 0x97, b' ', b'n', 0xba, b' ', b'1', b' ', b'?'
            ]
        );
    }

    #[test]
    fn lines_break_between_words_and_never_pass_the_room() {
        let text = "Saldo restante do orçamento — Gastos Dia-a-Dia";
        let lines = wrap(text, false, 9.0, 80.0);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|line| width(line, false, 9.0) <= 80.0));
        assert_eq!(lines.join(&b' '), encode(text));
    }

    #[test]
    fn a_word_longer_than_a_line_breaks_and_an_endless_text_is_cut() {
        let lines = wrap(&"x".repeat(100_000), true, 9.0, 50.0);
        assert_eq!(lines.len(), MAX_LINES);
        assert!(lines.iter().all(|line| width(line, true, 9.0) <= 50.0));
        assert_eq!(lines.last().and_then(|l| l.last()), Some(&ELLIPSIS));
        // No room at all still ends.
        assert_eq!(wrap("abc", false, 9.0, 0.0).len(), 3);
        assert_eq!(wrap("", false, 9.0, 50.0), [Vec::<u8>::new()]);
    }
}
