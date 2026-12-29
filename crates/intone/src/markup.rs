//! Markdown stripping, audio/SSML/stage-direction tag handling (`Preserve` / `Strip`),
//! and custom pronunciation lexicons (spoken respellings + IPA overrides).

use crate::normalizer::common::collapse_ws;
use regex::{Captures, Regex};
use std::ops::Range;
use std::str::FromStr;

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

/// Tag dialects recognized in input text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TagPreset {
    Ssml,
    Bracketed,
    AngleTags,
    Parenthesized,
}

/// What to do with a kind of tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagMode {
    /// Keep the tag verbatim (numbers and units inside it are untouched).
    Preserve,
    /// Remove the tag without leaving stray whitespace before punctuation.
    Strip,
    /// Don't treat it as a tag: normalize it like any other text.
    Text,
}

impl FromStr for TagMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "preserve" => Ok(Self::Preserve),
            "strip" => Ok(Self::Strip),
            "text" => Ok(Self::Text),
            other => Err(format!(
                "Unknown tag mode {other:?}; expected 'preserve', 'strip', or 'text'"
            )),
        }
    }
}

/// How each kind of tag is handled. SSML and bracketed tags are preserved by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tags {
    /// SSML tags (`<break time="500ms"/>`, `<prosody rate="slow">`). Default: `Preserve`.
    pub ssml: TagMode,
    /// Square-bracket audio tags (`[laughs]`, `[pause=500ms]`). Default: `Preserve`.
    pub bracketed: TagMode,
    /// Other angle-bracket tags (`<laugh>`, `<sigh>`). Default: `Text`.
    pub angle_tags: TagMode,
    /// Short stage directions (`(sighs)`, `(pause 500ms)`). Default: `Text`.
    pub parenthesized: TagMode,
}

impl Default for Tags {
    fn default() -> Self {
        Self {
            ssml: TagMode::Preserve,
            bracketed: TagMode::Preserve,
            angle_tags: TagMode::Text,
            parenthesized: TagMode::Text,
        }
    }
}

impl Tags {
    /// SSML runs before `angle_tags`, whose pattern also matches SSML.
    pub(crate) fn rules(&self) -> [(TagPreset, TagMode); 4] {
        [
            (TagPreset::Ssml, self.ssml),
            (TagPreset::Bracketed, self.bracketed),
            (TagPreset::AngleTags, self.angle_tags),
            (TagPreset::Parenthesized, self.parenthesized),
        ]
    }

    /// If a tag that isn't treated as text starts at `pos`, return where it ends and its mode.
    pub(crate) fn match_at(&self, text: &str, pos: usize) -> Option<(usize, TagMode)> {
        if !matches!(text.as_bytes()[pos], b'<' | b'[' | b'(') {
            return None;
        }
        self.rules().into_iter().find_map(|(preset, mode)| {
            let end = (mode != TagMode::Text).then(|| match_preset_at(text, pos, preset))??;
            Some((end, mode))
        })
    }

    /// Set a mode by field name, for the language bindings.
    #[doc(hidden)]
    pub fn set(&mut self, name: &str, mode: TagMode) -> Result<(), String> {
        let slot = match name {
            "ssml" => &mut self.ssml,
            "bracketed" => &mut self.bracketed,
            "angle_tags" => &mut self.angle_tags,
            "parenthesized" => &mut self.parenthesized,
            other => {
                return Err(format!(
                    "Unknown tag kind {other:?}; expected 'ssml', 'bracketed', 'angle_tags', or 'parenthesized'"
                ))
            }
        };
        *slot = mode;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Pronunciation {
    Respell(String),
    Ipa(String),
}

/// How to say a [`Lexicon`] term. Matching ignores case unless [`Entry::case_sensitive`] is set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pronunciation: Pronunciation,
    case_sensitive: bool,
}

impl Entry {
    /// Replace the term with a spoken respelling (`"kubectl"` -> `"kube control"`).
    pub fn respell(spoken: impl Into<String>) -> Self {
        Self {
            pronunciation: Pronunciation::Respell(spoken.into()),
            case_sensitive: false,
        }
    }

    /// Give the term an IPA pronunciation (`"Pokka"` -> `"pˈoʊkə"`), rendered per [`IpaFormat`].
    pub fn ipa(ipa: impl Into<String>) -> Self {
        Self {
            pronunciation: Pronunciation::Ipa(ipa.into()),
            case_sensitive: false,
        }
    }

    /// Only match the term's exact case, so `"US"` leaves `"us"` alone.
    pub fn case_sensitive(mut self) -> Self {
        self.case_sensitive = true;
        self
    }
}

/// How [`Entry::ipa`] pronunciations are rendered in normalized output.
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
    pub(crate) fn format(&self, word: &str, ipa: &str) -> String {
        match self {
            IpaFormat::Markdown => format!("[{word}](/{ipa}/)"),
            IpaFormat::Ssml => format!(r#"<phoneme alphabet="ipa" ph="{ipa}">{word}</phoneme>"#),
            IpaFormat::Slashes => format!("/{ipa}/"),
            IpaFormat::Raw => ipa.to_string(),
            IpaFormat::Template(tpl) => tpl.replace("{word}", word).replace("{ipa}", ipa),
        }
    }
}

/// Custom pronunciations for words and phrases. Longer terms win.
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

    /// Add or replace the entry for `term`.
    pub fn insert(&mut self, term: impl Into<String>, entry: Entry) -> &mut Self {
        self.push_unsorted(term.into(), entry.case_sensitive, entry.pronunciation);
        self.sort_entries();
        self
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

#[inline]
fn is_inline_ipa_target(target: &str) -> bool {
    target.starts_with('/')
        && target.ends_with('/')
        && target.len() > 2
        && !target[1..target.len() - 1].contains(['/', '\n'])
}

/// What is left of a text after deleting parts of it, remembering where each piece came from.
#[derive(Debug, Default)]
pub(crate) struct Stripped {
    pub(crate) text: String,
    /// `(start in text, start in the source)` of each unbroken piece.
    pieces: Vec<(usize, usize)>,
}

impl Stripped {
    pub(crate) fn unchanged(text: &str) -> Self {
        Self {
            text: text.to_string(),
            pieces: vec![(0, 0)],
        }
    }

    fn keep(&mut self, source: &str, range: Range<usize>) {
        let unbroken = self
            .pieces
            .last()
            .is_some_and(|(at, from)| from + (self.text.len() - at) == range.start);
        if !unbroken {
            self.pieces.push((self.text.len(), range.start));
        }
        self.text.push_str(&source[range]);
    }

    /// Where the byte at `pos` came from.
    fn source(&self, pos: usize) -> usize {
        let i = self.pieces.partition_point(|(at, _)| *at <= pos);
        match i.checked_sub(1) {
            Some(i) => self.pieces[i].1 + (pos - self.pieces[i].0),
            None => pos,
        }
    }

    /// The part of the source that `range` of the text came from.
    pub(crate) fn source_range(&self, range: Range<usize>) -> Range<usize> {
        let last = self.text[range.clone()].chars().next_back().map_or(0, char::len_utf8);
        self.source(range.start)..self.source(range.end - last) + last
    }

    /// Apply a second round of stripping that ran on `self.text`.
    fn then(self, next: Stripped) -> Self {
        let mut pieces = Vec::with_capacity(self.pieces.len() + next.pieces.len());
        for (i, &(at, from)) in next.pieces.iter().enumerate() {
            let end = next.pieces.get(i + 1).map_or(next.text.len(), |p| p.0);
            pieces.push((at, self.source(from)));
            let inner = self.pieces.partition_point(|p| p.0 <= from);
            pieces.extend(
                self.pieces[inner..]
                    .iter()
                    .map(|p| (at + p.0 - from, p.1))
                    .take_while(|p| p.0 < end),
            );
        }
        Self {
            text: next.text,
            pieces,
        }
    }
}

fn strip_code_fences(text: &str) -> Option<Stripped> {
    if !text.contains("```") {
        return None;
    }
    let mut out = Stripped::default();
    let mut i = 0usize;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        if bytes[i..].starts_with(b"```") {
            if let Some(nl_rel) = text[i + 3..].find('\n') {
                let body_start = i + 3 + nl_rel + 1;
                if let Some(close_rel) = text[body_start..].find("```") {
                    out.pieces.push((out.text.len(), i));
                    out.text.push(' ');
                    i = body_start + close_rel + 3;
                    continue;
                }
            }
        }
        let end = i + text[i..].chars().next().unwrap().len_utf8();
        out.keep(text, i..end);
        i = end;
    }
    Some(out)
}

fn strip_links_and_images(text: &str) -> Option<Stripped> {
    if !text.contains("](") {
        return None;
    }
    let mut out = Stripped::default();
    let bytes = text.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;
    while i < n {
        let is_img = bytes[i] == b'!' && i + 1 < n && bytes[i + 1] == b'[';
        let is_link = bytes[i] == b'[';
        if is_img || is_link {
            let open = if is_img { i + 1 } else { i };
            if let Some(rb_rel) = text[open + 1..].find(']') {
                let rb = open + 1 + rb_rel;
                if rb + 1 < n && bytes[rb + 1] == b'(' {
                    if let Some(rp_rel) = text[rb + 2..].find(')') {
                        let rp = rb + 2 + rp_rel;
                        let label = &text[open + 1..rb];
                        let target = &text[rb + 2..rp];
                        if !is_img && !label.is_empty() && is_inline_ipa_target(target) {
                            out.keep(text, i..rp + 1);
                        } else {
                            out.keep(text, open + 1..rb);
                        }
                        i = rp + 1;
                        continue;
                    }
                }
            }
        }
        let end = i + text[i..].chars().next().unwrap().len_utf8();
        out.keep(text, i..end);
        i = end;
    }
    Some(out)
}

fn is_hr_line(line: &str) -> bool {
    let mut count = 0usize;
    for b in line.bytes() {
        match b {
            b'-' | b'*' | b'_' => count += 1,
            b' ' | b'\t' => {}
            _ => return false,
        }
    }
    count >= 3
}

fn strip_line_prefixes(text: &str) -> Option<Stripped> {
    let first_non_ws = text.trim_start_matches([' ', '\t']).as_bytes().first().copied();
    let needs_scan = text.contains('\n')
        || matches!(
            first_non_ws,
            Some(b'#' | b'>' | b'-' | b'*' | b'+' | b'_' | 0xE2)
        );
    if !needs_scan {
        return None;
    }
    let mut out = Stripped::default();
    let mut next = 0;
    for line in text.split('\n') {
        if next > 0 {
            out.keep(text, next - 1..next);
        }
        let line_end = next + line.len();
        next = line_end + 1;
        if is_hr_line(line) {
            continue;
        }
        // Indentation is only dropped together with a marker, so plain indented text is untouched.
        let ws = char::is_whitespace;
        let mut rest = line;
        // ATX headings (`#` .. `######`)
        let body = rest.trim_start_matches(ws);
        if rest.len() - body.len() <= 3 {
            let after = body.trim_start_matches('#');
            if (1..=6).contains(&(body.len() - after.len())) && after.starts_with(ws) {
                rest = after.trim_start_matches(ws);
            }
        }
        // Blockquotes (`> `)
        let body = rest.trim_start_matches(ws);
        if rest.len() - body.len() <= 3 {
            if let Some(after) = body.strip_prefix('>') {
                rest = after.strip_prefix(ws).unwrap_or(after);
            }
        }
        // Unordered list bullets (`- `, `* `, `+ `, `• `)
        if let Some(after) = rest.trim_start_matches(ws).strip_prefix(['-', '*', '+', '•']) {
            if after.starts_with(ws) {
                rest = after.trim_start_matches(ws);
            }
        }
        out.keep(text, line_end - rest.len()..line_end);
    }
    Some(out)
}

fn strip_delim_pair(
    text: &str,
    delim: &str,
    word_bounded: bool,
    single_line: bool,
) -> Option<Stripped> {
    if !text.contains(delim) {
        return None;
    }
    let dlen = delim.len();
    let dbyte = delim.as_bytes()[0];
    let is_code = dbyte == b'`';
    let bytes = text.as_bytes();
    let n = bytes.len();
    let mut out = Stripped::default();
    let mut i = 0usize;
    while i < n {
        if i + dlen <= n && &bytes[i..i + dlen] == delim.as_bytes() {
            let left_ok = !word_bounded
                || i == 0
                || text[..i]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !c.is_alphanumeric() && c != '_');
            if left_ok && i + dlen < n {
                let first_b = bytes[i + dlen];
                // Code spans may be padded (`` ` x ` ``); emphasis may not.
                if (is_code || !matches!(first_b, b' ' | b'\t' | b'\n')) && first_b != dbyte {
                    if let Some(close_rel) = text[i + dlen..].find(delim) {
                        let close = i + dlen + close_rel;
                        let inner = &text[i + dlen..close];
                        let no_nl = !single_line || !inner.contains('\n');
                        let end_ok = is_code || !matches!(bytes[close - 1], b' ' | b'\t' | b'\n');
                        let right_ok = !word_bounded
                            || close + dlen >= n
                            || text[close + dlen..]
                                .chars()
                                .next()
                                .is_none_or(|c| !c.is_alphanumeric() && c != '_');
                        if no_nl && end_ok && right_ok {
                            out.keep(text, i + dlen..close);
                            i = close + dlen;
                            continue;
                        }
                    }
                }
            }
        }
        let end = i + text[i..].chars().next().unwrap().len_utf8();
        out.keep(text, i..end);
        i = end;
    }
    Some(out)
}

/// Strip Markdown formatting into clean prose suitable for TTS normalization,
/// while preserving `snake_case` identifiers and inline Kokoro/Misaki/Pokka IPA spans (`[word](/ipa/)`).
pub fn strip_markdown(text: &str) -> String {
    strip_markdown_traced(text).text
}

pub(crate) fn strip_markdown_traced(text: &str) -> Stripped {
    let mut cur = Stripped::unchanged(text);
    if !text.bytes().any(|b| {
        matches!(
            b,
            b'`' | b'[' | b'*' | b'_' | b'~' | b'#' | b'>' | b'-' | b'+' | 0xE2
        )
    }) {
        return cur;
    }
    let passes: [fn(&str) -> Option<Stripped>; 9] = [
        strip_code_fences,
        strip_links_and_images,
        |s| strip_delim_pair(s, "`", false, true),
        strip_line_prefixes,
        |s| strip_delim_pair(s, "**", false, false),
        |s| strip_delim_pair(s, "__", false, false),
        |s| strip_delim_pair(s, "~~", false, false),
        |s| strip_delim_pair(s, "*", false, true),
        |s| strip_delim_pair(s, "_", true, true),
    ];
    for pass in passes {
        if let Some(next) = pass(&cur.text) {
            cur = cur.then(next);
        }
    }
    cur
}

#[inline]
fn is_ssml_tag_name(name: &str) -> bool {
    matches!(
        name,
        "speak"
            | "break"
            | "prosody"
            | "emphasis"
            | "phoneme"
            | "say-as"
            | "sub"
            | "p"
            | "s"
            | "audio"
            | "voice"
            | "lang"
            | "mark"
    )
}

/// If an inline `[word](/ipa/)` span starts at `pos`, return where it ends.
pub(crate) fn match_inline_ipa_at(text: &str, pos: usize) -> Option<usize> {
    if text.as_bytes()[pos] != b'[' {
        return None;
    }
    let label_end = pos + 1 + text[pos + 1..].find(']')?;
    let target = text[label_end + 1..].strip_prefix('(')?;
    let target = &target[..target.find(')')?];
    (label_end > pos + 1 && is_inline_ipa_target(target))
        .then_some(label_end + 2 + target.len() + 1)
}

fn match_preset_at(text: &str, pos: usize, preset: TagPreset) -> Option<usize> {
    let bytes = text.as_bytes();
    match preset {
        TagPreset::Ssml => {
            if bytes[pos] != b'<' {
                return None;
            }
            let close = pos + 1 + text[pos + 1..].find('>')?;
            if text[pos + 1..close].contains('<') {
                return None;
            }
            let mut p = pos + 1;
            if p < close && bytes[p] == b'/' {
                p += 1;
            }
            let name_start = p;
            while p < close && (bytes[p].is_ascii_alphabetic() || bytes[p] == b'-') {
                p += 1;
            }
            if !is_ssml_tag_name(&text[name_start..p]) {
                return None;
            }
            if p < close && !matches!(bytes[p], b'/' | b' ' | b'\t' | b'\n' | b'\r') {
                return None;
            }
            Some(close + 1)
        }
        TagPreset::AngleTags => {
            if bytes[pos] != b'<' {
                return None;
            }
            let close = pos + 1 + text[pos + 1..].find('>')?;
            if close - pos > 96 || text[pos + 1..close].contains('<') {
                return None;
            }
            let mut p = pos + 1;
            if p < close && bytes[p] == b'/' {
                p += 1;
            }
            if p >= close || !bytes[p].is_ascii_alphabetic() {
                return None;
            }
            let name_start = p;
            while p < close
                && (bytes[p].is_ascii_alphanumeric() || bytes[p] == b'_' || bytes[p] == b'-')
            {
                p += 1;
            }
            if p - name_start > 31 {
                return None;
            }
            if p < close && !matches!(bytes[p], b'/' | b' ' | b'\t' | b'=') {
                return None;
            }
            Some(close + 1)
        }
        TagPreset::Bracketed => {
            if bytes[pos] != b'[' {
                return None;
            }
            let close = pos + 1 + text[pos + 1..].find(']')?;
            let inner = &bytes[pos + 1..close];
            if inner.is_empty() || inner.len() > 82 || !inner[0].is_ascii_alphabetic() {
                return None;
            }
            let mut p = 1usize;
            while p < inner.len()
                && p <= 40
                && (inner[p].is_ascii_alphanumeric()
                    || matches!(inner[p], b'_' | b'-' | b' '))
            {
                p += 1;
            }
            if p < inner.len() {
                if inner[p] != b'=' || inner.len() - (p + 1) == 0 || inner.len() - (p + 1) > 40 {
                    return None;
                }
                if inner[p + 1..].contains(&b'[') {
                    return None;
                }
            }
            Some(close + 1)
        }
        TagPreset::Parenthesized => {
            if bytes[pos] != b'(' {
                return None;
            }
            let close = pos + 1 + text[pos + 1..].find(')')?;
            let inner = &text[pos + 1..close];
            if inner.len() < 2 || inner.len() > 76 || !inner.as_bytes()[0].is_ascii_alphabetic() {
                return None;
            }
            if let Some(rest) = inner.strip_prefix("pause") {
                let rest = rest
                    .strip_prefix('=')
                    .or_else(|| rest.strip_prefix(' ').map(str::trim_start));
                if let Some(val) = rest {
                    let num = val.strip_suffix("ms").or_else(|| val.strip_suffix('s'));
                    if let Some(num) = num {
                        if !num.is_empty()
                            && num.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                            && num.bytes().filter(|&b| b == b'.').count() <= 1
                        {
                            return Some(close + 1);
                        }
                    }
                }
            }
            let mut words = 0usize;
            for w in inner.split_whitespace() {
                words += 1;
                if words > 3
                    || w.len() < 2
                    || w.len() > 25
                    || !w.as_bytes()[0].is_ascii_alphabetic()
                    || !w.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')
                {
                    return None;
                }
            }
            (words >= 1).then_some(close + 1)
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
        let mut out = String::with_capacity(text.len());
        let mut i = 0usize;
        while i < text.len() {
            if let Some(end) = match_inline_ipa_at(text, i) {
                let sentinel = self.push(StashedItem::Literal(text[i..end].to_string()));
                out.push_str(&sentinel);
                i = end;
                continue;
            }
            let ch = text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    pub(crate) fn stash_preset(&mut self, text: &str, preset: TagPreset, mode: TagMode) -> String {
        let trigger = match preset {
            TagPreset::Ssml | TagPreset::AngleTags => b'<',
            TagPreset::Bracketed => b'[',
            TagPreset::Parenthesized => b'(',
        };
        if mode == TagMode::Text || !text.as_bytes().contains(&trigger) {
            return text.to_string();
        }
        let bytes = text.as_bytes();
        let n = bytes.len();
        let mut out = String::with_capacity(n);
        let mut i = 0usize;
        while i < n {
            if bytes[i] == trigger {
                if let Some(end) = match_preset_at(text, i, preset) {
                    match mode {
                        TagMode::Preserve => {
                            let sentinel =
                                self.push(StashedItem::Literal(text[i..end].to_string()));
                            out.push_str(&sentinel);
                        }
                        TagMode::Text => unreachable!("handled above"),
                        TagMode::Strip => {
                            let after_ch = text[end..].chars().next();
                            let prev_ch = out.chars().next_back();
                            let is_closing_punct = after_ch.is_some_and(|c| {
                                matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | ')' | ']' | '}')
                            });
                            if is_closing_punct {
                                let trimmed = out.trim_end_matches([' ', '\t']).len();
                                out.truncate(trimmed);
                            } else if prev_ch.is_some_and(|c| !c.is_whitespace())
                                && after_ch.is_some_and(|c| !c.is_whitespace())
                            {
                                out.push(' ');
                            }
                        }
                    }
                    i = end;
                    continue;
                }
            }
            let ch = text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    pub(crate) fn stash_regex(&mut self, text: &str, re: &Regex) -> String {
        re.replace_all(text, |c: &Captures| {
            self.push(StashedItem::Literal(c[0].to_string()))
        })
        .into_owned()
    }

    /// Stash all lexicon overrides (longest-first, word-boundary-safe, never touching existing sentinels).
    pub(crate) fn stash_lexicon(&mut self, mut text: String, lexicon: &Lexicon) -> String {
        for entry in &lexicon.entries {
            text = replace_lexicon_entry(&text, entry, self);
        }
        text
    }

    /// Restore all stashed items into a flat normalized string in a single O(N) pass.
    pub(crate) fn restore_string(self, text: String, ipa_format: &IpaFormat) -> String {
        if self.items.is_empty() || !text.contains('\u{E000}') {
            return collapse_ws(&text);
        }
        let mut out = String::with_capacity(text.len() + self.items.len() * 16);
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\u{E000}' {
                let mut nibs = [0u32; 4];
                let mut ok = true;
                for slot in &mut nibs {
                    match chars.peek().copied() {
                        Some(nc) if ('\u{E010}'..='\u{E01F}').contains(&nc) => {
                            *slot = (nc as u32) - 0xE010;
                            chars.next();
                        }
                        _ => {
                            ok = false;
                            break;
                        }
                    }
                }
                if ok && chars.peek() == Some(&'\u{E001}') {
                    chars.next();
                    let idx =
                        ((nibs[0] << 12) | (nibs[1] << 8) | (nibs[2] << 4) | nibs[3]) as usize;
                    if let Some((_, item)) = self.items.get(idx) {
                        match item {
                            StashedItem::Literal(raw) => out.push_str(raw),
                            StashedItem::Phoneme { text: word, ipa } => {
                                out.push_str(&ipa_format.format(word, ipa));
                            }
                        }
                        continue;
                    }
                }
            }
            out.push(c);
        }
        collapse_ws(&out)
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

    if entry.term_lower.is_ascii() {
        let target = entry.term_lower.as_bytes();
        let tlen = target.len();
        let bytes = text.as_bytes();
        let n = bytes.len();
        let mut i = 0usize;
        let mut last = 0usize;
        while i < n {
            if bytes[i] == 0xEE && i + 2 < n && bytes[i + 1] == 0x80 {
                if bytes[i + 2] == 0x80 {
                    inside_sentinel = true;
                    i += 3;
                    continue;
                } else if bytes[i + 2] == 0x81 {
                    inside_sentinel = false;
                    i += 3;
                    continue;
                }
            }
            if !inside_sentinel
                && i + tlen <= n
                && bytes[i].to_ascii_lowercase() == target[0]
                && bytes[i..i + tlen].eq_ignore_ascii_case(target)
                && boundary_ok(text, i, i + tlen, &entry.term)
            {
                out.push_str(&text[last..i]);
                out.push_str(&stash_pronunciation(entry, &text[i..i + tlen], stash));
                i += tlen;
                last = i;
                continue;
            }
            let ch = text[i..].chars().next().unwrap();
            i += ch.len_utf8();
        }
        out.push_str(&text[last..]);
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
