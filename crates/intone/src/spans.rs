//! Which part of the original text each piece of normalized text came from.
//!
//! Every language normalizer is a chain of rewrites that doesn't record what it changed, so spans
//! are worked out afterwards. Unchanged words match directly. Around a changed word the normalizer
//! itself is the judge: if normalizing the text left and right of a gap separately gives the same
//! result as normalizing it whole, the gap is a true boundary. Words with no provable boundary
//! between them ("$42 million", said "forty-two million dollars") share one span.

use crate::chunking::{sentence_ends, Chunk};
use crate::markup::{match_inline_ipa_at, TagMode, Tags};
use std::ops::Range;
use unicode_normalization::char::is_combining_mark;

/// Part of the original text and the normalized text that says it.
///
/// Usually one word, but words that only make sense together share a span, such as `$42 million` →
/// `forty-two million dollars`. Punctuation at the edges is left out.
///
/// Offsets are UTF-8 byte offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    /// The original text, `input[raw_start..raw_end]`.
    pub raw: String,
    pub raw_start: usize,
    pub raw_end: usize,
    pub norm_start: usize,
    pub norm_end: usize,
}

/// Output of [`normalize_with_spans`](crate::normalize_with_spans).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Normalized {
    /// The same text [`normalize`](crate::normalize) returns.
    pub text: String,
    /// In order, never overlapping, and covering every word of `text` except kept tags such as
    /// `[laughs]`.
    pub spans: Vec<Span>,
}

/// Longest stretch of text to normalize at once while looking for boundaries, in tokens.
const MAX_WINDOW: usize = 60;
/// Tokens before a change to include, since they can affect how it's read ("el 5" vs. "5").
const CONTEXT: usize = 12;

#[derive(Debug)]
struct Token {
    start: usize,
    end: usize,
    is_tag: bool,
    /// A sentence or line ends after this token.
    ends_sentence: bool,
}

/// Raw tokens and the normalized text that says them.
#[derive(Debug, Clone)]
struct Pair {
    tokens: Range<usize>,
    norm: Range<usize>,
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3005 | 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF
        | 0x20000..=0x3FFFF)
}

fn is_katakana(c: char) -> bool {
    matches!(c, '\u{30A1}'..='\u{30FF}')
}

/// Letters of Thai, Lao, Khmer, and Burmese, which don't put spaces between words either.
fn is_unspaced_letter(c: char) -> bool {
    matches!(c as u32, 0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF)
        && !c.is_numeric()
        && c != '฿'
}

fn opens(c: char) -> bool {
    "([{«“‘„「『（【《¿¡\"'".contains(c)
}

fn closes(c: char) -> bool {
    ")]}»”’」』）】》\"'".contains(c)
}

fn is_punctuation(c: char) -> bool {
    opens(c) || closes(c) || "-–—―−_*.,;:!?…、。，！？；：،؛؟।॥۔".contains(c)
}

/// Whether two neighboring characters belong to the same token.
fn joined(left: char, right: char) -> bool {
    if left.is_whitespace() || right.is_whitespace() {
        return false;
    }
    if "、。，！？；：—…".contains(left) {
        return is_punctuation(right) && (closes(right) || !opens(right));
    }
    if is_combining_mark(right) || is_punctuation(right) || opens(left) {
        return true;
    }
    if is_cjk(left) || is_cjk(right) {
        return right == 'ー' || (is_katakana(left) && is_katakana(right));
    }
    is_unspaced_letter(left) == is_unspaced_letter(right)
}

fn tokenize(text: &str, tags: &Tags) -> Vec<Token> {
    let mut tokens: Vec<Token> = Vec::new();
    let mut prev = ' ';
    let mut pos = 0;
    let mut add = |start: usize, end: usize, is_tag: bool, join: bool| match tokens.last_mut() {
        Some(last) if join && last.end == start && !last.is_tag => last.end = end,
        _ => tokens.push(Token {
            start,
            end,
            is_tag,
            ends_sentence: false,
        }),
    };
    while let Some(c) = text[pos..].chars().next() {
        let start = pos;
        if let Some(end) = match_inline_ipa_at(text, pos) {
            pos = end;
            add(start, pos, false, joined(prev, c));
            prev = ')';
        } else if let Some((end, mode)) = tags.match_at(text, pos) {
            pos = end;
            if mode == TagMode::Preserve {
                add(start, pos, true, false);
            }
            prev = ' ';
        } else {
            pos += c.len_utf8();
            if !c.is_whitespace() {
                add(start, pos, false, joined(prev, c));
            }
            prev = c;
        }
    }

    let mut ends = sentence_ends(text, &[]).into_iter().peekable();
    for i in 0..tokens.len() {
        let next_start = tokens.get(i + 1).map_or(text.len(), |t| t.start);
        let token = &mut tokens[i];
        token.ends_sentence = text[token.end..next_start].contains('\n');
        while ends.next_if(|&end| end <= next_start).is_some() {
            token.ends_sentence = true;
        }
    }
    tokens
}

fn has_word(text: &str) -> bool {
    text.contains(char::is_alphanumeric)
}

fn has_digit(text: &str) -> bool {
    text.contains(char::is_numeric)
}

fn squeezed(text: &str) -> impl DoubleEndedIterator<Item = char> + '_ {
    text.chars().filter(|c| !c.is_whitespace())
}

/// If `text` starts with `prefix` apart from whitespace, return where that ends.
fn after_prefix(text: &str, prefix: &str) -> Option<usize> {
    let mut chars = text.char_indices().filter(|(_, c)| !c.is_whitespace());
    let mut end = 0;
    for want in squeezed(prefix) {
        let (at, c) = chars.next()?;
        if c != want {
            return None;
        }
        end = at + c.len_utf8();
    }
    Some(end)
}

/// If `text` ends with `suffix` apart from whitespace, return where that starts.
fn before_suffix(text: &str, suffix: &str) -> Option<usize> {
    let mut chars = text.char_indices().rev().filter(|(_, c)| !c.is_whitespace());
    let mut start = text.len();
    for want in squeezed(suffix).rev() {
        let (at, c) = chars.next()?;
        if c != want {
            return None;
        }
        start = at;
    }
    Some(start)
}

struct Aligner<'a> {
    raw: &'a str,
    norm: &'a str,
    tokens: Vec<Token>,
    normalize: &'a dyn Fn(&str) -> String,
    clean: &'a dyn Fn(&str) -> String,
}

impl Aligner<'_> {
    fn raw_text(&self, tokens: Range<usize>) -> &str {
        if tokens.is_empty() {
            return "";
        }
        &self.raw[self.tokens[tokens.start].start..self.tokens[tokens.end - 1].end]
    }

    fn normalized(&self, tokens: Range<usize>) -> String {
        (self.normalize)(self.raw_text(tokens))
    }

    fn skip_space(&self, pos: usize) -> usize {
        self.norm.len() - self.norm[pos..].trim_start().len()
    }

    /// Whether a word can start at `pos` in the normalized text.
    fn is_boundary(&self, pos: usize) -> bool {
        let mut after = self.norm[pos..].chars();
        let (Some(left), Some(right)) = (self.norm[..pos].chars().next_back(), after.next()) else {
            return true;
        };
        // "word," is a word and a comma, but "3.5" is one number. Thai words just touch.
        !joined(left, right)
            || (is_unspaced_letter(left) && !is_combining_mark(right))
            || (is_punctuation(right) && !after.next().is_some_and(char::is_alphanumeric))
    }

    fn cleaned(&self, token: usize) -> String {
        let text = self.raw_text(token..token + 1);
        if text.is_ascii() {
            text.to_string()
        } else {
            (self.clean)(text)
        }
    }

    /// If `token` is unchanged at the start of `norm`, return where it ends.
    fn unchanged_at_start(&self, token: usize, norm: &Range<usize>) -> Option<usize> {
        let text = self.cleaned(token);
        let end = norm.start + text.len();
        (!text.is_empty()
            && self.norm[norm.clone()].starts_with(&text)
            && (end == norm.end || self.is_boundary(end)))
        .then_some(end)
    }

    fn unchanged_at_end(&self, token: usize, norm: &Range<usize>) -> Option<usize> {
        let text = self.cleaned(token);
        (!text.is_empty() && self.norm[norm.clone()].ends_with(&text))
            .then(|| norm.end - text.len())
            .filter(|&start| start == norm.start || self.is_boundary(start))
    }

    fn align(&self) -> Vec<Pair> {
        let count = self.tokens.len();
        let mut pairs: Vec<Pair> = Vec::new();
        let mut previous_window = (0, 0);
        let (mut i, mut at) = (0, 0);
        while i < count {
            if let Some(end) = self.unchanged_at_start(i, &(at..self.norm.len())) {
                pairs.push(Pair {
                    tokens: i..i + 1,
                    norm: at..end,
                });
                i += 1;
                at = self.skip_space(end);
                continue;
            }

            // Something changed here. Find a stretch around it that normalizes to the same thing
            // on its own, starting a little earlier in the sentence for context.
            let mut start = (i, at);
            for pair in pairs.iter().rev() {
                let before = pair.tokens.end - 1;
                if i - pair.tokens.start > CONTEXT || self.tokens[before].ends_sentence {
                    break;
                }
                start = (pair.tokens.start, pair.norm.start);
            }
            let window = self
                .find_window(start, i)
                .map(|(end, norm_end)| (start, end, norm_end))
                .or_else(|| {
                    // The previous stretch may have ended too early.
                    let start = previous_window;
                    let (end, norm_end) = self.find_window(start, i)?;
                    Some((start, end, norm_end))
                });
            let (start, end, norm_end) =
                window.unwrap_or_else(|| {
                    let (end, norm_end) = self.next_match(i, at);
                    ((i, at), end, norm_end)
                });
            pairs.truncate(pairs.partition_point(|p| p.tokens.start < start.0));
            self.split_window(start.0..end, start.1..norm_end, &mut pairs);
            previous_window = start;
            i = end;
            at = self.skip_space(norm_end);
        }
        pairs
    }

    /// Find an end after token `i` where the text from `start` normalizes to what's in the output.
    fn find_window(&self, start: (usize, usize), i: usize) -> Option<(usize, usize)> {
        let count = self.tokens.len();
        if i - start.0 > 2 * MAX_WINDOW {
            return None;
        }
        let plain = |t: usize| {
            let text = self.raw_text(t..t + 1);
            text.chars().all(|c| c.is_alphabetic() || is_combining_mark(c))
        };
        let mut ends = (i + 1..count)
            .filter(|&end| {
                self.tokens[end - 1].ends_sentence
                    // No sentence end in sight: stop between two ordinary words.
                    || (end >= i + MAX_WINDOW / 2 && plain(end - 1) && plain(end))
                    || end == i + MAX_WINDOW
            })
            .take_while(|&end| end <= i + 2 * MAX_WINDOW)
            .take(4)
            .collect::<Vec<_>>();
        if count <= i + 2 * MAX_WINDOW {
            ends.push(count);
        }
        ends.into_iter().find_map(|end| {
            let expected = self.normalized(start.0..end);
            let norm_end = start.1 + after_prefix(&self.norm[start.1..], &expected)?;
            let fits = if end == count {
                self.norm[norm_end..].trim().is_empty()
            } else {
                self.is_boundary(norm_end)
            };
            fits.then_some((end, norm_end))
        })
    }

    /// Skip ahead to where three tokens in a row are unchanged.
    fn next_match(&self, i: usize, at: usize) -> (usize, usize) {
        let count = self.tokens.len();
        let mut limit = (at + 4_000).min(self.norm.len());
        while !self.norm.is_char_boundary(limit) {
            limit -= 1;
        }
        for next in i + 1..count.saturating_sub(2).min(i + 4 * MAX_WINDOW) {
            let first = self.cleaned(next);
            if first.is_empty() {
                continue;
            }
            for (offset, _) in self.norm[at..limit].match_indices(&first) {
                let start = at + offset;
                let mut pos = start;
                let matches = self.is_boundary(start)
                    && (next..next + 3).all(|t| {
                        match self.unchanged_at_start(t, &(pos..self.norm.len())) {
                            Some(end) => {
                                pos = self.skip_space(end);
                                true
                            }
                            None => false,
                        }
                    });
                if matches {
                    return (next, start);
                }
            }
        }
        (count, self.norm.len())
    }

    /// Split a stretch of text at every boundary that can be proven.
    fn split_window(&self, tokens: Range<usize>, norm: Range<usize>, pairs: &mut Vec<Pair>) {
        let (_, changed, _) = self.trim_unchanged(tokens.clone(), norm.clone());
        if changed.tokens.len() > 1 && tokens.len() <= 4 * MAX_WINDOW {
            let whole = &self.norm[norm.clone()];
            let length = squeezed(whole).count();
            // Start from the middle, so that the pieces left to look at shrink quickly.
            let middle = (changed.tokens.start + changed.tokens.end) / 2;
            let mut cuts: Vec<usize> = (changed.tokens.start + 1..changed.tokens.end).collect();
            cuts.sort_by_key(|cut| cut.abs_diff(middle));
            for cut in cuts {
                let left = self.normalized(tokens.start..cut);
                let right = self.normalized(cut..tokens.end);
                if squeezed(&left).count() + squeezed(&right).count() != length
                    || before_suffix(whole, &right).is_none()
                {
                    continue;
                }
                let Some(end) = after_prefix(whole, &left).map(|end| norm.start + end) else {
                    continue;
                };
                self.split_window(tokens.start..cut, norm.start..end, pairs);
                let start = self.skip_space(end).min(norm.end);
                self.split_window(cut..tokens.end, start..norm.end, pairs);
                return;
            }
        }
        self.split_group(tokens, norm, pairs);
    }

    /// Peel unchanged tokens off both ends.
    fn trim_unchanged(&self, tokens: Range<usize>, norm: Range<usize>) -> (Vec<Pair>, Pair, Vec<Pair>) {
        let (mut tokens, mut norm) = (tokens, norm);
        let mut head = Vec::new();
        while !tokens.is_empty() {
            let Some(end) = self.unchanged_at_start(tokens.start, &norm) else {
                break;
            };
            head.push(Pair {
                tokens: tokens.start..tokens.start + 1,
                norm: norm.start..end,
            });
            tokens.start += 1;
            norm.start = self.skip_space(end).min(norm.end);
        }
        let mut tail = Vec::new();
        while !tokens.is_empty() {
            let Some(start) = self.unchanged_at_end(tokens.end - 1, &norm) else {
                break;
            };
            tail.push(Pair {
                tokens: tokens.end - 1..tokens.end,
                norm: start..norm.end,
            });
            tokens.end -= 1;
            norm.end = norm.start + self.norm[norm.start..start].trim_end().len();
        }
        tail.reverse();
        (head, Pair { tokens, norm }, tail)
    }

    /// Split tokens between two proven boundaries as far as is safe.
    fn split_group(&self, tokens: Range<usize>, norm: Range<usize>, pairs: &mut Vec<Pair>) {
        let (head, changed, tail) = self.trim_unchanged(tokens, norm);
        let Pair {
            mut tokens,
            mut norm,
        } = changed;
        pairs.extend(head);
        // Peel off tokens that are said here just as they are on their own ("42 руб." → "сорок два"
        // + "рубля"), except inside a number ("2 000 €" isn't "two" + "thousand euros").
        let inside_number = |left: usize| {
            has_digit(self.raw_text(left..left + 1)) && has_digit(self.raw_text(left + 1..left + 2))
        };
        while tokens.len() > 1 && !inside_number(tokens.start) {
            let first = tokens.start..tokens.start + 1;
            let Some(len) =
                after_prefix(&self.norm[norm.clone()], &self.normalized(first.clone()))
            else {
                break;
            };
            let end = norm.start + len;
            if len > 0 && !(self.is_boundary(end) && has_word(&self.norm[end..norm.end])) {
                break;
            }
            pairs.push(Pair {
                tokens: first,
                norm: norm.start..end,
            });
            tokens.start += 1;
            norm.start = self.skip_space(end).min(norm.end);
        }
        let mut peeled = Vec::new();
        while tokens.len() > 1 && !inside_number(tokens.end - 2) {
            let last = tokens.end - 1..tokens.end;
            let Some(at) =
                before_suffix(&self.norm[norm.clone()], &self.normalized(last.clone()))
            else {
                break;
            };
            let start = norm.start + at;
            if start < norm.end
                && !(self.is_boundary(start) && has_word(&self.norm[norm.start..start]))
            {
                break;
            }
            peeled.push(Pair {
                tokens: last,
                norm: start..norm.end,
            });
            tokens.end -= 1;
            norm.end = norm.start + self.norm[norm.start..start].trim_end().len();
        }
        pairs.push(Pair { tokens, norm });
        pairs.extend(peeled.into_iter().rev());
        pairs.extend(tail);
    }

    fn spans(&self) -> Vec<Span> {
        let mut pairs = self.align();
        pairs.retain(|p| !p.tokens.is_empty() && has_word(&self.norm[p.norm.clone()]));
        if pairs.is_empty() && !self.tokens.is_empty() {
            pairs.push(Pair {
                tokens: 0..self.tokens.len(),
                norm: 0..0,
            });
        }
        // Give words that ended up between pairs to the one before.
        for i in 0..pairs.len() {
            let next = pairs.get(i + 1).map_or(self.norm.len(), |p| p.norm.start);
            if has_word(&self.norm[pairs[i].norm.end..next]) {
                pairs[i].norm.end = next;
            }
        }
        if let Some(first) = pairs.first_mut() {
            if has_word(&self.norm[..first.norm.start]) {
                first.norm.start = 0;
            }
        }
        pairs.iter().filter_map(|pair| self.span(pair)).collect()
    }

    fn span(&self, pair: &Pair) -> Option<Span> {
        let norm = trim(self.norm, pair.norm.clone(), None, &|_| false);
        if !has_word(&self.norm[norm.clone()]) {
            return None;
        }
        // Emojis and stray punctuation at the edges aren't what is being said.
        let silent = |t: usize| {
            !has_word(self.raw_text(t..t + 1))
                && self.normalized(t..t + 1).chars().all(is_punctuation)
        };
        let mut tokens = pair.tokens.clone();
        while tokens.len() > 1 && silent(tokens.start) {
            tokens.start += 1;
        }
        while tokens.len() > 1 && silent(tokens.end - 1) {
            tokens.end -= 1;
        }
        let said = &self.norm[pair.norm.clone()];
        if tokens.len() == 1
            && self.tokens[tokens.start].is_tag
            && said == self.raw_text(tokens.clone())
        {
            return None;
        }
        let range = self.tokens[tokens.start].start..self.tokens[tokens.end - 1].end;
        let changed = said != self.raw_text(tokens);
        // Emojis and invisible characters, which cleanup removes.
        let removed = |c: char| {
            changed
                && !c.is_ascii()
                && !c.is_alphanumeric()
                && (matches!(c, '\u{200c}' | '\u{200d}')
                    || (self.clean)(c.encode_utf8(&mut [0; 4])).is_empty())
        };
        let raw = trim(self.raw, range, changed.then_some(said), &removed);
        Some(Span {
            raw: String::new(),
            raw_start: raw.start,
            raw_end: raw.end,
            norm_start: norm.start,
            norm_end: norm.end,
        })
    }
}

/// Leave out punctuation around a word, but not what is part of it: `$5`, `-3`, `U.S.`, `f(x)`, and
/// the dot of an abbreviation or ordinal, which is gone from how it is `said`. Also leaves out
/// what is `removed`.
fn trim(
    text: &str,
    range: Range<usize>,
    said: Option<&str>,
    removed: &dyn Fn(char) -> bool,
) -> Range<usize> {
    let part_of_any = |c: char| !c.is_whitespace() && !is_punctuation(c) && !removed(c);
    let (mut start, mut end) = (range.start, range.end);
    while let Some(c) = text[start..end].chars().next_back() {
        let rest = &text[start..end - c.len_utf8()];
        let opener = match c {
            ')' => Some('('),
            ']' => Some('['),
            '}' => Some('{'),
            _ => None,
        };
        let part_of_word = match (c, opener) {
            (_, Some(opener)) => rest.rfind(opener).is_some_and(|at| at > 0),
            ('.', _) => {
                let word = rest.rsplit(char::is_whitespace).next().unwrap_or(rest);
                let letter = word.ends_with(char::is_alphabetic);
                (letter && word.contains('.'))
                    || (word.ends_with(char::is_alphanumeric)
                        && said.is_some_and(|said| !said.trim_end().ends_with('.')))
            }
            _ => false,
        };
        if part_of_word || part_of_any(c) {
            break;
        }
        end -= c.len_utf8();
    }
    while let Some(c) = text[start..end].chars().next() {
        let rest = &text[start + c.len_utf8()..end];
        let closer = match c {
            '(' => Some(')'),
            '[' => Some(']'),
            '{' => Some('}'),
            _ => None,
        };
        let part_of_word = match (c, closer) {
            (_, Some(closer)) => rest.contains(closer),
            ('.' | '-' | '−', _) => {
                rest.starts_with(|c: char| c.is_numeric() || "$€£¥₹₽₩".contains(c))
            }
            _ => false,
        };
        if part_of_word || part_of_any(c) {
            break;
        }
        start += c.len_utf8();
    }
    if start < end {
        start..end
    } else {
        range
    }
}

/// Work out the spans of `norm`, which is `normalize(raw)`. [`Span::raw`] is left empty.
pub(crate) fn align(
    raw: &str,
    norm: &str,
    tags: &Tags,
    normalize: &dyn Fn(&str) -> String,
    clean: &dyn Fn(&str) -> String,
) -> Vec<Span> {
    Aligner {
        raw,
        norm,
        tokens: tokenize(raw, tags),
        normalize,
        clean,
    }
    .spans()
}

/// Hand out the spans of `norm` to the chunks it was split into.
pub(crate) fn distribute(spans: &[Span], norm: &str, chunks: &mut [Chunk]) {
    // Chunks hold the same characters in the same order and differ only in whitespace.
    let mut chars = norm.char_indices().filter(|(_, c)| !c.is_whitespace());
    let mut first = 0;
    for chunk in chunks {
        let positions: Vec<(usize, usize)> = chunk
            .text
            .char_indices()
            .filter(|(_, c)| !c.is_whitespace())
            .zip(&mut chars)
            .map(|((in_chunk, _), (in_norm, _))| (in_norm, in_chunk))
            .collect();
        let (Some(&(chunk_start, _)), Some(&(chunk_last, _))) = (positions.first(), positions.last())
        else {
            continue;
        };
        while first < spans.len() && spans[first].norm_end <= chunk_start {
            first += 1;
        }
        for whole in spans[first..].iter().take_while(|s| s.norm_start <= chunk_last) {
            let from = positions.partition_point(|p| p.0 < whole.norm_start);
            let to = positions.partition_point(|p| p.0 < whole.norm_end);
            let ((cut_start, norm_start), (cut_last, last)) = (positions[from], positions[to - 1]);
            let char_len = chunk.text[last..].chars().next().map_or(0, char::len_utf8);
            let mut span = Span {
                norm_start,
                norm_end: last + char_len,
                ..whole.clone()
            };
            // Text that wasn't changed can be cut exactly where the chunk is.
            if whole.raw == norm[whole.norm_start..whole.norm_end] {
                let cut = cut_start - whole.norm_start..cut_last + char_len - whole.norm_start;
                span.raw = whole.raw[cut.clone()].to_string();
                span.raw_end = whole.raw_start + cut.end;
                span.raw_start += cut.start;
            }
            chunk.spans.push(span);
        }
    }
}

/// Converts UTF-8 byte offsets into the units another language indexes strings by.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct Offsets {
    text: String,
    width: fn(char) -> usize,
    byte: usize,
    unit: usize,
}

impl Offsets {
    pub fn new(text: impl Into<String>, width: fn(char) -> usize) -> Self {
        Self {
            text: text.into(),
            width,
            byte: 0,
            unit: 0,
        }
    }

    pub fn push(&mut self, text: &str) {
        self.text.push_str(text);
    }

    /// Fast when called with offsets close to the last one.
    pub fn get(&mut self, byte: usize) -> usize {
        let width = |s: &str| s.chars().map(self.width).sum::<usize>();
        if byte >= self.byte {
            self.unit += width(&self.text[self.byte..byte]);
        } else {
            self.unit -= width(&self.text[byte..self.byte]);
        }
        self.byte = byte;
        self.unit
    }
}
