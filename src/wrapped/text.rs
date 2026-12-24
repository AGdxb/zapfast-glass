//! What one message's words are worth counting for.

use std::collections::HashSet;

use unicode_segmentation::UnicodeSegmentation;

/// What [`read`] finds in a message.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Reading {
    pub words: u32,
    /// Each word worth telling once, however often the message repeats it.
    pub telling: Vec<String>,
    pub emoji: Vec<String>,
    pub links: u32,
    pub sites: Vec<String>,
    pub laughs: bool,
    pub asks: bool,
    pub shouts: bool,
    pub sorry: bool,
}

pub(super) fn read(text: &str) -> Reading {
    let mut out = Reading::default();
    let mut said = String::with_capacity(text.len());
    for token in text.split_whitespace() {
        if let Some(site) = link(token) {
            out.links += 1;
            out.sites.extend(site);
        } else {
            out.words += u32::from(token.chars().any(char::is_alphanumeric));
            said.push_str(token);
            said.push(' ');
        }
    }
    if said.is_empty() {
        return out;
    }
    // Emoji are ASCII-free: most messages need no closer look.
    if !said.is_ascii() {
        out.emoji = said
            .graphemes(true)
            .filter(|cluster| !cluster.is_ascii() && emojis::get(cluster).is_some())
            .map(plain_emoji)
            .collect();
    }
    out.laughs = out
        .emoji
        .iter()
        .any(|emoji| ["😂", "🤣", "😭", "💀", "☠️", "😹"].contains(&emoji.as_str()));
    out.asks = said.contains('?');
    let letters = || said.chars().filter(|c| c.is_alphabetic());
    out.shouts = letters().count() >= 4 && letters().all(char::is_uppercase);
    let code = is_code(&said);
    let mut seen = HashSet::new();
    for word in words(&said) {
        out.laughs |= is_laugh(&word);
        out.sorry |= matches!(
            word.as_str(),
            "sorry" | "sry" | "srry" | "apologies" | "soz"
        );
        if !code && !is_laugh(&word) && worth_telling(&word) && seen.insert(word.clone()) {
            out.telling.push(word);
        }
    }
    out
}

/// The site a link leads to, without `www.`; `None` for anything that is not
/// a link, `Some(None)` for one that names no site.
fn link(token: &str) -> Option<Option<String>> {
    let token = token.trim_start_matches(['(', '<', '"', '\'']);
    let lower = token.to_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .or_else(|| lower.starts_with("www.").then_some(lower.as_str()))?;
    let site = rest
        .split(['/', '?', '#', ':'])
        .next()
        .unwrap_or_default()
        .trim_start_matches("www.")
        .trim_start_matches("m.");
    Some((site.contains('.')).then(|| site.to_owned()))
}

/// The words of a text in lower case: letters, with the apostrophes inside.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !(c.is_alphabetic() || is_mark(c) || c == '\'' || c == '’'))
        .map(|word| {
            word.trim_matches(['\'', '’'])
                .replace('’', "'")
                .to_lowercase()
        })
        .filter(|word| !word.is_empty())
}

/// Vowel signs and the like, which Hindi, Arabic and others write words with
/// and Unicode does not call letters.
fn is_mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}'
        | '\u{900}'..='\u{903}' | '\u{93a}'..='\u{94f}' | '\u{200d}')
}

/// Pasted code says nothing about how somebody talks.
fn is_code(text: &str) -> bool {
    let signs = text
        .chars()
        .filter(|c| {
            matches!(
                c,
                '<' | '>' | '{' | '}' | ';' | '=' | '/' | '\\' | '[' | ']' | '_'
            )
        })
        .count();
    text.contains("```") || (signs >= 6 && signs * 12 >= text.chars().count())
}

/// "haha", "hehehe", "lmaooo", "LOL": however long it goes on.
fn is_laugh(word: &str) -> bool {
    let made_of = |letters: &str| word.len() >= 4 && word.chars().all(|c| letters.contains(c));
    let drawn_out = |stem: &str| {
        word.strip_prefix(stem)
            .is_some_and(|rest| rest.chars().all(|c| stem.contains(c)))
    };
    (made_of("ha") && word.contains("ha"))
        || (made_of("he") && word.contains("heh"))
        || ["lol", "lmao", "lmfao", "rofl", "xd"]
            .iter()
            .any(|stem| drawn_out(stem))
}

fn worth_telling(word: &str) -> bool {
    word.chars().count() >= 2 && !COMMON.contains(&word)
}

/// An emoji without its skin tone, so all the 👍🏽 count as one.
pub(super) fn plain_emoji(cluster: &str) -> String {
    emojis::get(cluster).map_or_else(
        || cluster.to_owned(),
        |emoji| {
            emoji
                .with_skin_tone(emojis::SkinTone::Default)
                .unwrap_or(emoji)
                .as_str()
                .to_owned()
        },
    )
}

/// Words everybody uses all the time, with and without their apostrophes.
#[rustfmt::skip]
const COMMON: &[&str] = &[
    "a", "about", "actually", "after", "again", "ah", "ain't", "all", "also", "always", "am", "an", "and",
    "any", "anyway", "are", "aren't", "arent", "as", "at", "back", "bc", "be", "because", "been", "before",
    "being", "but", "by", "came", "can", "can't", "cant", "come", "coming", "cos", "could", "couldn't",
    "cuz", "coz", "did", "didn't", "didnt", "do", "does", "doesn't", "doesnt", "doing", "don't", "done",
    "dont", "even", "ever", "every", "for", "from", "get", "getting", "give", "go", "goes", "going",
    "gonna", "good", "got", "gotta", "had", "has", "have", "haven't", "havent", "having", "he", "he's",
    "her", "here", "hes", "him", "his", "how", "i", "i'd", "i'll", "i'm", "i've", "id", "idk", "if", "ill",
    "im", "in", "into", "is", "isn't", "isnt", "it", "it'll", "it's", "its", "ive", "js", "just", "kinda",
    "know", "let", "let's", "lets", "like", "literally", "ll", "look", "lot", "made", "make", "makes",
    "me", "mean", "more", "most", "much", "my", "nah", "need", "never", "no", "nope", "not", "now", "of",
    "off", "oh", "ok", "okay", "on", "one", "only", "or", "other", "our", "out", "over", "people", "put",
    "re", "really", "right", "rn", "said", "same", "say", "saying", "see", "she", "she's", "shes",
    "should", "so", "some", "something", "still", "such", "take", "tell", "than", "that", "that's",
    "thats", "the", "their", "them", "then", "there", "there's", "theres", "these", "they", "they're",
    "theyre", "thing", "things", "think", "this", "those", "tho", "though", "thought", "through", "time",
    "to", "too", "try", "u", "uh", "um", "up", "ur", "us", "use", "ve", "very", "wait", "wanna", "want",
    "was", "wasn't", "wasnt", "way", "we", "we're", "we've", "well", "went", "were", "what", "what's",
    "whats", "when", "where", "which", "while", "who", "why", "will", "with", "won't", "wont", "would",
    "wouldn't", "ya", "ye", "yea", "yeah", "yep", "yes", "yet", "you", "you're", "you've", "your",
    "youre", "yours", "yup",
];
