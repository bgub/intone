//! Multilingual abbreviation-, quote-, conjunction-, and markup-aware sentence and clause chunking for TTS.

use crate::spans::Span;
use std::ops::Range;

/// Pause / boundary strength after an emitted [`Chunk`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakKind {
    None,
    Clause,
    Sentence,
    Paragraph,
}

impl BreakKind {
    /// Return the lowercase string name (`"none"`, `"clause"`, `"sentence"`, `"paragraph"`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Clause => "clause",
            Self::Sentence => "sentence",
            Self::Paragraph => "paragraph",
        }
    }
}

/// A single TTS synthesis chunk paired with its trailing prosodic break hint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub text: String,
    pub break_after: BreakKind,
    /// Which part of the input each word of `text` came from, if [`ChunkConfig::spans`] is set.
    ///
    /// `raw` offsets count from the start of the whole input (or stream) and `norm` offsets from
    /// the start of this chunk. A word split between chunks is split here too, unless it was
    /// rewritten: then each chunk has all of its `raw`.
    pub spans: Vec<Span>,
}

/// Chunk sizes for [`chunk`](crate::chunk) and [`StreamChunker`](crate::StreamChunker).
///
/// A plain number works wherever a config is expected and sets `max_chars`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkConfig {
    /// Longest chunk, measured with [`spoken_len`]: characters, with CJK syllables counting 2.5×.
    /// Never undercounts, so it also holds as a plain character limit. Default: `280`.
    pub max_chars: usize,
    /// Merge sentences in the same paragraph until a chunk is at least this long.
    ///
    /// Several values form a ramp: the first applies to chunk 1, the second to chunk 2, and the
    /// last to all later chunks. Set it to `max_chars` to pack chunks as full as possible.
    /// Default: `None`, meaning `[0]` (one sentence per chunk) for [`chunk`](crate::chunk) and
    /// `[20, 60, 120]` for [`StreamChunker`](crate::StreamChunker), where a short first chunk
    /// gets audio started sooner.
    pub min_chars: Option<Vec<usize>>,
    /// Extra abbreviations that don't end a sentence (e.g. `["Art.", "q.d.", "ст."]`).
    pub abbreviations: Vec<String>,
    /// Fill in [`Chunk::spans`], for highlighting and subtitles. Default: `false`.
    pub spans: bool,
}

impl Default for ChunkConfig {
    fn default() -> Self {
        Self {
            max_chars: 280,
            min_chars: None,
            abbreviations: Vec::new(),
            spans: false,
        }
    }
}

impl From<usize> for ChunkConfig {
    fn from(max_chars: usize) -> Self {
        Self {
            max_chars,
            ..Self::default()
        }
    }
}

/// Minimum length for the chunk at `index` in a `min_chars` ramp.
pub(crate) fn ramp_at(ramp: &[usize], index: usize) -> usize {
    ramp.get(index).or(ramp.last()).copied().unwrap_or(0)
}

#[inline]
fn is_cjk_syllable(c: char) -> bool {
    matches!(
        c as u32,
        0x3040..=0x30FF // Hiragana + Katakana
        | 0x3400..=0x4DBF // CJK Ext A
        | 0x4E00..=0x9FFF // CJK Unified Ideographs
        | 0xAC00..=0xD7AF // Hangul Syllables
        | 0xF900..=0xFAFF // CJK Compatibility Ideographs
    )
}

/// Script-weighted spoken length where each CJK/Hangul syllable counts as `2.5` Latin chars
/// (exact integer arithmetic: `ceil((cjk * 5 + other * 2) / 2)`).
///
/// For pure Latin/Cyrillic/etc. text, `spoken_len(s) == s.chars().count()`.
pub fn spoken_len(text: &str) -> usize {
    let mut doubled = 0usize;
    for c in text.chars() {
        doubled += if is_cjk_syllable(c) { 5 } else { 2 };
    }
    doubled.div_ceil(2)
}

/// O(N) tracker for inline `<...>` tags, `[...]` audio tags, and `[word](/ipa/)` phoneme spans.
#[derive(Default)]
pub(crate) struct MarkupTracker {
    angle: usize,
    bracket: usize,
    in_phoneme_parens: bool,
}

impl MarkupTracker {
    pub(crate) fn advance_span(&mut self, bytes: &[u8], start: usize, end: usize) {
        for i in start..end {
            match bytes[i] {
                b'<' => self.angle += 1,
                b'>' => self.angle = self.angle.saturating_sub(1),
                b'[' => self.bracket += 1,
                b']' => {
                    self.bracket = self.bracket.saturating_sub(1);
                    if i + 2 < bytes.len() && bytes[i + 1] == b'(' && bytes[i + 2] == b'/' {
                        self.in_phoneme_parens = true;
                    }
                }
                b')' if self.in_phoneme_parens => self.in_phoneme_parens = false,
                _ => {}
            }
        }
    }

    #[inline]
    pub(crate) fn inside(&self) -> bool {
        self.angle > 0 || self.bracket > 0 || self.in_phoneme_parens
    }
}

/// Where the paragraphs of `text` are. Blank lines (`\n\s*\n`) separate them.
pub(crate) fn paragraph_ranges(text: &str) -> Vec<Range<usize>> {
    let mut paragraphs: Vec<Range<usize>> = Vec::new();
    let mut in_paragraph = false;
    let mut next = 0;
    for line in text.split_inclusive('\n') {
        let start = next + (line.len() - line.trim_start().len());
        next += line.len();
        if line.trim().is_empty() {
            in_paragraph = false;
            continue;
        }
        let end = start + line.trim().len();
        match paragraphs.last_mut() {
            Some(last) if in_paragraph => last.end = end,
            _ => paragraphs.push(start..end),
        }
        in_paragraph = true;
    }
    paragraphs
}

/// Join the soft-wrapped lines of one paragraph with spaces.
pub(crate) fn unwrap_lines(paragraph: &str) -> String {
    paragraph.lines().map(str::trim).collect::<Vec<_>>().join(" ")
}

const CLOSING_QUOTES: &[char] = &['”', '’', '」', '』', '»', '"', '\'', ')', ']'];

#[inline]
pub(crate) fn is_clause_boundary(c: char, rest: &str) -> bool {
    "、，؛".contains(c) || (rest.starts_with(char::is_whitespace) && ";:,—–".contains(c))
}

#[inline]
pub(crate) fn trailing_break(s: &str, default: BreakKind) -> BreakKind {
    if ends_sentence(s) {
        BreakKind::Sentence
    } else if ends_clause(s) {
        BreakKind::Clause
    } else {
        default
    }
}

#[inline]
fn last_token_before_dot(span: &str) -> &str {
    let Some(body) = span.strip_suffix('.') else {
        return "";
    };
    body.rsplit(|c: char| c.is_whitespace() || matches!(c, '(' | '[' | '"' | '“' | '‘' | '«'))
        .next()
        .unwrap_or("")
}

#[inline]
fn is_non_term_abbrev(tok: &str) -> bool {
    if tok.len() == 1 && tok.as_bytes()[0].is_ascii_uppercase() {
        return true;
    }
    matches!(
        tok,
        "Mr" | "Mrs" | "Ms" | "Dr" | "Prof" | "Sr" | "St" | "Mt" | "vs" | "No" | "Fig" | "Vol"
            | "Ch" | "Sec" | "pp" | "p" | "e.g" | "i.e" | "Jan" | "Feb" | "Mar" | "Apr" | "Aug"
            | "Sept" | "Sep" | "Oct" | "Nov" | "Dec" | "z.B" | "d.h" | "u.a" | "bzw" | "ca"
            | "Nr" | "Str" | "Mio" | "Mrd" | "Hr" | "Fr" | "M" | "Mme" | "Mlle" | "Ste" | "av"
            | "bd" | "env" | "ex" | "cf" | "Sra" | "Srta" | "Dra" | "Ud" | "Uds" | "pág"
            | "núm" | "Av" | "Sig" | "Dott" | "Ing" | "Avv" | "např" | "tj" | "tzv" | "č"
            | "ul" | "mgr" | "inż" | "np" | "tzn" | "dhr" | "mevr" | "bijv" | "o.a" | "blz"
            | "kr" | "t.ex" | "bl.a" | "г" | "гг" | "ул" | "д" | "кв" | "т.е" | "млн" | "млрд"
            | "тыс" | "грн" | "руб" | "см" | "им"
    )
}

#[inline]
fn is_closable_abbrev(tok: &str) -> bool {
    matches!(
        tok,
        "etc" | "Inc" | "Ltd" | "Co" | "Jr" | "U.S" | "U.K" | "ecc" | "atd" | "itp" | "itd"
            | "osv" | "т.д" | "т.п" | "a.m" | "p.m"
    )
}

fn matches_extra_abbrev(tok: &str, extra_abbrevs: &[String]) -> bool {
    if tok.is_empty() || extra_abbrevs.is_empty() {
        return false;
    }
    extra_abbrevs.iter().any(|raw| {
        let abbrev = raw.trim().trim_end_matches('.');
        !abbrev.is_empty()
            && (tok.eq_ignore_ascii_case(abbrev)
                || (!abbrev.is_ascii() && tok.to_lowercase() == abbrev.to_lowercase()))
    })
}

/// If character `c` at byte index `i` (with byte end `end`) completes a sentence inside
/// `text[span_start..]`, return the byte offset right after any trailing closing quotes.
///
/// When `require_lookahead` is `true` (streaming mode), waits for at least one non-whitespace
/// character after Latin punctuation or after a CJK closing quote before committing to a split.
pub(crate) fn sentence_cut_pos(
    text: &str,
    span_start: usize,
    end: usize,
    c: char,
    require_lookahead: bool,
    extra_abbrevs: &[String],
) -> Option<usize> {
    let rest = &text[end..];
    let after = rest.trim_start_matches(CLOSING_QUOTES);
    let closed_quote = after.len() < rest.len();
    let cut_pos = text.len() - after.len();

    if matches!(c, '。' | '！' | '？' | '؟' | '।' | '۔') {
        if closed_quote {
            match after.chars().next() {
                None if require_lookahead => return None,
                Some('と' | 'っ' | '，' | '、' | '說' | '说' | '道' | '问' | '問') => return None,
                _ => {}
            }
        }
        return Some(cut_pos);
    }

    if !matches!(c, '.' | '!' | '?') || !after.starts_with(char::is_whitespace) {
        return None;
    }

    let next_ch = after.trim_start().chars().next();
    if require_lookahead && next_ch.is_none() {
        return None;
    }
    let next_is_lower = next_ch.is_some_and(char::is_lowercase);
    if closed_quote && next_is_lower {
        return None;
    }
    if c == '.' {
        let span = &text[span_start..end];
        let tok = last_token_before_dot(span);
        // Normalized "3 p.m." reads "three P M.", where "M" isn't someone's initial.
        let spoken_ampm = span.ends_with(" A M.") || span.ends_with(" P M.");
        if (is_non_term_abbrev(tok) && !spoken_ampm)
            || matches_extra_abbrev(tok, extra_abbrevs)
            || (next_is_lower && is_closable_abbrev(tok))
        {
            return None;
        }
    }
    Some(cut_pos)
}

fn sentences<'a>(text: &'a str, extra_abbrevs: &[String]) -> Vec<&'a str> {
    let mut start = 0;
    sentence_ends(text, extra_abbrevs)
        .into_iter()
        .chain([text.len()])
        .map(|end| text[std::mem::replace(&mut start, end)..end].trim())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Where sentences end inside `text`.
pub(crate) fn sentence_ends(text: &str, extra_abbrevs: &[String]) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut tracker = MarkupTracker::default();
    let mut out = Vec::new();
    let mut start = 0;

    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        tracker.advance_span(bytes, i, end);
        if i < start || tracker.inside() {
            continue;
        }
        if let Some(next) = sentence_cut_pos(text, start, end, c, false, extra_abbrevs) {
            out.push(next);
            start = next;
        }
    }
    out
}

fn ends_sentence(s: &str) -> bool {
    s.trim_end_matches(CLOSING_QUOTES)
        .chars()
        .next_back()
        .is_some_and(|c| matches!(c, '.' | '!' | '?' | '。' | '！' | '？' | '؟' | '।' | '۔'))
}

fn ends_clause(s: &str) -> bool {
    s.trim_end()
        .chars()
        .next_back()
        .is_some_and(|c| matches!(c, ',' | ';' | ':' | '—' | '–' | '、' | '，' | '؛'))
}

/// True if `rest` starts with whitespace followed by a coordinating/subordinating conjunction.
fn followed_by_conjunction(rest: &str) -> bool {
    let trimmed = rest.trim_start();
    if trimmed.len() == rest.len() {
        return false;
    }
    let word_end = trimmed
        .find(|c: char| !c.is_alphabetic())
        .unwrap_or(trimmed.len());
    if word_end == 0
        || word_end > 16
        || !trimmed[word_end..].starts_with(char::is_whitespace)
    {
        return false;
    }
    matches!(
        trimmed[..word_end].to_lowercase().as_str(),
        // English
        "and" | "or" | "but" | "yet" | "because" | "while" | "although" | "though"
        | "whereas" | "which" | "where" | "when" | "unless" | "until" | "since"
        // German / Dutch / Swedish
        | "und" | "oder" | "aber" | "weil" | "obwohl" | "während"
        | "maar" | "omdat" | "terwijl" | "och" | "eller" | "men" | "eftersom"
        // Romance (FR / ES / PT / IT)
        | "et" | "ou" | "mais" | "parce" | "pendant" | "donc"
        | "pero" | "porque" | "aunque" | "mientras" | "donde" | "cuando"
        | "mas" | "embora" | "enquanto" | "perché" | "mentre" | "oppure"
        // Slavic (RU / UK / PL / CS)
        | "и" | "или" | "но" | "потому" | "хотя" | "когда" | "але" | "або" | "тому"
        | "lub" | "ale" | "ponieważ" | "nebo" | "protože"
        // Turkish / Indonesian / Vietnamese
        | "ve" | "veya" | "ama" | "fakat" | "çünkü"
        | "dan" | "atau" | "tetapi" | "karena" | "ketika"
        | "và" | "hoặc" | "nhưng" | "vì"
    )
}

// Progressively split an oversized sentence:
//   0: clause punctuation -> 1: before conjunctions -> 2: word spaces -> 3: Unicode scalars.
// Levels 0..=2 use a balanced target (`total / ceil(total / max)`) to avoid tiny trailing stubs.
fn fit<'a, E>(
    text: &'a str,
    level: u8,
    max: usize,
    count: &mut impl FnMut(&str) -> Result<usize, E>,
    out: &mut Vec<&'a str>,
) -> Result<(), E> {
    let total = count(text)?;
    if total <= max || level == 4 {
        out.push(text);
        return Ok(());
    }
    let target = if level < 3 && max > 0 {
        total.div_ceil(total.div_ceil(max)).min(max)
    } else {
        max
    };

    let bytes = text.as_bytes();
    let mut tracker = MarkupTracker::default();
    let mut start = 0;
    let mut prev = 0;
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        tracker.advance_span(bytes, i, end);
        if end != text.len() && level < 3 && tracker.inside() {
            continue;
        }
        let rest = &text[end..];
        let space = rest.starts_with(char::is_whitespace);
        let boundary = match level {
            0 => is_clause_boundary(c, rest),
            1 => space && !c.is_whitespace() && followed_by_conjunction(rest),
            2 => space && !c.is_whitespace(),
            _ => true,
        };
        if !boundary && end != text.len() {
            continue;
        }
        if prev > start && count(text[start..end].trim())? > target {
            fit(text[start..prev].trim(), level + 1, max, count, out)?;
            start = prev;
            if count(text[start..].trim())? <= max {
                break;
            }
        }
        prev = end;
    }
    fit(text[start..].trim(), level + 1, max, count, out)
}

#[inline]
fn is_cjk_no_space(c: char) -> bool {
    matches!(
        c as u32,
        0x3000..=0x303F // CJK Symbols and Punctuation (。、「」『』etc.)
        | 0x3040..=0x30FF // Hiragana + Katakana
        | 0x3400..=0x4DBF // CJK Ext A
        | 0x4E00..=0x9FFF // CJK Unified Ideographs
        | 0xF900..=0xFAFF // CJK Compatibility Ideographs
        | 0xFF01..=0xFF60 // Fullwidth ASCII punctuation (！，：；？（）etc.)
    )
}

#[inline]
fn is_cjk_fullwidth_punct(c: char) -> bool {
    matches!(
        c,
        '。' | '！' | '？' | '，' | '、' | '；' | '：' | '」' | '』' | '）' | '】' | '》'
    )
}

#[inline]
fn needs_space_between(left: &str, right: &str) -> bool {
    let Some(last) = left.chars().next_back() else {
        return false;
    };
    let Some(first) = right.chars().next() else {
        return false;
    };
    if is_cjk_fullwidth_punct(last) || is_cjk_fullwidth_punct(first) {
        return false;
    }
    !(is_cjk_no_space(last) && is_cjk_no_space(first))
}

/// Split already-normalized text into [`Chunk`]s, measuring length with `count`.
///
/// Blank lines (`\n\n`) end a paragraph; single newlines inside one are soft wraps.
/// `ramp` holds the minimum lengths described on [`ChunkConfig::min_chars`].
pub(crate) fn split<E>(
    text: &str,
    max: usize,
    ramp: &[usize],
    extra_abbrevs: &[String],
    mut count: impl FnMut(&str) -> Result<usize, E>,
) -> Result<Vec<Chunk>, E> {
    let mut chunks: Vec<Chunk> = Vec::new();
    for para in paragraph_ranges(text) {
        let para = unwrap_lines(&text[para]);
        if let Some(last) = chunks.last_mut() {
            last.break_after = BreakKind::Paragraph;
        }
        let mut units = Vec::new();
        for sentence in sentences(&para, extra_abbrevs) {
            fit(sentence, 0, max, &mut count, &mut units)?;
        }
        let mut cur = String::new();
        for unit in units {
            if cur.is_empty() {
                cur.push_str(unit);
                continue;
            }
            if count(&cur)? < ramp_at(ramp, chunks.len()) {
                let sep = if needs_space_between(&cur, unit) {
                    " "
                } else {
                    ""
                };
                let combined = format!("{cur}{sep}{unit}");
                if count(&combined)? <= max {
                    cur = combined;
                    continue;
                }
            }
            let break_after = trailing_break(&cur, BreakKind::None);
            chunks.push(Chunk {
                text: cur,
                break_after,
                spans: Vec::new(),
            });
            cur = unit.to_string();
        }
        if !cur.is_empty() {
            let break_after = trailing_break(&cur, BreakKind::None);
            chunks.push(Chunk {
                text: cur,
                break_after,
                spans: Vec::new(),
            });
        }
    }
    if let Some(last) = chunks.last_mut() {
        if last.break_after != BreakKind::Paragraph {
            last.break_after = BreakKind::None;
        }
    }
    Ok(chunks)
}

/// [`split`] measured with [`spoken_len`].
pub(crate) fn split_spoken(
    text: &str,
    max: usize,
    ramp: &[usize],
    extra_abbrevs: &[String],
) -> Vec<Chunk> {
    split(text, max, ramp, extra_abbrevs, |s| {
        Ok::<_, std::convert::Infallible>(spoken_len(s))
    })
    .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by_chars(text: &str, max: usize) -> Vec<Chunk> {
        split_spoken(text, max, &[], &[])
    }

    #[test]
    fn long_words_and_quotes() {
        let chunks = by_chars("\"Hello.\" \"World!\"", 12);
        assert_eq!(chunks.len(), 2);
        let chunks = by_chars("abcdefghijklmno", 5);
        assert_eq!(chunks.len(), 3);
        assert!(chunks.iter().all(|c| c.text.chars().count() <= 5));
    }

    #[test]
    fn dialogue_quote_attribution_stays_attached() {
        let chunks = by_chars("\"Wait!\" she shouted. \"Come in.\"", 100);
        assert_eq!(chunks.len(), 2, "{chunks:?}");
        assert_eq!(chunks[0].text, "\"Wait!\" she shouted.");
        assert_eq!(chunks[1].text, "\"Come in.\"");
    }

    #[test]
    fn conjunction_split_prefers_before_conjunction() {
        let s = "The engineering team built a brand new system and shipped it to every customer.";
        let chunks = by_chars(s, 55);
        assert_eq!(chunks.len(), 2, "{chunks:?}");
        assert_eq!(chunks[0].text, "The engineering team built a brand new system");
        assert_eq!(chunks[1].text, "and shipped it to every customer.");
    }

    #[test]
    fn spoken_len_weights_cjk_without_affecting_latin() {
        assert_eq!(spoken_len("Hello world"), 11);
        assert_eq!(spoken_len("今天天气真好"), 15);
    }

    #[test]
    fn multilingual_abbreviations_and_sentence_final_us() {
        for sample in [
            "Dr. Chen met Prof. Smith today.",
            "Wir treffen uns z.B. am Montag.",
            "M. Dupont a parlé avec Mme. Martin.",
            "El Sr. García llegó a las tres.",
            "В 2026 г. открылась новая станция.",
            "The U.S. economy grew strongly.",
        ] {
            let chunks = by_chars(sample, 100);
            assert_eq!(chunks.len(), 1, "unexpected split for: {sample} -> {chunks:?}");
        }

        let chunks = by_chars("I live in the U.S. Next sentence starts here.", 100);
        assert_eq!(chunks.len(), 2, "{chunks:?}");
        assert_eq!(chunks[0].text, "I live in the U.S.");
        assert_eq!(chunks[1].text, "Next sentence starts here.");
    }

    #[test]
    fn cjk_quote_continuation_does_not_strand_particle() {
        let chunks = by_chars("「こんにちは。」と言った。次の文です。", 100);
        assert_eq!(chunks.len(), 2, "{chunks:?}");
        assert_eq!(chunks[0].text, "「こんにちは。」と言った。");
        assert_eq!(chunks[1].text, "次の文です。");
    }

    #[test]
    fn soft_wrap_vs_blank_line_paragraphs() {
        let soft = by_chars("The quick brown fox\njumps over the lazy dog.", 100);
        assert_eq!(soft.len(), 1);
        assert_eq!(soft[0].text, "The quick brown fox jumps over the lazy dog.");

        let paras = by_chars("First paragraph.\n\nSecond paragraph.", 100);
        assert_eq!(paras.len(), 2);
        assert_eq!(paras[0].break_after, BreakKind::Paragraph);
        assert_eq!(paras[1].break_after, BreakKind::None);
    }

    #[test]
    fn balanced_split_avoids_tiny_tail() {
        let sentence = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen";
        let chunks =
            by_chars(sentence, 60);
        assert_eq!(chunks.len(), 2, "{chunks:?}");
        assert!(chunks[0].text.len() >= 35 && chunks[1].text.len() >= 35, "{chunks:?}");
    }

    #[test]
    fn does_not_split_inside_tags_or_ipa() {
        let s = r#"Say [Pokka](/pˈoʊkə/) <break time="500ms"/> right now. Next!"#;
        let chunks = by_chars(s, 36);
        assert!(chunks.iter().all(|c| !c.text.contains("[Pokka](") || c.text.contains("(/pˈoʊkə/)")));
        assert!(chunks.iter().all(|c| !c.text.contains("<break") || c.text.contains("/>")));
    }

    #[test]
    fn count_errors_propagate() {
        let err = split("Hello world.", 5, &[], &[], |_| Err("boom"));
        assert_eq!(err, Err("boom"));
    }

    #[test]
    fn cjk_sentence_merge_does_not_insert_space() {
        let zh = split_spoken("今天天气真好。明天也要早起。", 120, &[80], &[]);
        assert_eq!(zh.len(), 1);
        assert_eq!(zh[0].text, "今天天气真好。明天也要早起。");

        let ja = split_spoken("こんにちは。お元気ですか。", 120, &[80], &[]);
        assert_eq!(ja.len(), 1);
        assert_eq!(ja[0].text, "こんにちは。お元気ですか。");

        // Korean uses spaces between sentences
        let ko = split_spoken("안녕하세요. 반갑습니다.", 120, &[80], &[]);
        assert_eq!(ko.len(), 1);
        assert_eq!(ko[0].text, "안녕하세요. 반갑습니다.");
    }
}
