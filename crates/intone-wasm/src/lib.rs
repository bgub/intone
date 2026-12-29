#![forbid(unsafe_code)]

use intone::{
    pos::EnPosTagger as CorePosTagger, ChunkConfig, Entry, IpaFormat, Markdown, Offsets, Options,
    StreamChunker as CoreStreamChunker, TagMode,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

/// A real JS `Error`, so callers get `.message` and a stack.
fn js_err(message: impl ToString) -> JsValue {
    JsError::new(&message.to_string()).into()
}

thread_local! {
    static REGEX_CACHE: RefCell<HashMap<String, Regex>> = RefCell::new(HashMap::new());
}

fn cached_regex(pattern: &str) -> Result<Regex, JsValue> {
    REGEX_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if let Some(re) = map.get(pattern) {
            return Ok(re.clone());
        }
        let re = Regex::new(pattern)
            .map_err(|e| js_err(format!("Invalid regex {pattern:?}: {e}")))?;
        if map.len() < 256 {
            map.insert(pattern.to_string(), re.clone());
        }
        Ok(re)
    })
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum JsLexiconField {
    Str(String),
    Bool(bool),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum JsLexiconValue {
    Spoken(String),
    Detailed(HashMap<String, JsLexiconField>),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum MinChars {
    One(usize),
    Ramp(Vec<usize>),
}

const KNOWN_OPTION_KEYS: &[&str] = &[
    "lang",
    "expand",
    "markdown",
    "tags",
    "preservePatterns",
    "lexicon",
    "ipaFormat",
    "maxChars",
    "minChars",
    "abbreviations",
    "spans",
];

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsOptions {
    #[serde(default)]
    lang: Option<String>,
    #[serde(default)]
    expand: Option<bool>,
    #[serde(default)]
    markdown: Option<String>,
    #[serde(default)]
    tags: Option<HashMap<String, String>>,
    #[serde(default)]
    preserve_patterns: Option<Vec<String>>,
    #[serde(default)]
    lexicon: Option<HashMap<String, JsLexiconValue>>,
    #[serde(default)]
    ipa_format: Option<String>,
    #[serde(default)]
    max_chars: Option<usize>,
    #[serde(default)]
    min_chars: Option<MinChars>,
    #[serde(default)]
    abbreviations: Option<Vec<String>>,
    #[serde(default)]
    spans: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsChunk {
    text: String,
    break_after: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    spans: Option<Vec<JsSpan>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsPosToken {
    token: String,
    tag: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsSpan {
    raw: String,
    raw_start: usize,
    raw_end: usize,
    norm_start: usize,
    norm_end: usize,
}

#[derive(Serialize)]
struct JsNormalized {
    text: String,
    spans: Vec<JsSpan>,
}

/// Offsets into `text` as JS counts them, in UTF-16 code units.
fn js_offsets(text: impl Into<String>) -> Offsets {
    Offsets::new(text, char::len_utf16)
}

fn spans_to_js(spans: Vec<intone::Span>, raw: &mut Offsets, norm: &str) -> Vec<JsSpan> {
    let mut norm = js_offsets(norm);
    spans
        .into_iter()
        .map(|span| JsSpan {
            raw: span.raw,
            raw_start: raw.get(span.raw_start),
            raw_end: raw.get(span.raw_end),
            norm_start: norm.get(span.norm_start),
            norm_end: norm.get(span.norm_end),
        })
        .collect()
}

fn parse_options(options: JsValue) -> Result<(Options, ChunkConfig), JsValue> {
    if options.is_undefined() || options.is_null() {
        return Ok(Default::default());
    }
    if let Some(lang) = options.as_string() {
        return Ok((Options::new(lang), ChunkConfig::default()));
    }
    let raw_keys: HashMap<String, serde::de::IgnoredAny> =
        serde_wasm_bindgen::from_value(options.clone())
            .map_err(|e| js_err(format!("Invalid intone options: {e}")))?;
    for key in raw_keys.keys() {
        if !KNOWN_OPTION_KEYS.contains(&key.as_str()) {
            return Err(js_err(format!(
                "Unknown intone option {key:?}; expected one of: {}",
                KNOWN_OPTION_KEYS.join(", ")
            )));
        }
    }
    let cfg: JsOptions = serde_wasm_bindgen::from_value(options)
        .map_err(|e| js_err(format!("Invalid intone options: {e}")))?;

    let mut opts = Options::new(cfg.lang.unwrap_or_else(|| "en".to_string()));
    if let Some(expand) = cfg.expand {
        opts.expand = expand;
    }
    if let Some(md) = cfg.markdown {
        opts.markdown = md.parse::<Markdown>().map_err(js_err)?;
    }
    if let Some(tag_map) = cfg.tags {
        for (kind, mode) in tag_map {
            let mode = mode.parse::<TagMode>().map_err(js_err)?;
            let name = match kind.as_str() {
                "angleTags" => "angle_tags",
                "angle_tags" => return Err(js_err("Unknown tag kind \"angle_tags\"; use 'angleTags'")),
                other => other,
            };
            opts.tags.set(name, mode).map_err(js_err)?;
        }
    }
    if let Some(patterns) = cfg.preserve_patterns {
        for pat in patterns {
            opts.preserve_patterns.push(cached_regex(&pat)?);
        }
    }
    if let Some(lex_map) = cfg.lexicon {
        let mut entries = Vec::with_capacity(lex_map.len());
        for (term, raw) in lex_map {
            let entry = match raw {
                JsLexiconValue::Spoken(spoken) => Entry::respell(spoken),
                JsLexiconValue::Detailed(fields) => {
                    let mut spoken = None;
                    let mut ipa = None;
                    let mut case_sensitive = false;
                    for (k, v) in fields {
                        match (k.as_str(), v) {
                            ("spoken", JsLexiconField::Str(s)) => spoken = Some(s),
                            ("ipa", JsLexiconField::Str(s)) => ipa = Some(s),
                            ("caseSensitive", JsLexiconField::Bool(b)) => case_sensitive = b,
                            ("spoken" | "ipa", _) => {
                                return Err(js_err(format!(
                                    "Lexicon entry {term:?}: {k:?} must be a string"
                                )))
                            }
                            ("caseSensitive", _) => {
                                return Err(js_err(format!(
                                    "Lexicon entry {term:?}: \"caseSensitive\" must be a boolean"
                                )))
                            }
                            (other, _) => {
                                return Err(js_err(format!(
                                    "Unknown lexicon field {other:?} for {term:?}; expected 'spoken', 'ipa', or 'caseSensitive'"
                                )))
                            }
                        }
                    }
                    let entry = match (spoken, ipa) {
                        (Some(spoken), None) => Entry::respell(spoken),
                        (None, Some(ipa)) => Entry::ipa(ipa),
                        _ => {
                            return Err(js_err(format!(
                                "Lexicon entry for {term:?} needs either 'spoken' or 'ipa'"
                            )))
                        }
                    };
                    if case_sensitive {
                        entry.case_sensitive()
                    } else {
                        entry
                    }
                }
            };
            entries.push((term, entry));
        }
        opts.lexicon = entries.into_iter().collect();
    }
    if let Some(fmt) = cfg.ipa_format {
        opts.ipa_format = fmt.parse::<IpaFormat>().map_err(js_err)?;
    }

    let mut chunking = ChunkConfig {
        min_chars: cfg.min_chars.map(|m| match m {
            MinChars::One(n) => vec![n],
            MinChars::Ramp(ramp) => ramp,
        }),
        abbreviations: cfg.abbreviations.unwrap_or_default(),
        spans: cfg.spans.unwrap_or_default(),
        ..Default::default()
    };
    if let Some(max_chars) = cfg.max_chars {
        chunking.max_chars = max_chars;
    }
    Ok((opts, chunking))
}

/// `raw` is set if the caller asked for spans.
fn chunks_to_js(
    chunks: Vec<intone::Chunk>,
    mut raw: Option<&mut Offsets>,
) -> Result<JsValue, JsValue> {
    let out: Vec<JsChunk> = chunks
        .into_iter()
        .map(|c| JsChunk {
            spans: raw.as_mut().map(|raw| spans_to_js(c.spans, raw, &c.text)),
            text: c.text,
            break_after: c.break_after.as_str(),
        })
        .collect();
    serde_wasm_bindgen::to_value(&out).map_err(js_err)
}

/// Normalize text into clean spoken prose. Pass a language code (`"en"`, `"auto"`) or an options object.
#[wasm_bindgen]
pub fn normalize(text: &str, options: JsValue) -> Result<String, JsValue> {
    let (opts, _) = parse_options(options)?;
    intone::normalize(text, &opts).map_err(js_err)
}

/// Like `normalize`, but return `{ text, spans }`, where `spans` tells which part of the original
/// text each word came from. Offsets work with `String.prototype.slice`.
#[wasm_bindgen(js_name = normalizeWithSpans)]
pub fn normalize_with_spans(text: &str, options: JsValue) -> Result<JsValue, JsValue> {
    let (opts, _) = parse_options(options)?;
    let norm = intone::normalize_with_spans(text, &opts).map_err(js_err)?;
    let spans = spans_to_js(norm.spans, &mut js_offsets(text), &norm.text);
    serde_wasm_bindgen::to_value(&JsNormalized {
        text: norm.text,
        spans,
    })
    .map_err(js_err)
}

/// Normalize and split text into TTS-ready chunks with `breakAfter` pause hints.
#[wasm_bindgen]
pub fn chunk(text: &str, options: JsValue) -> Result<JsValue, JsValue> {
    let (opts, chunking) = parse_options(options)?;
    let mut raw = chunking.spans.then(|| js_offsets(text));
    let chunks = intone::chunk(text, chunking, &opts).map_err(js_err)?;
    chunks_to_js(chunks, raw.as_mut())
}

/// Incremental LLM-to-TTS streaming chunker (`push`, `flush`, `reset`).
#[wasm_bindgen]
pub struct StreamChunker {
    inner: CoreStreamChunker,
    /// Set if spans are on.
    raw: Option<Offsets>,
}

#[wasm_bindgen]
impl StreamChunker {
    #[wasm_bindgen(constructor)]
    pub fn new(options: JsValue) -> Result<StreamChunker, JsValue> {
        let (opts, chunking) = parse_options(options)?;
        Ok(Self {
            raw: chunking.spans.then(|| js_offsets("")),
            inner: CoreStreamChunker::new(chunking, opts).map_err(js_err)?,
        })
    }

    pub fn push(&mut self, delta: &str) -> Result<JsValue, JsValue> {
        if let Some(raw) = &mut self.raw {
            raw.push(delta);
        }
        chunks_to_js(self.inner.push(delta), self.raw.as_mut())
    }

    pub fn flush(&mut self) -> Result<JsValue, JsValue> {
        chunks_to_js(self.inner.flush(), self.raw.as_mut())
    }

    pub fn reset(&mut self) {
        self.inner.reset();
        self.raw = self.raw.take().map(|_| js_offsets(""));
    }
}

/// Compact int8 Averaged Perceptron English POS tagger (Penn Treebank tags).
#[wasm_bindgen]
pub struct EnPosTagger {
    inner: CorePosTagger,
}

#[wasm_bindgen]
impl EnPosTagger {
    /// Load a `PPOS` v1 binary buffer (raw or gzip-compressed `en_pos.bin.gz`).
    #[wasm_bindgen(js_name = fromBytes)]
    pub fn from_bytes(bytes: &[u8]) -> Result<EnPosTagger, JsValue> {
        let inner = CorePosTagger::from_bytes(bytes).map_err(js_err)?;
        Ok(Self { inner })
    }

    /// Tag pre-tokenized English strings.
    pub fn tag(&self, tokens: Vec<String>) -> Vec<String> {
        let refs: Vec<&str> = tokens.iter().map(String::as_str).collect();
        self.inner
            .tag(&refs)
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// Tokenize and tag raw English text into `{ token, tag }` objects.
    #[wasm_bindgen(js_name = tagText)]
    pub fn tag_text(&self, text: &str) -> Result<JsValue, JsValue> {
        let out: Vec<JsPosToken> = self
            .inner
            .tag_text(text)
            .into_iter()
            .map(|(token, tag)| JsPosToken {
                token: token.to_string(),
                tag: tag.to_string(),
            })
            .collect();
        serde_wasm_bindgen::to_value(&out).map_err(js_err)
    }
}

/// Detect the language of `text`, or `undefined` if it is too short or ambiguous to tell.
#[wasm_bindgen(js_name = detectLanguage)]
pub fn detect_language(text: &str) -> Option<String> {
    intone::detect_language(text).map(str::to_string)
}

/// Script-weighted spoken length (CJK/Hangul syllables count as 2.5x Latin chars).
#[wasm_bindgen(js_name = spokenLen)]
pub fn spoken_len(text: &str) -> usize {
    intone::spoken_len(text)
}

/// Strip Markdown formatting into clean prose.
#[wasm_bindgen(js_name = stripMarkdown)]
pub fn strip_markdown(text: &str) -> String {
    intone::strip_markdown(text)
}

/// Return the codes of all supported languages.
#[wasm_bindgen(js_name = supportedLanguages)]
pub fn supported_languages() -> Vec<String> {
    intone::SUPPORTED_LANGUAGES
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

/// Check whether `lang` is supported.
#[wasm_bindgen(js_name = isSupportedLanguage)]
pub fn is_supported_language(lang: &str) -> bool {
    intone::is_supported_language(lang)
}

/// Tokenize English text into words and punctuation tokens.
#[wasm_bindgen(js_name = tokenizeEn)]
pub fn tokenize_en(text: &str) -> Vec<String> {
    intone::pos::tokenize_en(text)
        .into_iter()
        .map(str::to_string)
        .collect()
}
