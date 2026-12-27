//! Plain-data [`Options`] and functional TTS pipeline entrypoints ([`normalize`],
//! [`chunk`], [`chunk_with`]).

use crate::chunking::{split, split_paragraphs, split_spoken, Chunk, ChunkConfig};
use crate::language::{Locale, UnsupportedLanguage};
use crate::markup::{strip_markdown, IpaFormat, Lexicon, Markdown, Stash, Tags};
use crate::normalizer::{clean, normalize_core};
use regex::Regex;
use std::borrow::Cow;
use std::collections::HashSet;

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
    /// Optional set of lowercase known English words to prevent ALL-CAPS letter spelling.
    pub known_en_words: Option<HashSet<String>>,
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
            known_en_words: None,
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
        let is_known = |w: &str| {
            opts.known_en_words
                .as_ref()
                .is_some_and(|set| set.contains(w))
        };
        normalize_core(&s, locale, &is_known)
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
    split_paragraphs(&apply_markdown(text, opts))
        .into_iter()
        .map(|para| normalize_paragraph(&para, locale, opts))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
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

/// Normalize `text` and split it into TTS-ready [`Chunk`]s, protecting abbreviations, decimals,
/// inline IPA, tags, and paragraph boundaries.
///
/// Pass either a number (`max_chars`) or a [`ChunkConfig`].
pub fn chunk<'a>(
    text: &str,
    config: impl Into<ChunkConfig>,
    options: impl IntoOptions<'a>,
) -> Result<Vec<Chunk>, UnsupportedLanguage> {
    let (cfg, opts) = (config.into(), options.into_options());
    let locale = Locale::resolve(&opts.lang, text)?;
    Ok(split_spoken(
        &normalize_paragraphs(text, locale, &opts),
        cfg.max_chars,
        cfg.min_chars.as_deref().unwrap_or_default(),
        &cfg.abbreviations,
    ))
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
    split(
        &normalize_paragraphs(text, locale, &opts),
        cfg.max_chars,
        cfg.min_chars.as_deref().unwrap_or_default(),
        &cfg.abbreviations,
        count,
    )
}
