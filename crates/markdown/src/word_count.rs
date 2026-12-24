#[derive(Clone, Copy, Debug, Default)]
pub struct WordCounter {
    words: usize,
    in_run: bool,
    run_counted: bool,
}

const ASCII_SPACE: u8 = 0;
const ASCII_PUNCT: u8 = 1;
const ASCII_ALNUM: u8 = 2;

const ASCII_CLASS: [u8; 128] = {
    let mut table = [ASCII_PUNCT; 128];
    let mut b = 0usize;
    while b < 128 {
        let byte = b as u8;
        // EXTERNAL(rust-std): `u8::is_ascii_whitespace` omits vertical tab (0x0B), unlike `char::is_whitespace`.
        if matches!(byte, b'\t'..=b'\r' | b' ') {
            table[b] = ASCII_SPACE;
        } else if byte.is_ascii_alphanumeric() {
            table[b] = ASCII_ALNUM;
        }
        b += 1;
    }
    table
};

impl WordCounter {
    pub fn push(&mut self, text: &str) {
        let bytes = text.as_bytes();
        let len = bytes.len();
        let mut ix = 0;
        let mut words = self.words;
        let mut in_run = self.in_run;
        let mut run_counted = self.run_counted;

        while ix < len {
            let byte = bytes[ix];
            if byte < 0x80 {
                let class = ASCII_CLASS[byte as usize];
                ix += 1;
                if class == ASCII_SPACE {
                    in_run = false;
                } else if !in_run {
                    in_run = true;
                    if class == ASCII_ALNUM {
                        words += 1;
                        run_counted = true;
                    } else {
                        run_counted = false;
                    }
                } else if !run_counted && class == ASCII_ALNUM {
                    words += 1;
                    run_counted = true;
                }
            } else {
                let start = ix;
                for character in text[start..].chars() {
                    if character.is_ascii() {
                        break;
                    }
                    ix += character.len_utf8();
                    if is_counted_per_character(character) {
                        words += 1;
                        in_run = false;
                    } else if character.is_whitespace() || is_east_asian_punctuation(character) {
                        in_run = false;
                    } else if !in_run {
                        in_run = true;
                        if character.is_alphanumeric() {
                            words += 1;
                            run_counted = true;
                        } else {
                            run_counted = false;
                        }
                    } else if !run_counted && character.is_alphanumeric() {
                        words += 1;
                        run_counted = true;
                    }
                }
            }
        }
        self.words = words;
        self.in_run = in_run;
        self.run_counted = run_counted;
    }

    #[cfg(test)]
    fn push_char(&mut self, character: char) {
        if is_counted_per_character(character) {
            self.words += 1;
            self.in_run = false;
        } else if character.is_whitespace() || is_east_asian_punctuation(character) {
            self.in_run = false;
        } else {
            self.continue_run(character.is_alphanumeric());
        }
    }

    #[cfg(test)]
    fn continue_run(&mut self, alphanumeric: bool) {
        if !self.in_run {
            self.in_run = true;
            self.run_counted = false;
        }
        if !self.run_counted && alphanumeric {
            self.words += 1;
            self.run_counted = true;
        }
    }

    pub fn words(&self) -> usize {
        self.words
    }
}

pub fn count_words(text: &str) -> usize {
    let mut counter = WordCounter::default();
    counter.push(text);
    counter.words()
}

fn is_counted_per_character(character: char) -> bool {
    is_ideographic_mark(character)
        || is_kana_or_bopomofo(character)
        || is_cjk_ideograph(character)
}

fn is_ideographic_mark(character: char) -> bool {
    matches!(character, '\u{3005}'..='\u{3007}')
}

fn is_kana_or_bopomofo(character: char) -> bool {
    matches!(
        character,
        '\u{3040}'..='\u{30FF}'
            | '\u{3100}'..='\u{312F}'
            | '\u{31A0}'..='\u{31BF}'
            | '\u{31F0}'..='\u{31FF}'
            | '\u{FF66}'..='\u{FF9F}'
    )
}

fn is_cjk_ideograph(character: char) -> bool {
    matches!(
        character,
        '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{20000}'..='\u{323AF}'
    )
}

fn is_east_asian_punctuation(character: char) -> bool {
    match character {
        '\u{3000}'..='\u{303F}' | '\u{FE30}'..='\u{FE4F}' => true,
        '\u{FF00}'..='\u{FFEF}' => !character.is_alphanumeric(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_space_separated_words() {
        assert_eq!(count_words("one two\nthree"), 3);
        assert_eq!(count_words("  it's an e-mail, 3.14 "), 4);
        assert_eq!(count_words("Привет мир"), 2);
        assert_eq!(count_words("안녕하세요 세계"), 2);
    }

    #[test]
    fn skips_runs_without_letters_or_digits() {
        assert_eq!(count_words("# Title\n\n- item --- **"), 2);
        assert_eq!(count_words(""), 0);
    }

    #[test]
    fn counts_each_chinese_and_japanese_character() {
        assert_eq!(count_words("权力结构"), 4);
        assert_eq!(count_words("鲁迅：《孔乙己》《药》"), 6);
        assert_eq!(
            count_words("福克纳:《献给艾米丽的一朵玫瑰花》《烧马棚》"),
            17
        );
        assert_eq!(count_words("日本語のテキスト"), 8);
        assert_eq!(count_words("学习Rust语言"), 5);
    }

    #[test]
    fn east_asian_punctuation_separates_words() {
        assert_eq!(count_words("hello，world。"), 2);
        assert_eq!(count_words("ＡＢＣ　ＤＥＦ"), 2);
    }

    #[test]
    fn ascii_shortcut_matches_each_character() {
        let reference = |text: &str| {
            let mut counter = WordCounter::default();
            text.chars()
                .for_each(|character| counter.push_char(character));
            counter.words()
        };
        for byte in 0..=0x7f_u8 {
            let character = char::from(byte);
            for text in [
                character.to_string(),
                format!("a{character}b"),
                format!(" {character} x"),
                format!("中{character}文"),
            ] {
                assert_eq!(count_words(&text), reference(&text), "{text:?}");
            }
        }
        let mixed = "# Notes\n\x0bvertical\x0ctab\r\nCafé naïve — 中文English混排，\
                     日本語のテキスト ＡＢＣ　ＤＥＦ \u{85}next\u{a0}nbsp 3.14 e-mail";
        assert_eq!(count_words(mixed), reference(mixed));
    }

    #[test]
    fn counts_across_pushed_pieces() {
        let mut counter = WordCounter::default();
        for piece in ["hel", "lo wo", "rld 中", "文"] {
            counter.push(piece);
        }
        assert_eq!(counter.words(), 4);
    }
}
