//! Plain-data [`Options`] and functional TTS pipeline entrypoints ([`normalize`],
//! [`chunk`], [`chunk_with`]).

use crate::chunking::{
    chunk_with_breaks, chunk_with_breaks_abbrevs, split_paragraphs, spoken_len, Chunk, ChunkConfig,
};
use crate::language::detect as detect_language;
use crate::markup::{
    preset_regex, strip_markdown, IpaFormat, Lexicon, Markdown, Stash, TagMode, TagPreset,
};
use crate::normalizer::{clean_text, normalize_core};
use regex::Regex;
use std::borrow::Cow;
use std::collections::HashSet;

/// Plain configuration for [`normalize`], [`chunk`], and [`chunk_with`].
///
/// Construct with struct literal + `..Default::default()` or [`Options::new`], and pass by
/// reference (`&opts`) across utterances with zero copying.
#[derive(Debug, Clone)]
pub struct Options {
    /// Target ISO-639 language code (e.g. `"en"`, `"de"`, `"ja"`) or `"auto"`.
    pub lang: String,
    /// Optional regional variety (e.g. `"en-US"`, `"en-GB"`, `"en-AU"`).
    pub variety: Option<String>,
    /// Whether to strip Markdown syntax before normalization ([`Markdown::Strip`] for LLM output).
    pub markdown: Markdown,
    /// Built-in tag preset rules (`Ssml`, `Bracketed`, `AngleTags`, `Parenthesized`) in `Preserve` or `Strip` mode.
    pub tags: Vec<(TagPreset, TagMode)>,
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
            variety: None,
            markdown: Markdown::Keep,
            tags: Vec::new(),
            preserve_patterns: Vec::new(),
            lexicon: Lexicon::new(),
            ipa_format: IpaFormat::default(),
            known_en_words: None,
        }
    }
}

impl Options {
    /// Create default [`Options`] targeting `lang` (ISO-639 code or `"auto"`).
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

fn resolve_lang<'a>(opts: &'a Options, text: &str) -> &'a str {
    if opts.lang.eq_ignore_ascii_case("auto") {
        detect_language(text).unwrap_or("en")
    } else {
        &opts.lang
    }
}

fn run_pipeline(text: &str, lang: &str, opts: &Options, apply_markdown: bool) -> String {
    let pre: Cow<'_, str> = if apply_markdown && opts.markdown == Markdown::Strip {
        Cow::Owned(strip_markdown(text))
    } else {
        Cow::Borrowed(text)
    };
    let mut s = clean_text(&pre, lang);
    if s.is_empty() {
        return s;
    }

    let mut stash = Stash::new();
    s = stash.stash_inline_ipa(&s);
    for &(preset, mode) in &opts.tags {
        s = stash.stash_regex(&s, preset_regex(preset), mode);
    }
    for re in &opts.preserve_patterns {
        s = stash.stash_regex(&s, re, TagMode::Preserve);
    }
    s = stash.stash_lexicon(s, &opts.lexicon);

    let is_known = |w: &str| {
        opts.known_en_words
            .as_ref()
            .is_some_and(|set| set.contains(w))
    };
    let norm = normalize_core(&s, lang, opts.variety.as_deref(), &is_known);
    if norm.is_empty() {
        return norm;
    }
    stash.restore_string(norm, &opts.ipa_format)
}

fn normalize_preserving_paragraphs(text: &str, opts: &Options) -> String {
    let lang = resolve_lang(opts, text);
    let pre: Cow<'_, str> = if opts.markdown == Markdown::Strip {
        Cow::Owned(strip_markdown(text))
    } else {
        Cow::Borrowed(text)
    };
    split_paragraphs(&pre)
        .into_iter()
        .map(|para| run_pipeline(&para, lang, opts, false))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Normalize `text` into clean spoken prose ready for TTS.
///
/// Pass either a language code (`"en"`, `"de"`, `"auto"`, …) or reusable `&Options`.
pub fn normalize<'a>(text: &str, options: impl IntoOptions<'a>) -> String {
    let opts = options.into_options();
    let lang = resolve_lang(&opts, text);
    run_pipeline(text, lang, &opts, true)
}

/// Normalize `text` and split into TTS-ready [`Chunk`]s protecting abbreviations, decimals,
/// inline IPA, audio tags, and blank-line paragraph boundaries.
///
/// Pass either a `usize` (`max_chars`) or a [`ChunkConfig`] (for `min_chars` / `by_sentence`).
pub fn chunk<'a>(
    text: &str,
    config: impl Into<ChunkConfig>,
    options: impl IntoOptions<'a>,
) -> Vec<Chunk> {
    let cfg = config.into();
    let opts = options.into_options();
    let normalized = normalize_preserving_paragraphs(text, &opts);
    chunk_with_breaks_abbrevs(
        &normalized,
        cfg.max_chars,
        cfg.by_sentence,
        cfg.min_chars,
        &cfg.abbreviations,
        |s| {
            Ok::<_, ()>(if cfg.weighted {
                spoken_len(s)
            } else {
                s.chars().count()
            })
        },
    )
    .unwrap()
}

/// Normalize `text` and split using a custom unit/token counter `count` (e.g. BPE tokenizer length).
pub fn chunk_with<'a, E>(
    text: &str,
    max_units: usize,
    by_sentence: bool,
    min_units: usize,
    options: impl IntoOptions<'a>,
    count: impl FnMut(&str) -> Result<usize, E>,
) -> Result<Vec<Chunk>, E> {
    let opts = options.into_options();
    let normalized = normalize_preserving_paragraphs(text, &opts);
    chunk_with_breaks(&normalized, max_units, by_sentence, min_units, count)
}
