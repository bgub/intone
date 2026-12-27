//! `intone` — Fast, zero-ML-dependency, `#![forbid(unsafe_code)]` pure-Rust TTS text
//! normalizer, markup/tag handler, pronunciation lexicon, sentence chunker, language
//! detector, and compact English POS tagger.
//!
//! Compiles cleanly to native CPU and `wasm32-unknown-unknown` with zero Python,
//! C/C++, or ML framework dependencies.
//!
//! # Quick start
//!
//! ```
//! use intone::{chunk, detect_language, normalize, BreakKind};
//!
//! assert_eq!(
//!     normalize("Dr. Chen arrives at 3:45 PM with $12.50.", "en"),
//!     "Doctor Chen arrives at three forty-five P M with twelve dollars and fifty cents."
//! );
//! assert_eq!(detect_language("Guten Morgen, wie geht es dir?"), Some("de"));
//!
//! let chunks = chunk("Dr. Lu said hello.\n\nNext paragraph.", 40, "en");
//! assert_eq!(chunks.len(), 2);
//! assert_eq!(chunks[0].break_after, BreakKind::Paragraph);
//! ```
//!
//! # Configured pipeline (Markdown, audio tags, custom respellings & IPA)
//!
//! ```
//! use intone::{
//!     normalize, Entry, IpaFormat, Lexicon, Markdown, Options, TagMode, TagPreset,
//! };
//!
//! let opts = Options {
//!     lang: "en".into(),
//!     markdown: Markdown::Strip,
//!     tags: vec![
//!         (TagPreset::Bracketed, TagMode::Preserve),
//!         (TagPreset::Parenthesized, TagMode::Strip),
//!     ],
//!     lexicon: Lexicon::from([
//!         ("kubectl", Entry::respell_ci("kube control")),
//!         ("Pokka", Entry::ipa("pˈoʊkə")),
//!     ]),
//!     ipa_format: IpaFormat::Markdown,
//!     ..Default::default()
//! };
//!
//! assert_eq!(
//!     normalize("Run **kubectl** with Pokka [laughs] at $5 (sighs)!", &opts),
//!     "Run kube control with [Pokka](/pˈoʊkə/) [laughs] at five dollars!"
//! );
//! ```
//!
//! # Embedded English POS tagger
//!
//! ```
//! # #[cfg(feature = "embedded-en-pos")]
//! # {
//! let tagged = intone::pos_tag("She read the book yesterday.");
//! assert_eq!(tagged[1], ("read", "VBD"));
//! # }
//! ```

#![forbid(unsafe_code)]

pub mod chunking;
pub mod language;
pub mod markup;
pub mod normalizer;
pub mod pipeline;
pub mod pos_tagger;
pub mod stream;

pub use chunking::{
    chunk_with_breaks, split as split_chunks, split_by_chars, spoken_len, BreakKind, Chunk,
    ChunkConfig,
};
pub use language::detect as detect_language;
pub use markup::{
    strip_markdown, Entry, IpaFormat, Lexicon, Markdown, Pronunciation, TagMode, TagPreset,
};
pub use normalizer::{
    clean_text, is_supported_language, normalize_with, NormalizeOptions, NORMALIZER_VERSION,
    SUPPORTED_LANGUAGES,
};
pub use pipeline::{chunk, chunk_with, normalize, IntoOptions, Options};
#[cfg(feature = "embedded-en-pos")]
pub use pos_tagger::pos_tag;
pub use pos_tagger::{tokenize_en, EnPosTagger};
pub use stream::{StreamChunker, StreamConfig};
