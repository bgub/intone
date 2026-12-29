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
//!     normalize("Dr. Chen arrives at 3:45 PM with $12.50.", "en")?,
//!     "Doctor Chen arrives at three forty-five P M with twelve dollars and fifty cents."
//! );
//! assert_eq!(detect_language("Guten Morgen, wie geht es dir?"), Some("de"));
//!
//! let chunks = chunk("Dr. Lu said hello.\n\nNext paragraph.", 40, "en")?;
//! assert_eq!(chunks.len(), 2);
//! assert_eq!(chunks[0].break_after, BreakKind::Paragraph);
//! # Ok::<_, intone::UnsupportedLanguage>(())
//! ```
//!
//! # Markdown, audio tags, and custom pronunciations
//!
//! ```
//! use intone::{normalize, Entry, Lexicon, Markdown, Options, TagMode, Tags};
//!
//! let opts = Options {
//!     markdown: Markdown::Strip,
//!     tags: Tags {
//!         parenthesized: TagMode::Strip,
//!         ..Default::default() // keeps SSML and [bracketed] tags
//!     },
//!     lexicon: Lexicon::from([
//!         ("kubectl", Entry::respell("kube control")),
//!         ("Pokka", Entry::ipa("pˈoʊkə")),
//!     ]),
//!     ..Options::new("en")
//! };
//!
//! assert_eq!(
//!     normalize("Run **kubectl** with Pokka [laughs] at $5 (sighs)!", &opts)?,
//!     "Run kube control with [Pokka](/pˈoʊkə/) [laughs] at five dollars!"
//! );
//! # Ok::<_, intone::UnsupportedLanguage>(())
//! ```
//!
//! # English part-of-speech tags
//!
//! ```
//! # #[cfg(feature = "embedded-en-pos")]
//! # {
//! let tagged = intone::pos::pos_tag("She read the book yesterday.");
//! assert_eq!(tagged[1], ("read", "VBD"));
//! # }
//! ```

#![forbid(unsafe_code)]

mod chunking;
mod language;
mod markup;
mod normalizer;
mod pipeline;
pub mod pos;
mod spans;
mod stream;

pub use chunking::{spoken_len, BreakKind, Chunk, ChunkConfig};
pub use language::{
    detect as detect_language, is_supported_language, UnsupportedLanguage, SUPPORTED_LANGUAGES,
};
pub use markup::{strip_markdown, Entry, IpaFormat, Lexicon, Markdown, TagMode, Tags};
pub use pipeline::{chunk, chunk_with, normalize, normalize_with_spans, IntoOptions, Options};
#[doc(hidden)]
pub use spans::Offsets;
pub use spans::{Normalized, Span};
pub use stream::StreamChunker;
