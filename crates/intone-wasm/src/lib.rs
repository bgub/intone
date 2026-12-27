#![forbid(unsafe_code)]

use intone::{
    ChunkConfig, EnPosTagger as CorePosTagger, Entry, IpaFormat, Markdown, Options,
    StreamChunker as CoreStreamChunker, StreamConfig, TagMode, TagPreset,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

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
            .map_err(|e| JsValue::from_str(&format!("Invalid regex {pattern:?}: {e}")))?;
        if map.len() < 256 {
            map.insert(pattern.to_string(), re.clone());
        }
        Ok(re)
    })
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum JsLexiconValue {
    Spoken(String),
    Detailed {
        #[serde(default)]
        spoken: Option<String>,
        #[serde(default)]
        ipa: Option<String>,
        #[serde(default, rename = "caseSensitive")]
        case_sensitive: bool,
    },
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsOptions {
    #[serde(default)]
    lang: Option<String>,
    #[serde(default)]
    variety: Option<String>,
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
    known_en_words: Option<Vec<String>>,
    #[serde(default)]
    max_chars: Option<usize>,
    #[serde(default)]
    min_chars: Option<usize>,
    #[serde(default)]
    schedule: Option<Vec<usize>>,
    #[serde(default)]
    by_sentence: Option<bool>,
    #[serde(default)]
    weighted: Option<bool>,
    #[serde(default)]
    abbreviations: Option<Vec<String>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsChunk {
    text: String,
    break_after: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsPosToken {
    token: String,
    tag: String,
}

struct ParsedAll {
    opts: Options,
    chunk: ChunkConfig,
    stream: StreamConfig,
}

fn parse_options(options: JsValue) -> Result<ParsedAll, JsValue> {
    if options.is_undefined() || options.is_null() {
        return Ok(ParsedAll {
            opts: Options::default(),
            chunk: ChunkConfig::default(),
            stream: StreamConfig::default(),
        });
    }
    if let Some(lang) = options.as_string() {
        return Ok(ParsedAll {
            opts: Options::new(lang),
            chunk: ChunkConfig::default(),
            stream: StreamConfig::default(),
        });
    }
    let cfg: JsOptions = serde_wasm_bindgen::from_value(options)
        .map_err(|e| JsValue::from_str(&format!("Invalid intone options: {e}")))?;

    let mut opts = Options::new(cfg.lang.unwrap_or_else(|| "en".to_string()));
    opts.variety = cfg.variety;
    if let Some(md) = cfg.markdown {
        opts.markdown = md.parse::<Markdown>().map_err(|e| JsValue::from_str(&e))?;
    }
    if let Some(tag_map) = cfg.tags {
        for (preset, mode) in tag_map {
            opts.tags.push((
                preset.parse::<TagPreset>().map_err(|e| JsValue::from_str(&e))?,
                mode.parse::<TagMode>().map_err(|e| JsValue::from_str(&e))?,
            ));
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
                JsLexiconValue::Spoken(spoken) => Entry::respell_ci(spoken),
                JsLexiconValue::Detailed {
                    spoken,
                    ipa,
                    case_sensitive,
                } => Entry::from_parts(spoken, ipa, case_sensitive)
                    .map_err(|e| JsValue::from_str(&format!("{e} (term: {term:?})")))?,
            };
            entries.push((term, entry));
        }
        opts.lexicon = entries.into_iter().collect();
    }
    if let Some(fmt) = cfg.ipa_format {
        opts.ipa_format = fmt.parse::<IpaFormat>().map_err(|e| JsValue::from_str(&e))?;
    }
    if let Some(words) = cfg.known_en_words {
        opts.known_en_words = Some(words.into_iter().map(|w| w.to_lowercase()).collect());
    }

    let max_chars = cfg.max_chars.unwrap_or(280);
    let weighted = cfg.weighted.unwrap_or(false);
    let abbreviations = cfg.abbreviations.unwrap_or_default();
    Ok(ParsedAll {
        opts,
        chunk: ChunkConfig {
            max_chars,
            min_chars: cfg.min_chars.unwrap_or(0),
            by_sentence: cfg.by_sentence.unwrap_or(true),
            weighted,
            abbreviations: abbreviations.clone(),
        },
        stream: StreamConfig {
            max_chars,
            schedule: cfg.schedule.unwrap_or_else(|| StreamConfig::default().schedule),
            weighted,
            abbreviations,
        },
    })
}

fn chunks_to_js(chunks: Vec<intone::Chunk>) -> Result<JsValue, JsValue> {
    let out: Vec<JsChunk> = chunks
        .into_iter()
        .map(|c| JsChunk {
            text: c.text,
            break_after: c.break_after.as_str(),
        })
        .collect();
    serde_wasm_bindgen::to_value(&out).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Normalize text into clean spoken prose. Pass a language code (`"en"`, `"auto"`) or an options object.
#[wasm_bindgen]
pub fn normalize(text: &str, options: JsValue) -> Result<String, JsValue> {
    let parsed = parse_options(options)?;
    Ok(intone::normalize(text, &parsed.opts))
}

/// Normalize and split text into TTS-ready chunks with `breakAfter` pause hints.
#[wasm_bindgen]
pub fn chunk(text: &str, options: JsValue) -> Result<JsValue, JsValue> {
    let parsed = parse_options(options)?;
    chunks_to_js(intone::chunk(text, parsed.chunk, &parsed.opts))
}

/// Incremental LLM-to-TTS streaming chunker (`push`, `flush`, `reset`).
#[wasm_bindgen]
pub struct StreamChunker {
    inner: CoreStreamChunker,
}

#[wasm_bindgen]
impl StreamChunker {
    #[wasm_bindgen(constructor)]
    pub fn new(options: JsValue) -> Result<StreamChunker, JsValue> {
        let parsed = parse_options(options)?;
        Ok(Self {
            inner: CoreStreamChunker::with_config(parsed.stream, parsed.opts),
        })
    }

    pub fn push(&mut self, delta: &str) -> Result<JsValue, JsValue> {
        chunks_to_js(self.inner.push(delta))
    }

    pub fn flush(&mut self) -> Result<JsValue, JsValue> {
        chunks_to_js(self.inner.flush())
    }

    pub fn reset(&mut self) {
        self.inner.reset();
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
        let inner = CorePosTagger::from_bytes(bytes).map_err(|e| JsValue::from_str(&e))?;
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
        serde_wasm_bindgen::to_value(&out).map_err(|e| JsValue::from_str(&e.to_string()))
    }
}

/// Detect the language of `text` using zero-ML script + trigram scoring.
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

/// Clean invisible control characters and normalize Unicode punctuation.
#[wasm_bindgen(js_name = cleanText)]
pub fn clean_text(text: &str, lang: Option<String>) -> String {
    intone::clean_text(text, lang.as_deref().unwrap_or("en"))
}

/// Return all 25 supported ISO-639 language codes.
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
    intone::tokenize_en(text)
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// Return the normalizer version string.
#[wasm_bindgen(js_name = normalizerVersion)]
pub fn normalizer_version() -> String {
    intone::NORMALIZER_VERSION.to_string()
}
