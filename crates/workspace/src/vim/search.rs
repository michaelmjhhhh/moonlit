use std::ops::Range;

use gpui_kit::component::input::{Rope, RopeExt as _};
use regex::{Regex, RegexBuilder};

use super::motion::{clamp, row};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Search {
    pub(crate) query: String,
    pub(crate) whole_word: bool,
    pub(crate) backward: bool,
}

impl Search {
    fn regex(&self) -> Option<Regex> {
        if self.query.is_empty() {
            return None;
        }
        thread_local! {
            static CACHE: std::cell::RefCell<Vec<(String, bool, Regex)>> =
                const { std::cell::RefCell::new(Vec::new()) };
        }
        CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if let Some((_, _, regex)) = cache
                .iter()
                .find(|(q, w, _)| q == &self.query && *w == self.whole_word)
            {
                return Some(regex.clone());
            }
            let mut pattern = regex::escape(&self.query);
            if self.whole_word {
                pattern = format!(r"\b{pattern}\b");
            }
            let regex = RegexBuilder::new(&pattern)
                .case_insensitive(!self.query.chars().any(char::is_uppercase))
                .build()
                .ok()?;
            if cache.len() >= 8 {
                cache.remove(0);
            }
            cache.push((self.query.clone(), self.whole_word, regex.clone()));
            Some(regex)
        })
    }

    pub(crate) fn find(
        &self,
        text: &Rope,
        offset: usize,
        times: usize,
        reverse: bool,
    ) -> Option<usize> {
        let regex = self.regex()?;
        let haystack = text.to_string();
        let backward = self.backward != reverse;
        let steps = times.max(1);
        if steps == 1 && !backward {
            let mut first = None;
            for found in regex.find_iter(&haystack) {
                first.get_or_insert(found.start());
                if found.start() > offset {
                    return Some(found.start());
                }
            }
            return first;
        }
        let starts: Vec<usize> = regex.find_iter(&haystack).map(|m| m.start()).collect();
        if starts.is_empty() {
            return None;
        }
        let mut at = offset;
        for _ in 0..steps {
            at = if backward {
                let before = starts.partition_point(|&start| start < at);
                starts[before.checked_sub(1).unwrap_or(starts.len() - 1)]
            } else {
                let after = starts.partition_point(|&start| start <= at);
                *starts.get(after).unwrap_or(&starts[0])
            };
        }
        Some(at)
    }
}

pub(crate) fn word_at(text: &Rope, caret: usize) -> Option<Range<usize>> {
    let caret = clamp(text, caret);
    let line_end = text.line_end_offset(row(text, caret));
    let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
    let (start, _) = text
        .char_indices_at(caret)
        .take_while(|(ix, _)| *ix < line_end)
        .find(|(_, ch)| is_word(*ch))?;
    let mut word_start = start;
    let mut back = text.char_indices_at(start);
    while let Some((ix, ch)) = back.prev() {
        if !is_word(ch) {
            break;
        }
        word_start = ix;
    }
    let word_end = text
        .char_indices_at(start)
        .find(|(_, ch)| !is_word(*ch))
        .map_or(text.len(), |(ix, _)| ix);
    Some(word_start..word_end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vim::test::{at, mark};

    fn search(query: &str, whole_word: bool, backward: bool) -> Search {
        Search {
            query: query.into(),
            whole_word,
            backward,
        }
    }

    fn found(marked: &str, search: &Search, times: usize, reverse: bool) -> String {
        let (text, caret) = at(marked);
        match search.find(&text, caret, times, reverse) {
            Some(offset) => mark(&text, offset),
            None => "none".into(),
        }
    }

    #[test]
    fn n_goes_on_and_wraps() {
        let foo = search("foo", false, false);
        assert_eq!(
            found("|foo x foo y foo", &foo, 1, false),
            "foo x |foo y foo"
        );
        assert_eq!(
            found("|foo x foo y foo", &foo, 2, false),
            "foo x foo y |foo"
        );
        assert_eq!(
            found("foo x foo y |foo", &foo, 1, false),
            "|foo x foo y foo"
        );
        assert_eq!(found("foo x |foo y foo", &foo, 1, true), "|foo x foo y foo");
        assert_eq!(found("|foo x foo", &foo, 1, true), "foo x |foo");
        let up = search("foo", false, true);
        assert_eq!(found("foo x |foo", &up, 1, false), "|foo x foo");
        assert_eq!(found("foo x |foo", &up, 1, true), "|foo x foo");
        assert_eq!(found("|bar", &foo, 1, false), "none");
    }

    #[test]
    fn lowercase_queries_ignore_case() {
        assert_eq!(
            found("|x Foo", &search("foo", false, false), 1, false),
            "x |Foo"
        );
        assert_eq!(
            found("|x foo Foo", &search("Foo", false, false), 1, false),
            "x foo |Foo"
        );
        assert_eq!(
            found("|a.b axb", &search("a.b", false, false), 1, false),
            "|a.b axb"
        );
    }

    #[test]
    fn star_finds_whole_words() {
        let (text, caret) = at("say fo|o, food, foo");
        let word = word_at(&text, caret).unwrap();
        assert_eq!(text.slice(word.clone()).to_string(), "foo");
        let star = search("foo", true, false);
        assert_eq!(
            mark(&text, star.find(&text, word.start, 1, false).unwrap()),
            "say foo, food, |foo"
        );
        let (text, caret) = at("|  中文 next");
        assert_eq!(
            text.slice(word_at(&text, caret).unwrap()).to_string(),
            "中文"
        );
        let (text, caret) = at("a |-- \nb");
        assert_eq!(word_at(&text, caret), None);
    }

    #[test]
    fn repeated_characters_keep_non_overlapping_matches() {
        let hashes = search("##", false, false);
        assert_eq!(found("|### Heading", &hashes, 1, false), "|### Heading");
        assert_eq!(found("|### Heading", &hashes, 1, true), "|### Heading");
        let pair = search("aa", false, false);
        assert_eq!(found("|aaaa", &pair, 1, false), "aa|aa");
        assert_eq!(found("|aaaa", &pair, 2, false), "|aaaa");
        assert_eq!(found("a|aaaa", &pair, 1, false), "aa|aaa");
    }
}
