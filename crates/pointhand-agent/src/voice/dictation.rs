// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Dictation: what the user says is typed into the focused field, with no
//! model in between. The text is tidied on this PC first (fillers out,
//! spoken punctuation, capitals); nothing is sent anywhere or logged.

/// Hesitation sounds speech recognition writes out. Real words that can be
/// fillers ("şey", "yani", "like") stay: dropping them could change meaning.
const FILLERS: &[&str] = &[
    "um", "umm", "uh", "uhh", "uhm", "erm", "hmm", "mmm", "ııı", "ıı", "eee", "ee", "ehh", "ehm",
    "hıı", "ımm",
];

/// Whole outputs Whisper is known to invent from silence or noise.
const HALLUCINATIONS: &[&str] = &[
    "altyazı m.k.",
    "thanks for watching!",
    "thanks for watching.",
    "abone olmayı unutmayın.",
    "abone olmayı unutmayın",
];

struct Spoken {
    words: &'static [&'static str],
    mark: &'static str,
    /// Only at the very end: the word is also an ordinary noun.
    last_only: bool,
}

const fn spoken(words: &'static [&'static str], mark: &'static str, last_only: bool) -> Spoken {
    Spoken {
        words,
        mark,
        last_only,
    }
}

const SPOKEN_TR: &[Spoken] = &[
    spoken(&["yeni", "paragraf"], "\n\n", false),
    spoken(&["yeni", "satır"], "\n", false),
    spoken(&["soru", "işareti"], "?", false),
    spoken(&["ünlem", "işareti"], "!", false),
    spoken(&["iki", "nokta", "üst", "üste"], ":", false),
    spoken(&["virgül"], ",", false),
    spoken(&["nokta"], ".", true),
];

const SPOKEN_EN: &[Spoken] = &[
    spoken(&["new", "paragraph"], "\n\n", false),
    spoken(&["new", "line"], "\n", false),
    spoken(&["question", "mark"], "?", false),
    spoken(&["exclamation", "mark"], "!", false),
    spoken(&["exclamation", "point"], "!", false),
    spoken(&["full", "stop"], ".", false),
    spoken(&["comma"], ",", false),
    spoken(&["period"], ".", true),
];

enum Piece {
    Word(String),
    Mark(&'static str),
}

fn bare(token: &str) -> String {
    token
        .trim_matches(|c: char| matches!(c, '.' | ',' | '!' | '?' | ';' | ':'))
        .to_lowercase()
}

fn upper(c: char, lang: &str) -> String {
    match (c, lang) {
        ('i', "tr") => "İ".into(),
        ('ı', _) => "I".into(),
        _ => c.to_uppercase().collect(),
    }
}

/// Tidies one recognised utterance. lang is "tr" or "en" (anything else
/// understands both sets of spoken punctuation).
pub fn cleanup(text: &str, lang: &str) -> String {
    let trimmed = text.trim();
    let lowered = trimmed.to_lowercase();
    if trimmed.is_empty()
        || HALLUCINATIONS.contains(&lowered.as_str())
        || (trimmed.starts_with(['[', '(']) && trimmed.ends_with([']', ')']))
    {
        return String::new();
    }
    let rules: Vec<&Spoken> = match lang {
        "tr" => SPOKEN_TR.iter().collect(),
        "en" => SPOKEN_EN.iter().collect(),
        _ => SPOKEN_TR.iter().chain(SPOKEN_EN).collect(),
    };
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let bares: Vec<String> = tokens.iter().map(|t| bare(t)).collect();
    let mut pieces = Vec::new();
    let mut i = 0;
    'next: while i < tokens.len() {
        if FILLERS.contains(&bares[i].as_str()) {
            i += 1;
            continue;
        }
        for rule in &rules {
            let n = rule.words.len();
            let end = i + n;
            if end <= tokens.len()
                && (!rule.last_only || end == tokens.len())
                && bares[i..end].iter().zip(rule.words).all(|(a, b)| a == b)
            {
                pieces.push(Piece::Mark(rule.mark));
                i = end;
                continue 'next;
            }
        }
        pieces.push(Piece::Word(tokens[i].to_string()));
        i += 1;
    }
    let mut out = String::new();
    for piece in pieces {
        match piece {
            Piece::Word(w) => {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push(' ');
                }
                out.push_str(&w);
            }
            Piece::Mark(m) if m.starts_with('\n') => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push_str(m);
            }
            Piece::Mark(m) => {
                // The recogniser may already have put its own mark there.
                while out.ends_with([' ', '.', ',', '!', '?', ';', ':']) {
                    out.pop();
                }
                out.push_str(m);
            }
        }
    }
    capitalise(&out, lang)
}

fn capitalise(text: &str, lang: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = true;
    let mut prev_end = false;
    for c in text.chars() {
        if start && c.is_alphabetic() {
            if c.is_lowercase() {
                out.push_str(&upper(c, lang));
            } else {
                out.push(c);
            }
            start = false;
        } else {
            out.push(c);
            if c.is_alphanumeric() {
                start = false;
            }
        }
        if c == '\n' || (c == ' ' && prev_end) {
            start = true;
        }
        prev_end = matches!(c, '.' | '!' | '?');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::cleanup;

    #[test]
    fn fillers_go_and_the_first_letter_is_capital() {
        assert_eq!(cleanup("  um so uh we start  ", "en"), "So we start");
        assert_eq!(cleanup("eee ıı bugün gelmiyorum", "tr"), "Bugün gelmiyorum");
        assert_eq!(
            cleanup("istanbul'a gidiyorum", "tr"),
            "İstanbul'a gidiyorum"
        );
        assert_eq!(cleanup("istanbul is big", "en"), "Istanbul is big");
    }

    #[test]
    fn real_words_and_turkish_repeats_stay() {
        assert_eq!(
            cleanup("yavaş yavaş bir şey yani", "tr"),
            "Yavaş yavaş bir şey yani"
        );
        assert_eq!(cleanup("I like it like that", "en"), "I like it like that");
    }

    #[test]
    fn spoken_punctuation() {
        assert_eq!(
            cleanup("merhaba virgül nasılsın soru işareti", "tr"),
            "Merhaba, nasılsın?"
        );
        assert_eq!(
            cleanup("tamam yeni satır görüşürüz nokta", "tr"),
            "Tamam\nGörüşürüz."
        );
        assert_eq!(
            cleanup("hello comma world full stop new paragraph bye", "en"),
            "Hello, world.\n\nBye"
        );
        // Whisper already wrote a mark; the spoken one replaces it.
        assert_eq!(cleanup("Hello. Comma, world.", "en"), "Hello, world.");
        // "nokta" in the middle is the noun.
        assert_eq!(cleanup("bu nokta önemli", "tr"), "Bu nokta önemli");
        assert_eq!(cleanup("the period was long", "en"), "The period was long");
    }

    #[test]
    fn capitals_after_sentence_ends() {
        assert_eq!(cleanup("bitti. iyi geceler", "tr"), "Bitti. İyi geceler");
        assert_eq!(cleanup("done! next one? yes", "en"), "Done! Next one? Yes");
        assert_eq!(cleanup("version 2.5 is out", "en"), "Version 2.5 is out");
    }

    #[test]
    fn known_inventions_from_silence_are_dropped() {
        assert_eq!(cleanup("Altyazı M.K.", "tr"), "");
        assert_eq!(cleanup("[BLANK_AUDIO]", "en"), "");
        assert_eq!(cleanup("(music)", "en"), "");
        assert_eq!(cleanup("   ", "tr"), "");
    }
}
