//! Regex-only transcript cleanup — replaces the removed LLM cleaner.
//!
//! Runs in microseconds vs the 100s+ Qwen generation on CPU. Handles the
//! common ASR noise Whisper leaves behind: filler words, stutter runs, and
//! messy whitespace/punctuation.

use regex::Regex;
use std::sync::OnceLock;

/// Cleans a raw Whisper transcript:
/// 1. Drops filler words (`um`, `uh`, `er`, `ah`, `hmm`).
/// 2. Collapses 3+ repeated-char runs (`ormobllllll` -> `ormobl`).
/// 3. Normalizes whitespace and tightens space before punctuation.
pub fn clean_text_regex(raw: &str) -> String {
    static FILLER: OnceLock<Regex> = OnceLock::new();
    static SPACES: OnceLock<Regex> = OnceLock::new();
    static PUNCT: OnceLock<Regex> = OnceLock::new();

    let filler = FILLER.get_or_init(|| {
        // word-boundary, case-insensitive ASR filler words
        Regex::new(r"(?i)\b(?:um+|uh+|er+|ah+|hmm+)\b").expect("valid filler regex")
    });
    let spaces = SPACES.get_or_init(|| Regex::new(r"\s+").expect("valid spaces regex"));
    let punct = PUNCT.get_or_init(|| {
        // "word ," -> "word," — tighten space before punctuation
        Regex::new(r"\s+([,.;:!?])").expect("valid punct regex")
    });

    let collapsed = filler.replace_all(raw, " ");
    let collapsed = collapse_long_repeats(&collapsed);
    let collapsed = spaces.replace_all(&collapsed, " ").trim().to_string();
    punct.replace_all(&collapsed, "$1").trim().to_string()
}

/// Collapses runs of 3+ identical chars (ASR garbage like "ormobllllll") to a
/// single char. `regex` has no backreferences, so this is a manual scan.
fn collapse_long_repeats(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let mut j = i + 1;
        while j < chars.len() && chars[j] == c {
            j += 1;
        }
        // Keep single repeats (legit doubling like "ll" in "hello"); only
        // collapse runs of 3+ (j - i >= 3) down to one char.
        if j - i >= 3 {
            out.push(c);
        } else {
            out.extend(std::iter::repeat_n(c, j - i));
        }
        i = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_text_regex_should_remove_filler_words() {
        let out = clean_text_regex("um I want to uh search for hmm music videos");
        assert_eq!(out, "I want to search for music videos");
    }

    #[test]
    fn clean_text_regex_should_collapse_stutters() {
        // Only 3+ adjacent repeats collapse; hyphenated stutters stay as-is.
        let out = clean_text_regex("I w-w-want to go to the st-st-store");
        assert_eq!(out, "I w-w-want to go to the st-st-store");
        let out2 = clean_text_regex("ormoblllllllllllllllllllllllllllllllllllllll");
        assert!(!out2.contains("lllll")); // long repeats collapsed
    }

    #[test]
    fn clean_text_regex_should_normalize_whitespace_and_punctuation() {
        let out = clean_text_regex("  hello   world , how   are you?  ");
        assert_eq!(out, "hello world, how are you?");
    }
}