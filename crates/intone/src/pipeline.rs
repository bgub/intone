//! Plain-data [`Options`] and functional TTS pipeline entrypoints ([`normalize`],
//! [`chunk`], [`chunk_with`]).

use crate::chunking::{paragraph_ranges, split, spoken_len, unwrap_lines, Chunk, ChunkConfig};
use crate::language::{Locale, UnsupportedLanguage};
use crate::markup::{
    strip_markdown, strip_markdown_traced, IpaFormat, Lexicon, Markdown, Stash, Stripped, Tags,
};
use crate::normalizer::{clean, normalize_core};
use crate::spans::{self, Normalized, Span};
use regex::Regex;
use std::borrow::Cow;
use std::ops::Range;

/// Plain configuration for [`normalize`], [`chunk`], and [`chunk_with`].
///
/// Construct with struct literal + `..Default::default()` or [`Options::new`], and pass by
/// reference (`&opts`) across utterances with zero copying.
#[derive(Debug, Clone)]
pub struct Options {
    /// Language code or regional tag (`"de"`, `"en-GB"`), or `"auto"` to detect it. Case doesn't
    /// matter. Plain `"en"` follows US conventions, such as month-first dates.
    pub lang: String,
    /// Expand numbers, dates, currencies, units, URLs, and abbreviations into spoken words
    /// (default: `true`). Set to `false` for LLM-based TTS engines (e.g. Gemini, ElevenLabs v3)
    /// to still run Unicode cleanup, Markdown stripping, tag handling, lexicon overrides, and
    /// chunking without rule-based text expansion.
    pub expand: bool,
    /// Whether to strip Markdown syntax before normalization ([`Markdown::Strip`] for LLM output).
    pub markdown: Markdown,
    /// What to do with SSML, `[laughs]`, `<sigh>`, and `(sighs)` style tags.
    pub tags: Tags,
    /// Additional custom regexes preserved verbatim across normalization.
    pub preserve_patterns: Vec<Regex>,
    /// Custom spoken respellings and IPA pronunciation overrides.
    pub lexicon: Lexicon,
    /// How IPA overrides render in normalized output.
    pub ipa_format: IpaFormat,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            lang: "en".to_string(),
            expand: true,
            markdown: Markdown::Keep,
            tags: Tags::default(),
            preserve_patterns: Vec::new(),
            lexicon: Lexicon::new(),
            ipa_format: IpaFormat::default(),
        }
    }
}

impl Options {
    /// Default [`Options`] for `lang`.
    pub fn new(lang: impl Into<String>) -> Self {
        Self {
            lang: lang.into(),
            ..Self::default()
        }
    }
}

/// Accepts either a language code (`"en"`, `"auto"`) or reusable [`Options`] (`&opts` or `opts`).
pub trait IntoOptions<'a> {
    fn into_options(self) -> Cow<'a, Options>;
}

impl<'a> IntoOptions<'a> for &'a Options {
    fn into_options(self) -> Cow<'a, Options> {
        Cow::Borrowed(self)
    }
}

impl<'a> IntoOptions<'a> for Options {
    fn into_options(self) -> Cow<'a, Options> {
        Cow::Owned(self)
    }
}

impl<'a> IntoOptions<'a> for &str {
    fn into_options(self) -> Cow<'a, Options> {
        Cow::Owned(Options::new(self))
    }
}

impl<'a> IntoOptions<'a> for String {
    fn into_options(self) -> Cow<'a, Options> {
        Cow::Owned(Options::new(self))
    }
}

impl<'a> IntoOptions<'a> for &String {
    fn into_options(self) -> Cow<'a, Options> {
        Cow::Owned(Options::new(self.as_str()))
    }
}

/// Normalize one paragraph whose Markdown has already been handled.
fn normalize_paragraph(text: &str, locale: Locale, opts: &Options) -> String {
    let mut s = clean(text, locale.lang);
    if s.is_empty() {
        return s;
    }

    let mut stash = Stash::new();
    s = stash.stash_inline_ipa(&s);
    for (preset, mode) in opts.tags.rules() {
        s = stash.stash_preset(&s, preset, mode);
    }
    for re in &opts.preserve_patterns {
        s = stash.stash_regex(&s, re);
    }
    s = stash.stash_lexicon(s, &opts.lexicon);

    let norm = if opts.expand {
        normalize_core(&s, locale)
    } else {
        s
    };
    if norm.is_empty() {
        return norm;
    }
    stash.restore_string(norm, &opts.ipa_format)
}

fn apply_markdown<'a>(text: &'a str, opts: &Options) -> Cow<'a, str> {
    match opts.markdown {
        Markdown::Strip => Cow::Owned(strip_markdown(text)),
        Markdown::Keep => Cow::Borrowed(text),
    }
}

pub(crate) fn normalize_as(text: &str, locale: Locale, opts: &Options) -> String {
    normalize_paragraph(&apply_markdown(text, opts), locale, opts)
}

/// Like [`normalize_as`], but keeps blank lines between paragraphs for the chunker.
pub(crate) fn normalize_paragraphs(text: &str, locale: Locale, opts: &Options) -> String {
    let text = apply_markdown(text, opts);
    paragraph_ranges(&text)
        .into_iter()
        .map(|para| normalize_paragraph(&unwrap_lines(&text[para]), locale, opts))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Input text without its Markdown, ready to be normalized with spans.
struct Source<'a> {
    raw: &'a str,
    prose: Stripped,
    locale: Locale,
    opts: &'a Options,
}

impl<'a> Source<'a> {
    fn new(raw: &'a str, locale: Locale, opts: &'a Options) -> Self {
        let prose = match opts.markdown {
            Markdown::Strip => strip_markdown_traced(raw),
            Markdown::Keep => Stripped::unchanged(raw),
        };
        Self {
            raw,
            prose,
            locale,
            opts,
        }
    }

    /// The spans of `norm`, which is `range` of the prose normalized.
    fn spans(&self, range: Range<usize>, norm: &str) -> Vec<Span> {
        let mut spans = spans::align(
            &self.prose.text[range.clone()],
            norm,
            &self.opts.tags,
            &|piece| normalize_paragraph(piece, self.locale, self.opts),
            &|piece| clean(piece, self.locale.lang),
        );
        for span in &mut spans {
            let raw = self
                .prose
                .source_range(range.start + span.raw_start..range.start + span.raw_end);
            span.raw = self.raw[raw.clone()].to_string();
            (span.raw_start, span.raw_end) = (raw.start, raw.end);
        }
        spans
    }
}

/// Like [`normalize_as`], but with spans.
pub(crate) fn normalize_traced(text: &str, locale: Locale, opts: &Options) -> Normalized {
    let source = Source::new(text, locale, opts);
    let text = normalize_paragraph(&source.prose.text, locale, opts);
    let spans = source.spans(0..source.prose.text.len(), &text);
    Normalized { text, spans }
}

/// Like [`normalize_paragraphs`], but with spans.
pub(crate) fn normalize_paragraphs_traced(
    text: &str,
    locale: Locale,
    opts: &Options,
) -> Normalized {
    let source = Source::new(text, locale, opts);
    let mut out = Normalized {
        text: String::new(),
        spans: Vec::new(),
    };
    for para in paragraph_ranges(&source.prose.text) {
        let norm = normalize_paragraph(&unwrap_lines(&source.prose.text[para.clone()]), locale, opts);
        if norm.is_empty() {
            continue;
        }
        if !out.text.is_empty() {
            out.text.push_str("\n\n");
        }
        let start = out.text.len();
        out.spans
            .extend(source.spans(para, &norm).into_iter().map(|span| Span {
                norm_start: start + span.norm_start,
                norm_end: start + span.norm_end,
                ..span
            }));
        out.text.push_str(&norm);
    }
    out
}

/// Normalize `text` into clean spoken prose ready for TTS.
///
/// Pass either a language (`"en"`, `"en-GB"`, `"auto"`, …) or reusable `&Options`.
pub fn normalize<'a>(
    text: &str,
    options: impl IntoOptions<'a>,
) -> Result<String, UnsupportedLanguage> {
    let opts = options.into_options();
    let locale = Locale::resolve(&opts.lang, text)?;
    Ok(normalize_as(text, locale, &opts))
}

/// Like [`normalize`], and also report which part of `text` each word came from, so that word
/// timings from a TTS model can highlight the original text.
///
/// ```
/// let out = intone::normalize_with_spans("Dr. Chen paid $42 million.", "en")?;
/// assert_eq!(out.text, "Doctor Chen paid forty-two million dollars.");
/// let price = out.spans.last().unwrap();
/// assert_eq!(price.raw, "$42 million");
/// assert_eq!(&out.text[price.norm_start..price.norm_end], "forty-two million dollars");
/// # Ok::<_, intone::UnsupportedLanguage>(())
/// ```
pub fn normalize_with_spans<'a>(
    text: &str,
    options: impl IntoOptions<'a>,
) -> Result<Normalized, UnsupportedLanguage> {
    let opts = options.into_options();
    let locale = Locale::resolve(&opts.lang, text)?;
    Ok(normalize_traced(text, locale, &opts))
}

/// Normalize `text` and split it into TTS-ready [`Chunk`]s, protecting abbreviations, decimals,
/// inline IPA, tags, and paragraph boundaries.
///
/// Pass either a number (`max_chars`) or a [`ChunkConfig`].
pub fn chunk<'a>(
    text: &str,
    config: impl Into<ChunkConfig>,
    options: impl IntoOptions<'a>,
) -> Result<Vec<Chunk>, UnsupportedLanguage> {
    chunk_with(text, config, options, |s| Ok(spoken_len(s)))
}

/// Like [`chunk`], but `count` measures length for the `max_chars` and `min_chars` limits, for
/// example with a model's tokenizer.
///
/// ```
/// use intone::{chunk_with, UnsupportedLanguage};
///
/// let words = |s: &str| Ok::<_, UnsupportedLanguage>(s.split_whitespace().count());
/// let chunks = chunk_with("One two three. Four five six.", 4, "en", words)?;
/// assert_eq!(chunks.len(), 2);
/// # Ok::<_, UnsupportedLanguage>(())
/// ```
pub fn chunk_with<'a, E: From<UnsupportedLanguage>>(
    text: &str,
    config: impl Into<ChunkConfig>,
    options: impl IntoOptions<'a>,
    count: impl FnMut(&str) -> Result<usize, E>,
) -> Result<Vec<Chunk>, E> {
    let (cfg, opts) = (config.into(), options.into_options());
    let locale = Locale::resolve(&opts.lang, text)?;
    let norm = if cfg.spans {
        normalize_paragraphs_traced(text, locale, &opts)
    } else {
        Normalized {
            text: normalize_paragraphs(text, locale, &opts),
            spans: Vec::new(),
        }
    };
    let mut chunks = split(
        &norm.text,
        cfg.max_chars,
        cfg.min_chars.as_deref().unwrap_or_default(),
        &cfg.abbreviations,
        count,
    )?;
    spans::distribute(&norm.spans, &norm.text, &mut chunks);
    Ok(chunks)
}
