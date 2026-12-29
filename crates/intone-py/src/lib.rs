#![forbid(unsafe_code)]

use intone::{
    pos::EnPosTagger as CorePosTagger, ChunkConfig, Entry, IpaFormat, Lexicon, Markdown, Options,
    Offsets, StreamChunker as CoreStreamChunker, TagMode, UnsupportedLanguage,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyAny, PyDict, PyList};
use regex::Regex;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn cached_regex(pattern: &str) -> PyResult<Regex> {
    static CACHE: OnceLock<Mutex<HashMap<String, Regex>>> = OnceLock::new();
    let mutex = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = mutex.lock() {
        if let Some(re) = guard.get(pattern) {
            return Ok(re.clone());
        }
    }
    let re = Regex::new(pattern)
        .map_err(|e| PyValueError::new_err(format!("Invalid regex {pattern:?}: {e}")))?;
    if let Ok(mut guard) = mutex.lock() {
        if guard.len() < 256 {
            guard.insert(pattern.to_string(), re.clone());
        }
    }
    Ok(re)
}

fn lang_error(e: UnsupportedLanguage) -> PyErr {
    PyValueError::new_err(e.to_string())
}

fn parse_lexicon(dict: &Bound<'_, PyDict>) -> PyResult<Lexicon> {
    let mut entries = Vec::with_capacity(dict.len());
    for (k, v) in dict.iter() {
        let term: String = k.extract()?;
        let entry = if let Ok(spoken) = v.extract::<String>() {
            Entry::respell(spoken)
        } else if let Ok(d) = v.downcast::<PyDict>() {
            let cs = d
                .get_item("case_sensitive")?
                .map(|b| b.extract::<bool>())
                .transpose()?
                .unwrap_or(false);
            let spoken = d.get_item("spoken")?.map(|x| x.extract::<String>()).transpose()?;
            let ipa = d.get_item("ipa")?.map(|x| x.extract::<String>()).transpose()?;
            let entry = match (spoken, ipa) {
                (Some(spoken), None) => Entry::respell(spoken),
                (None, Some(ipa)) => Entry::ipa(ipa),
                _ => {
                    return Err(PyValueError::new_err(format!(
                        "Lexicon entry for {term:?} needs either 'spoken' or 'ipa'"
                    )))
                }
            };
            if cs {
                entry.case_sensitive()
            } else {
                entry
            }
        } else {
            return Err(PyValueError::new_err(format!(
                "Lexicon entry for {term:?} must be a string or dict with 'spoken'/'ipa'"
            )));
        };
        entries.push((term, entry));
    }
    Ok(entries.into_iter().collect())
}

#[allow(clippy::too_many_arguments)]
fn build_options(
    lang: &str,
    expand: bool,
    markdown: &str,
    tags: Option<HashMap<String, String>>,
    preserve_patterns: Option<Vec<String>>,
    lexicon: Option<&Bound<'_, PyAny>>,
    ipa_format: &str,
) -> PyResult<Options> {
    let mut opts = Options {
        lang: lang.to_string(),
        expand,
        markdown: markdown.parse::<Markdown>().map_err(PyValueError::new_err)?,
        ipa_format: ipa_format.parse::<IpaFormat>().map_err(PyValueError::new_err)?,
        ..Options::default()
    };
    if let Some(tag_map) = tags {
        for (kind, mode) in tag_map {
            let mode = mode.parse::<TagMode>().map_err(PyValueError::new_err)?;
            opts.tags.set(&kind, mode).map_err(PyValueError::new_err)?;
        }
    }
    if let Some(patterns) = preserve_patterns {
        for pat in patterns {
            opts.preserve_patterns.push(cached_regex(&pat)?);
        }
    }
    if let Some(lex_obj) = lexicon {
        let dict = lex_obj
            .downcast::<PyDict>()
            .map_err(|_| PyValueError::new_err("lexicon must be a dict"))?;
        opts.lexicon = parse_lexicon(dict)?;
    }
    Ok(opts)
}

/// `min_chars`: one number, or a ramp of them.
#[derive(FromPyObject)]
enum MinChars {
    One(usize),
    Ramp(Vec<usize>),
}

fn build_chunk_config(
    max_chars: usize,
    min_chars: Option<MinChars>,
    abbreviations: Option<Vec<String>>,
    spans: bool,
) -> ChunkConfig {
    ChunkConfig {
        max_chars,
        min_chars: min_chars.map(|m| match m {
            MinChars::One(n) => vec![n],
            MinChars::Ramp(ramp) => ramp,
        }),
        abbreviations: abbreviations.unwrap_or_default(),
        spans,
    }
}

/// `raw` is set if the caller asked for spans.
fn chunks_to_py<'py>(
    py: Python<'py>,
    chunks: Vec<intone::Chunk>,
    mut raw: Option<&mut Offsets>,
) -> PyResult<Bound<'py, PyList>> {
    let out = PyList::empty(py);
    for ch in chunks {
        let d = PyDict::new(py);
        if let Some(raw) = raw.as_mut() {
            d.set_item("spans", spans_to_py(py, ch.spans, raw, &ch.text)?)?;
        }
        d.set_item("text", ch.text)?;
        d.set_item("break_after", ch.break_after.as_str())?;
        out.append(d)?;
    }
    Ok(out)
}

fn tag_text_owned(tagger: &CorePosTagger, text: &str) -> Vec<(String, String)> {
    tagger
        .tag_text(text)
        .into_iter()
        .map(|(w, t)| (w.to_string(), t.to_string()))
        .collect()
}

/// Offsets into `text` as Python counts them, in characters.
fn py_offsets(text: impl Into<String>) -> Offsets {
    Offsets::new(text, |_| 1)
}

fn spans_to_py<'py>(
    py: Python<'py>,
    spans: Vec<intone::Span>,
    raw: &mut Offsets,
    norm: &str,
) -> PyResult<Bound<'py, PyList>> {
    let mut norm = py_offsets(norm);
    let out = PyList::empty(py);
    for span in spans {
        let d = PyDict::new(py);
        d.set_item("raw", span.raw)?;
        d.set_item("raw_start", raw.get(span.raw_start))?;
        d.set_item("raw_end", raw.get(span.raw_end))?;
        d.set_item("norm_start", norm.get(span.norm_start))?;
        d.set_item("norm_end", norm.get(span.norm_end))?;
        out.append(d)?;
    }
    Ok(out)
}

#[pyfunction]
#[pyo3(signature = (
    text,
    lang = "en",
    *,
    expand = true,
    markdown = "keep",
    tags = None,
    preserve_patterns = None,
    lexicon = None,
    ipa_format = "markdown",
))]
#[allow(clippy::too_many_arguments)]
fn normalize(
    py: Python<'_>,
    text: &str,
    lang: &str,
    expand: bool,
    markdown: &str,
    tags: Option<HashMap<String, String>>,
    preserve_patterns: Option<Vec<String>>,
    lexicon: Option<&Bound<'_, PyAny>>,
    ipa_format: &str,
) -> PyResult<String> {
    let opts = build_options(
        lang,
        expand,
        markdown,
        tags,
        preserve_patterns,
        lexicon,
        ipa_format,
    )?;
    py.allow_threads(|| intone::normalize(text, &opts))
        .map_err(lang_error)
}

#[pyfunction]
#[pyo3(signature = (
    text,
    lang = "en",
    *,
    expand = true,
    markdown = "keep",
    tags = None,
    preserve_patterns = None,
    lexicon = None,
    ipa_format = "markdown",
))]
#[allow(clippy::too_many_arguments)]
fn normalize_with_spans<'py>(
    py: Python<'py>,
    text: &str,
    lang: &str,
    expand: bool,
    markdown: &str,
    tags: Option<HashMap<String, String>>,
    preserve_patterns: Option<Vec<String>>,
    lexicon: Option<&Bound<'_, PyAny>>,
    ipa_format: &str,
) -> PyResult<Bound<'py, PyDict>> {
    let opts = build_options(
        lang,
        expand,
        markdown,
        tags,
        preserve_patterns,
        lexicon,
        ipa_format,
    )?;
    let norm = py
        .allow_threads(|| intone::normalize_with_spans(text, &opts))
        .map_err(lang_error)?;
    let spans = spans_to_py(py, norm.spans, &mut py_offsets(text), &norm.text)?;
    let out = PyDict::new(py);
    out.set_item("text", norm.text)?;
    out.set_item("spans", spans)?;
    Ok(out)
}

#[pyfunction]
#[pyo3(signature = (
    text,
    max_chars = 280,
    *,
    min_chars = None,
    abbreviations = None,
    spans = false,
    lang = "en",
    expand = true,
    markdown = "keep",
    tags = None,
    preserve_patterns = None,
    lexicon = None,
    ipa_format = "markdown",
))]
#[allow(clippy::too_many_arguments)]
fn chunk<'py>(
    py: Python<'py>,
    text: &str,
    max_chars: usize,
    min_chars: Option<MinChars>,
    abbreviations: Option<Vec<String>>,
    spans: bool,
    lang: &str,
    expand: bool,
    markdown: &str,
    tags: Option<HashMap<String, String>>,
    preserve_patterns: Option<Vec<String>>,
    lexicon: Option<&Bound<'_, PyAny>>,
    ipa_format: &str,
) -> PyResult<Bound<'py, PyList>> {
    let opts = build_options(
        lang,
        expand,
        markdown,
        tags,
        preserve_patterns,
        lexicon,
        ipa_format,
    )?;
    let cfg = build_chunk_config(max_chars, min_chars, abbreviations, spans);
    let chunks = py
        .allow_threads(|| intone::chunk(text, cfg, &opts))
        .map_err(lang_error)?;
    let mut raw = spans.then(|| py_offsets(text));
    chunks_to_py(py, chunks, raw.as_mut())
}

/// Stateful incremental LLM-to-TTS streaming chunker (`push(delta)` / `flush()` / `reset()`).
#[pyclass(name = "StreamChunker")]
struct PyStreamChunker {
    inner: CoreStreamChunker,
    /// Set if spans are on.
    raw: Option<Offsets>,
}

#[pymethods]
impl PyStreamChunker {
    #[new]
    #[pyo3(signature = (
        lang = "en",
        *,
        max_chars = 280,
        min_chars = None,
        abbreviations = None,
        spans = false,
        expand = true,
        markdown = "keep",
        tags = None,
        preserve_patterns = None,
        lexicon = None,
        ipa_format = "markdown",
    ))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        lang: &str,
        max_chars: usize,
        min_chars: Option<MinChars>,
        abbreviations: Option<Vec<String>>,
        spans: bool,
        expand: bool,
        markdown: &str,
        tags: Option<HashMap<String, String>>,
        preserve_patterns: Option<Vec<String>>,
        lexicon: Option<&Bound<'_, PyAny>>,
        ipa_format: &str,
    ) -> PyResult<Self> {
        let opts = build_options(
            lang,
            expand,
            markdown,
            tags,
            preserve_patterns,
            lexicon,
            ipa_format,
        )?;
        let cfg = build_chunk_config(max_chars, min_chars, abbreviations, spans);
        Ok(Self {
            raw: spans.then(|| py_offsets("")),
            inner: CoreStreamChunker::new(cfg, opts).map_err(lang_error)?,
        })
    }

    fn push<'py>(&mut self, py: Python<'py>, delta: &str) -> PyResult<Bound<'py, PyList>> {
        if let Some(raw) = &mut self.raw {
            raw.push(delta);
        }
        let chunks = self.inner.push(delta);
        chunks_to_py(py, chunks, self.raw.as_mut())
    }

    fn flush<'py>(&mut self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let chunks = self.inner.flush();
        chunks_to_py(py, chunks, self.raw.as_mut())
    }

    fn reset(&mut self) {
        self.inner.reset();
        self.raw = self.raw.take().map(|_| py_offsets(""));
    }
}

/// Tokenize and tag English text with Penn Treebank POS tags using the bundled 1.22 MB model.
#[pyfunction]
fn pos_tag(text: &str) -> Vec<(String, String)> {
    tag_text_owned(CorePosTagger::embedded(), text)
}

/// Compact int8 Averaged Perceptron English POS tagger (for custom models or pre-tokenized input).
#[pyclass(name = "EnPosTagger")]
struct PyEnPosTagger {
    inner: TaggerStorage,
}

enum TaggerStorage {
    Embedded(&'static CorePosTagger),
    Owned(CorePosTagger),
}

impl TaggerStorage {
    fn as_ref(&self) -> &CorePosTagger {
        match self {
            TaggerStorage::Embedded(t) => t,
            TaggerStorage::Owned(t) => t,
        }
    }
}

#[pymethods]
impl PyEnPosTagger {
    #[staticmethod]
    fn embedded() -> Self {
        Self {
            inner: TaggerStorage::Embedded(CorePosTagger::embedded()),
        }
    }

    #[staticmethod]
    fn from_file(path: &str) -> PyResult<Self> {
        Ok(Self {
            inner: TaggerStorage::Owned(CorePosTagger::from_file(path).map_err(PyValueError::new_err)?),
        })
    }

    #[staticmethod]
    fn from_bytes(data: &[u8]) -> PyResult<Self> {
        Ok(Self {
            inner: TaggerStorage::Owned(CorePosTagger::from_bytes(data).map_err(PyValueError::new_err)?),
        })
    }

    fn tag(&self, tokens: Vec<String>) -> Vec<String> {
        let refs: Vec<&str> = tokens.iter().map(String::as_str).collect();
        self.inner
            .as_ref()
            .tag(&refs)
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    fn tag_text(&self, text: &str) -> Vec<(String, String)> {
        tag_text_owned(self.inner.as_ref(), text)
    }
}

#[pyfunction]
fn detect_language(text: &str) -> Option<&'static str> {
    intone::detect_language(text)
}

#[pyfunction]
fn spoken_len(text: &str) -> usize {
    intone::spoken_len(text)
}

#[pyfunction]
fn strip_markdown(text: &str) -> String {
    intone::strip_markdown(text)
}

#[pyfunction]
fn tokenize_en(text: &str) -> Vec<String> {
    intone::pos::tokenize_en(text)
        .into_iter()
        .map(str::to_string)
        .collect()
}

#[pyfunction]
fn is_supported_language(lang: &str) -> bool {
    intone::is_supported_language(lang)
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyStreamChunker>()?;
    m.add_class::<PyEnPosTagger>()?;
    m.add_function(wrap_pyfunction!(normalize, m)?)?;
    m.add_function(wrap_pyfunction!(normalize_with_spans, m)?)?;
    m.add_function(wrap_pyfunction!(chunk, m)?)?;
    m.add_function(wrap_pyfunction!(pos_tag, m)?)?;
    m.add_function(wrap_pyfunction!(detect_language, m)?)?;
    m.add_function(wrap_pyfunction!(spoken_len, m)?)?;
    m.add_function(wrap_pyfunction!(strip_markdown, m)?)?;
    m.add_function(wrap_pyfunction!(tokenize_en, m)?)?;
    m.add_function(wrap_pyfunction!(is_supported_language, m)?)?;
    m.add("SUPPORTED_LANGUAGES", intone::SUPPORTED_LANGUAGES.to_vec())?;
    Ok(())
}
