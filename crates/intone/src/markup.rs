//! Markdown stripping, audio/SSML/stage-direction tag handling (`Preserve` / `Strip`),
//! and custom pronunciation lexicons (spoken respellings + IPA overrides).

use crate::normalizer::common::collapse_ws;
use regex::{Captures, Regex};
use std::str::FromStr;
use std::sync::OnceLock;

/// How Markdown syntax is handled before text normalization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Markdown {
    /// Leave Markdown syntax untouched (default).
    #[default]
    Keep,
    /// Strip Markdown formatting into clean spoken prose (`[label](url)` -> `label`,
    /// `**bold**` -> `bold`, `# Heading` -> `Heading`, fenced code blocks omitted).
    Strip,
}

impl FromStr for Markdown {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "keep" => Ok(Self::Keep),
            "strip" => Ok(Self::Strip),
            other => Err(format!(
                "Unknown markdown mode {other:?}; expected 'keep' or 'strip'"
            )),
        }
    }
}

/// Built-in markup / audio-tag dialects used across TTS engines and SSML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TagPreset {
    /// SSML / XML tags (`<break time="500ms"/>`, `<prosody rate="slow">`, `</prosody>`).
    Ssml,
    /// Square-bracket audio/emotion tags (`[laughs]`, `[whispers]`, `[pause=500ms]`).
    Bracketed,
    /// Angle-bracket audio tags (`<laugh>`, `<sigh>`, `<chuckle>`, `<gasp>`).
    AngleTags,
    /// Short parenthesized stage directions (`(laughing)`, `(sighs)`, `(pause 500ms)`).
    Parenthesized,
}

impl FromStr for TagPreset {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "ssml" => Ok(Self::Ssml),
            "bracketed" => Ok(Self::Bracketed),
            "angle" | "angle_tags" | "angletags" => Ok(Self::AngleTags),
            "parenthesized" | "parens" => Ok(Self::Parenthesized),
            other => Err(format!(
                "Unknown tag preset {other:?}; expected 'ssml', 'bracketed', 'angle_tags', or 'parenthesized'"
            )),
        }
    }
}

/// Action taken when a configured tag rule matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagMode {
    /// Keep the tag verbatim across normalization passes (numbers/units inside tags are untouched).
    Preserve,
    /// Remove the tag cleanly from the output without leaving stray whitespace before punctuation.
    Strip,
}

impl FromStr for TagMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "preserve" => Ok(Self::Preserve),
            "strip" => Ok(Self::Strip),
            other => Err(format!(
                "Unknown tag mode {other:?}; expected 'preserve' or 'strip'"
            )),
        }
    }
}

/// A pronunciation override entry in a [`Lexicon`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pronunciation {
    /// Plain-text spoken respelling (e.g. `"kubectl"` -> `"kube control"`).
    Respell(String),
    /// IPA pronunciation string (e.g. `"Pokka"` -> `"pˈoʊkə"`).
    Ipa(String),
}

/// A lexicon value pairing a [`Pronunciation`] with case-sensitivity, used with [`Lexicon::from`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub pronunciation: Pronunciation,
    pub case_sensitive: bool,
}

impl Entry {
    /// Case-sensitive spoken respelling (`"API"` -> `"A P I"`).
    pub fn respell(spoken: impl Into<String>) -> Self {
        Self {
            pronunciation: Pronunciation::Respell(spoken.into()),
            case_sensitive: true,
        }
    }

    /// Case-insensitive spoken respelling (`"kubectl"` -> `"kube control"`).
    pub fn respell_ci(spoken: impl Into<String>) -> Self {
        Self {
            pronunciation: Pronunciation::Respell(spoken.into()),
            case_sensitive: false,
        }
    }

    /// Case-sensitive IPA pronunciation override (`"Pokka"` -> `"pˈoʊkə"`).
    pub fn ipa(ipa: impl Into<String>) -> Self {
        Self {
            pronunciation: Pronunciation::Ipa(ipa.into()),
            case_sensitive: true,
        }
    }

    /// Case-insensitive IPA pronunciation override.
    pub fn ipa_ci(ipa: impl Into<String>) -> Self {
        Self {
            pronunciation: Pronunciation::Ipa(ipa.into()),
            case_sensitive: false,
        }
    }

    /// Construct an [`Entry`] from optional `spoken` / `ipa` strings and `case_sensitive`.
    pub fn from_parts(
        spoken: Option<String>,
        ipa: Option<String>,
        case_sensitive: bool,
    ) -> Result<Self, &'static str> {
        let pronunciation = match (ipa, spoken) {
            (Some(i), _) => Pronunciation::Ipa(i),
            (None, Some(s)) => Pronunciation::Respell(s),
            (None, None) => return Err("Lexicon entry must specify 'spoken' or 'ipa'"),
        };
        Ok(Self {
            pronunciation,
            case_sensitive,
        })
    }
}

/// How [`Pronunciation::Ipa`] entries are rendered in normalized output.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum IpaFormat {
    /// Inline markdown phoneme syntax (Kokoro / Misaki / Pokka): `[word](/ipa/)`.
    #[default]
    Markdown,
    /// SSML phoneme tag: `<phoneme alphabet="ipa" ph="ipa">word</phoneme>`.
    Ssml,
    /// Slash-delimited IPA only: `/ipa/`.
    Slashes,
    /// Raw IPA string only: `ipa`.
    Raw,
    /// Custom template using `{word}` and `{ipa}` placeholders (e.g. `"<en:{ipa}>"`).
    Template(String),
}

impl FromStr for IpaFormat {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "markdown" => Ok(Self::Markdown),
            "ssml" => Ok(Self::Ssml),
            "slashes" => Ok(Self::Slashes),
            "raw" => Ok(Self::Raw),
            _ if s.contains("{ipa}") || s.contains("{word}") => Ok(Self::Template(s.to_string())),
            other => Err(format!(
                "Unknown ipa format {other:?}; expected 'markdown', 'ssml', 'slashes', 'raw', or a template containing '{{ipa}}'"
            )),
        }
    }
}

impl IpaFormat {
    /// Render `word` + `ipa` according to this format.
    pub fn format(&self, word: &str, ipa: &str) -> String {
        match self {
            IpaFormat::Markdown => format!("[{word}](/{ipa}/)"),
            IpaFormat::Ssml => format!(r#"<phoneme alphabet="ipa" ph="{ipa}">{word}</phoneme>"#),
            IpaFormat::Slashes => format!("/{ipa}/"),
            IpaFormat::Raw => ipa.to_string(),
            IpaFormat::Template(tpl) => tpl.replace("{word}", word).replace("{ipa}", ipa),
        }
    }
}

/// Custom word/phrase pronunciation lexicon supporting spoken respellings and IPA overrides.
#[derive(Debug, Clone, Default)]
pub struct Lexicon {
    entries: Vec<LexiconEntry>,
}

#[derive(Debug, Clone)]
struct LexiconEntry {
    term: String,
    term_lower: String,
    case_sensitive: bool,
    pronunciation: Pronunciation,
}

impl Lexicon {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a case-sensitive spoken respelling (`"API"` -> `"A P I"`).
    pub fn replace(&mut self, term: impl Into<String>, spoken: impl Into<String>) -> &mut Self {
        self.insert(term.into(), true, Pronunciation::Respell(spoken.into()))
    }

    /// Add a case-insensitive spoken respelling (`"kubectl"` -> `"kube control"`).
    pub fn replace_ci(&mut self, term: impl Into<String>, spoken: impl Into<String>) -> &mut Self {
        self.insert(term.into(), false, Pronunciation::Respell(spoken.into()))
    }

    /// Add a case-sensitive IPA pronunciation override (`"Pokka"` -> `"pˈoʊkə"`).
    pub fn ipa(&mut self, term: impl Into<String>, ipa: impl Into<String>) -> &mut Self {
        self.insert(term.into(), true, Pronunciation::Ipa(ipa.into()))
    }

    /// Add a case-insensitive IPA pronunciation override.
    pub fn ipa_ci(&mut self, term: impl Into<String>, ipa: impl Into<String>) -> &mut Self {
        self.insert(term.into(), false, Pronunciation::Ipa(ipa.into()))
    }

    /// Insert a pre-built [`Entry`] for `term`.
    pub fn add_entry(&mut self, term: impl Into<String>, entry: Entry) -> &mut Self {
        self.insert(term.into(), entry.case_sensitive, entry.pronunciation)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    fn push_unsorted(&mut self, term: String, case_sensitive: bool, pronunciation: Pronunciation) {
        if term.is_empty() {
            return;
        }
        let term_lower = term.to_lowercase();
        if let Some(slot) = self.entries.iter_mut().find(|e| {
            e.case_sensitive == case_sensitive
                && e.term_lower == term_lower
                && (!case_sensitive || e.term == term)
        }) {
            slot.term = term;
            slot.pronunciation = pronunciation;
        } else {
            self.entries.push(LexiconEntry {
                term,
                term_lower,
                case_sensitive,
                pronunciation,
            });
        }
    }

    fn sort_entries(&mut self) {
        // Longest terms first so multi-word phrases and symbol-suffixed terms (`C++`) win.
        self.entries.sort_by(|a, b| {
            b.term
                .len()
                .cmp(&a.term.len())
                .then(b.case_sensitive.cmp(&a.case_sensitive))
        });
    }

    fn insert(
        &mut self,
        term: String,
        case_sensitive: bool,
        pronunciation: Pronunciation,
    ) -> &mut Self {
        self.push_unsorted(term, case_sensitive, pronunciation);
        self.sort_entries();
        self
    }
}

impl<S: Into<String>> FromIterator<(S, Entry)> for Lexicon {
    fn from_iter<T: IntoIterator<Item = (S, Entry)>>(iter: T) -> Self {
        let mut lex = Self::new();
        for (term, entry) in iter {
            lex.push_unsorted(term.into(), entry.case_sensitive, entry.pronunciation);
        }
        lex.sort_entries();
        lex
    }
}

impl<S: Into<String>, const N: usize> From<[(S, Entry); N]> for Lexicon {
    fn from(items: [(S, Entry); N]) -> Self {
        items.into_iter().collect()
    }
}

fn is_inline_ipa_target(target: &str) -> bool {
    target.starts_with('/')
        && target.ends_with('/')
        && target.len() > 2
        && !target[1..target.len() - 1].contains(['/', '\n'])
}

/// Strip Markdown formatting into clean prose suitable for TTS normalization,
/// while preserving inline Kokoro/Misaki/Pokka IPA spans (`[word](/ipa/)`).
pub fn strip_markdown(text: &str) -> String {
    static RE_FENCE: OnceLock<Regex> = OnceLock::new();
    static RE_IMAGE: OnceLock<Regex> = OnceLock::new();
    static RE_LINK: OnceLock<Regex> = OnceLock::new();
    static RULES: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();

    let re_fence = RE_FENCE.get_or_init(|| Regex::new(r"(?s)```[^\n]*\n.*?```").unwrap());
    let re_image = RE_IMAGE.get_or_init(|| Regex::new(r"!\[([^\]]*)\]\([^)]+\)").unwrap());
    let re_link = RE_LINK.get_or_init(|| Regex::new(r"\[([^\]]+)\]\(([^)]+)\)").unwrap());
    let rules = RULES.get_or_init(|| {
        [
            (r"`([^`\n]+)`", "$1"),
            (r"(?m)^\s*(?:[-*_]\s*){3,}$", ""),
            (r"(?m)^\s{0,3}#{1,6}\s+", ""),
            (r"(?m)^\s{0,3}>\s?", ""),
            (r"(?m)^\s*[-*+•]\s+", ""),
            (r"\*\*([^\s*](?:[^*]*[^\s*])?)\*\*", "$1"),
            (r"__([^\s_](?:[^_]*[^\s_])?)__", "$1"),
            (r"~~([^\s~](?:[^~]*[^\s~])?)~~", "$1"),
            (r"\*([^\s*](?:[^*\n]*[^\s*])?)\*", "$1"),
            (r"(^|\W)_([^\s_](?:[^_\n]*[^\s_])?)_(\W|$)", "$1$2$3"),
        ]
        .into_iter()
        .map(|(pat, rep)| (Regex::new(pat).unwrap(), rep))
        .collect()
    });

    let mut out = re_fence.replace_all(text, " ");
    if let std::borrow::Cow::Owned(next) = re_image.replace_all(&out, "$1") {
        out = std::borrow::Cow::Owned(next);
    }
    if out.contains("](") {
        let next = re_link
            .replace_all(&out, |c: &Captures| {
                if is_inline_ipa_target(&c[2]) {
                    c[0].to_string()
                } else {
                    c[1].to_string()
                }
            })
            .into_owned();
        out = std::borrow::Cow::Owned(next);
    }
    for (re, rep) in rules {
        if let std::borrow::Cow::Owned(next) = re.replace_all(&out, *rep) {
            out = std::borrow::Cow::Owned(next);
        }
    }
    out.into_owned()
}

pub(crate) fn preset_regex(preset: TagPreset) -> &'static Regex {
    match preset {
        TagPreset::Ssml => {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| {
                Regex::new(r"</?(?:speak|break|prosody|emphasis|phoneme|say-as|sub|p|s|audio|voice|lang|mark)(?:\s+[^<>]*)?/?>").unwrap()
            })
        }
        TagPreset::Bracketed => {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| {
                Regex::new(r"\[[A-Za-z][A-Za-z0-9_\- ]{0,40}(?:=[^\[\]]{1,40})?\]").unwrap()
            })
        }
        TagPreset::AngleTags => {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| {
                Regex::new(r"</?[A-Za-z][A-Za-z0-9_\-]{0,30}(?:\s+[^<>]{1,60}|=[^<>\s]{1,30})?/?>")
                    .unwrap()
            })
        }
        TagPreset::Parenthesized => {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| {
                Regex::new(r"\((?:pause(?:\s+|=)\d+(?:\.\d+)?(?:ms|s)|[A-Za-z][A-Za-z\-]{1,24}(?:\s+[A-Za-z][A-Za-z\-]{1,24}){0,2})\)").unwrap()
            })
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum StashedItem {
    Literal(String),
    Phoneme { text: String, ipa: String },
}

pub(crate) struct Stash {
    items: Vec<(String, StashedItem)>,
}

impl Stash {
    pub(crate) fn new() -> Self {
        Self { items: Vec::new() }
    }

    fn make_sentinel(idx: usize) -> String {
        let mut tag = String::with_capacity(6);
        tag.push('\u{E000}');
        for shift in [12u32, 8, 4, 0] {
            let nib = ((idx >> shift) & 0xF) as u32;
            tag.push(char::from_u32(0xE010 + nib).unwrap());
        }
        tag.push('\u{E001}');
        tag
    }

    pub(crate) fn push(&mut self, item: StashedItem) -> String {
        let tag = Self::make_sentinel(self.items.len());
        self.items.push((tag.clone(), item));
        tag
    }

    /// Preserve user-authored inline `[word](/ipa/)` spans across tag stripping, lexicon matching,
    /// and language normalization.
    pub(crate) fn stash_inline_ipa(&mut self, text: &str) -> String {
        if !text.contains("](/") {
            return text.to_string();
        }
        static RE: OnceLock<Regex> = OnceLock::new();
        let re = RE.get_or_init(|| Regex::new(r"\[([^\]]+)\]\((/[^/\n]+/)\)").unwrap());
        re.replace_all(text, |c: &Captures| {
            self.push(StashedItem::Literal(c[0].to_string()))
        })
        .into_owned()
    }

    pub(crate) fn stash_regex(&mut self, text: &str, re: &Regex, mode: TagMode) -> String {
        match mode {
            TagMode::Strip => {
                let mut out = String::with_capacity(text.len());
                let mut last = 0usize;
                for m in re.find_iter(text) {
                    let before = &text[last..m.start()];
                    let after_ch = text[m.end()..].chars().next();
                    let prev_ch = before.chars().next_back().or_else(|| out.chars().next_back());
                    let is_closing_punct = after_ch
                        .is_some_and(|c| matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | ')' | ']' | '}'));
                    if is_closing_punct {
                        out.push_str(before.trim_end_matches([' ', '\t']));
                    } else {
                        out.push_str(before);
                        if prev_ch.is_some_and(|c| !c.is_whitespace())
                            && after_ch.is_some_and(|c| !c.is_whitespace())
                        {
                            out.push(' ');
                        }
                    }
                    last = m.end();
                }
                out.push_str(&text[last..]);
                out
            }
            TagMode::Preserve => re
                .replace_all(text, |c: &Captures| {
                    self.push(StashedItem::Literal(c[0].to_string()))
                })
                .into_owned(),
        }
    }

    /// Stash all lexicon overrides (longest-first, word-boundary-safe, never touching existing sentinels).
    pub(crate) fn stash_lexicon(&mut self, mut text: String, lexicon: &Lexicon) -> String {
        for entry in &lexicon.entries {
            text = replace_lexicon_entry(&text, entry, self);
        }
        text
    }

    /// Restore all stashed items into a flat normalized string.
    pub(crate) fn restore_string(self, mut text: String, ipa_format: &IpaFormat) -> String {
        for (sentinel, item) in self.items {
            let replacement = match item {
                StashedItem::Literal(raw) => raw,
                StashedItem::Phoneme { text: word, ipa } => ipa_format.format(&word, &ipa),
            };
            text = text.replace(&sentinel, &replacement);
        }
        collapse_ws(&text)
    }
}

fn is_pua_sentinel_char(c: char) -> bool {
    ('\u{E000}'..='\u{E01F}').contains(&c)
}

fn boundary_ok(text: &str, start: usize, end: usize, term: &str) -> bool {
    let first_alnum = term.chars().next().is_some_and(char::is_alphanumeric);
    let last_alnum = term.chars().next_back().is_some_and(char::is_alphanumeric);
    if first_alnum
        && text[..start]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || is_pua_sentinel_char(c))
    {
        return false;
    }
    if last_alnum
        && text[end..]
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || is_pua_sentinel_char(c))
    {
        return false;
    }
    true
}

fn stash_pronunciation(entry: &LexiconEntry, matched: &str, stash: &mut Stash) -> String {
    let item = match &entry.pronunciation {
        Pronunciation::Respell(s) => StashedItem::Literal(s.clone()),
        Pronunciation::Ipa(ipa) => StashedItem::Phoneme {
            text: matched.to_string(),
            ipa: ipa.clone(),
        },
    };
    stash.push(item)
}

fn replace_lexicon_entry(text: &str, entry: &LexiconEntry, stash: &mut Stash) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside_sentinel = false;

    if entry.case_sensitive {
        let mut pos = 0usize;
        while let Some(rel) = text[pos..].find(&entry.term) {
            let start = pos + rel;
            let end = start + entry.term.len();
            let prefix = &text[pos..start];
            for c in prefix.chars() {
                if c == '\u{E000}' {
                    inside_sentinel = true;
                } else if c == '\u{E001}' {
                    inside_sentinel = false;
                }
            }
            if !inside_sentinel && boundary_ok(text, start, end, &entry.term) {
                out.push_str(prefix);
                out.push_str(&stash_pronunciation(entry, &text[start..end], stash));
                pos = end;
            } else {
                let next_step = start + text[start..].chars().next().unwrap().len_utf8();
                out.push_str(&text[pos..next_step]);
                pos = next_step;
            }
        }
        out.push_str(&text[pos..]);
        return out;
    }

    let target_chars: Vec<char> = entry.term_lower.chars().collect();
    let char_indices: Vec<(usize, char)> = text.char_indices().collect();
    let mut ci = 0usize;
    let mut last_byte = 0usize;
    while ci < char_indices.len() {
        let (byte_idx, ch) = char_indices[ci];
        if ch == '\u{E000}' || ch == '\u{E001}' {
            inside_sentinel = ch == '\u{E000}';
            ci += 1;
            continue;
        }
        if !inside_sentinel && ci + target_chars.len() <= char_indices.len() {
            let matches = target_chars.iter().enumerate().all(|(k, &tc)| {
                let mut lc = char_indices[ci + k].1.to_lowercase();
                lc.next() == Some(tc) && lc.next().is_none()
            });
            if matches {
                let end_byte = char_indices
                    .get(ci + target_chars.len())
                    .map_or(text.len(), |&(b, _)| b);
                if boundary_ok(text, byte_idx, end_byte, &entry.term) {
                    out.push_str(&text[last_byte..byte_idx]);
                    out.push_str(&stash_pronunciation(entry, &text[byte_idx..end_byte], stash));
                    ci += target_chars.len();
                    last_byte = end_byte;
                    continue;
                }
            }
        }
        ci += 1;
    }
    out.push_str(&text[last_byte..]);
    out
}
