//! Incremental LLM-to-TTS streaming chunker (`StreamChunker`).
//!
//! Accepts streamed text deltas (`push`) and uses the `min_chars` ramp (default `[20, 60, 120]`)
//! to flush chunk 1 at the first safe clause or sentence for low time-to-first-audio, then build
//! larger multi-sentence chunks while earlier audio plays — protecting open Markdown fences,
//! tags, abbreviations, and quote attributions.

use crate::chunking::{
    is_clause_boundary, ramp_at, sentence_cut_pos, spoken_len, split_spoken, trailing_break,
    BreakKind, Chunk, ChunkConfig, MarkupTracker,
};
use crate::language::{Locale, UnsupportedLanguage};
use crate::markup::Markdown;
use crate::pipeline::{
    normalize_as, normalize_paragraphs, normalize_paragraphs_traced, normalize_traced, IntoOptions,
    Options,
};
use crate::spans::{distribute, Normalized};

const DEFAULT_RAMP: &[usize] = &[20, 60, 120];

/// With `"auto"`, hold back the first chunk until the language is clear or this much text is in.
const MAX_DETECTION_WAIT: usize = 80;

/// Stateful incremental normalizer & chunker for streaming LLM token deltas into TTS.
#[derive(Debug, Clone)]
pub struct StreamChunker {
    opts: Options,
    max_chars: usize,
    ramp: Vec<usize>,
    abbreviations: Vec<String>,
    /// `None` when detecting the language (`"auto"`).
    fixed_locale: Option<Locale>,
    detected_locale: Option<Locale>,
    spans: bool,
    buf: String,
    /// Bytes of the stream before `buf`.
    consumed: usize,
    emitted: usize,
}

impl StreamChunker {
    /// Pass either a number (`max_chars`) or a [`ChunkConfig`], and a language or [`Options`].
    ///
    /// With `"auto"`, the first chunk waits until the text makes the language clear (or about 80
    /// characters are in), and that language is kept until [`reset`]. Until it is clear, text is
    /// read as English.
    ///
    /// [`reset`]: Self::reset
    pub fn new<'a>(
        config: impl Into<ChunkConfig>,
        options: impl IntoOptions<'a>,
    ) -> Result<Self, UnsupportedLanguage> {
        let cfg = config.into();
        let opts = options.into_options().into_owned();
        Ok(Self {
            fixed_locale: Locale::parse(&opts.lang)?,
            detected_locale: None,
            opts,
            max_chars: cfg.max_chars,
            ramp: cfg.min_chars.unwrap_or_else(|| DEFAULT_RAMP.to_vec()),
            abbreviations: cfg.abbreviations,
            spans: cfg.spans,
            buf: String::new(),
            consumed: 0,
            emitted: 0,
        })
    }

    /// Discard buffered text and start a new stream with the same configuration.
    pub fn reset(&mut self) {
        self.buf.clear();
        self.consumed = 0;
        self.emitted = 0;
        self.detected_locale = None;
    }

    /// The stream's language, or `None` if the buffered text doesn't settle it yet.
    fn locale(&mut self) -> Option<Locale> {
        if self.fixed_locale.or(self.detected_locale).is_none() {
            self.detected_locale = Locale::detect(&self.buf);
        }
        self.fixed_locale.or(self.detected_locale)
    }

    /// Resolve and lock the stream's language for `"auto"` until [`reset`].
    fn resolve_locale(&mut self) -> Locale {
        let locale = self.locale().unwrap_or_default();
        if self.fixed_locale.is_none() {
            self.detected_locale = Some(locale);
        }
        locale
    }

    fn inside_open_code_fence(&self) -> bool {
        self.opts.markdown == Markdown::Strip && !self.buf.matches("```").count().is_multiple_of(2)
    }

    /// Feed a streamed text delta (e.g. one LLM token) and return any newly ready normalized [`Chunk`]s.
    pub fn push(&mut self, delta: &str) -> Vec<Chunk> {
        if delta.is_empty() {
            return Vec::new();
        }
        self.buf.push_str(delta);

        let mut out = Vec::new();
        while !self.buf.is_empty() && !self.inside_open_code_fence() {
            let min_target = ramp_at(&self.ramp, self.emitted).min(self.max_chars);
            let Some((cut_byte, brk)) = self.find_safe_cut(min_target, self.emitted == 0) else {
                break;
            };
            if self.opts.expand
                && self.locale().is_none()
                && self.emitted == 0
                && spoken_len(&self.buf) < MAX_DETECTION_WAIT
            {
                break;
            }
            let locale = self.resolve_locale();
            let rest = self.buf[cut_byte..]
                .trim_start_matches([' ', '\t', '\r', '\n'])
                .to_string();
            let taken = self.buf.len() - rest.len();
            let raw_piece = std::mem::replace(&mut self.buf, rest);
            self.emit_normalized(&raw_piece[..cut_byte], brk, locale, &mut out);
            self.consumed += taken;
        }
        out
    }

    /// Flush all remaining buffered text at the end of a stream and return the final [`Chunk`]s.
    pub fn flush(&mut self) -> Vec<Chunk> {
        if self.buf.trim().is_empty() {
            self.consumed += self.buf.len();
            self.buf.clear();
            return Vec::new();
        }
        let locale = self.resolve_locale();
        let remaining = std::mem::take(&mut self.buf);
        let norm = if self.spans {
            self.count_from_stream_start(normalize_paragraphs_traced(&remaining, locale, &self.opts))
        } else {
            without_spans(normalize_paragraphs(&remaining, locale, &self.opts))
        };
        let mut chunks = split_spoken(
            &norm.text,
            self.max_chars,
            // Continue the ramp where `push` left off
            &self.ramp[self.emitted.min(self.ramp.len().saturating_sub(1))..],
            &self.abbreviations,
        );
        distribute(&norm.spans, &norm.text, &mut chunks);
        self.consumed += remaining.len();
        self.emitted += chunks.len();
        chunks
    }

    /// Count raw offsets from the start of the stream instead of the start of the buffer.
    fn count_from_stream_start(&self, mut norm: Normalized) -> Normalized {
        for span in &mut norm.spans {
            span.raw_start += self.consumed;
            span.raw_end += self.consumed;
        }
        norm
    }

    fn emit_normalized(
        &mut self,
        raw: &str,
        brk: BreakKind,
        locale: Locale,
        out: &mut Vec<Chunk>,
    ) {
        let norm = if self.spans {
            self.count_from_stream_start(normalize_traced(raw, locale, &self.opts))
        } else {
            without_spans(normalize_as(raw, locale, &self.opts))
        };
        if norm.text.is_empty() {
            return;
        }
        // Expanding numbers can push a piece past the limit. Split the normalized text as is:
        // normalizing it again would rewrite preserved tags and rendered IPA.
        let mut chunks = if spoken_len(&norm.text) <= self.max_chars {
            vec![Chunk {
                text: norm.text.clone(),
                break_after: brk,
                spans: Vec::new(),
            }]
        } else {
            split_spoken(&norm.text, self.max_chars, &[], &self.abbreviations)
        };
        distribute(&norm.spans, &norm.text, &mut chunks);
        if let Some(last) = chunks.last_mut() {
            last.break_after = match brk {
                BreakKind::Paragraph => brk,
                _ => trailing_break(&last.text, brk),
            };
        }
        self.emitted += chunks.len();
        out.append(&mut chunks);
    }

    /// Single-pass scan for the earliest safe cut point (blank-line paragraph, sentence, or
    /// chunk-0 clause once `min_target` is reached, with `max_chars` overflow fallback).
    fn find_safe_cut(&self, min_target: usize, allow_clause: bool) -> Option<(usize, BreakKind)> {
        let s = self.buf.as_str();
        let bytes = s.as_bytes();
        let mut tracker = MarkupTracker::default();
        let mut last_clause: Option<usize> = None;
        let mut last_word: Option<usize> = None;

        for (i, c) in s.char_indices() {
            let end = i + c.len_utf8();
            tracker.advance_span(bytes, i, end);
            if tracker.inside() {
                continue;
            }
            let rest = &s[end..];

            // Blank-line paragraph break (`\n\n` or `\r\n\r\n`)
            if c == '\n' {
                let ws_trimmed = rest.trim_start_matches([' ', '\t', '\r']);
                if ws_trimmed.starts_with('\n') && !s[..i].trim().is_empty() {
                    let cut = s.len() - ws_trimmed[1..].len();
                    return Some((cut, BreakKind::Paragraph));
                }
            }

            if rest.starts_with(char::is_whitespace) && !c.is_whitespace() {
                last_word = Some(end);
            }
            if is_clause_boundary(c, rest) {
                last_clause = Some(end);
                if allow_clause && !rest.trim().is_empty() && spoken_len(s[..end].trim()) >= min_target {
                    return Some((end, BreakKind::Clause));
                }
            }
            if let Some(cut_pos) =
                sentence_cut_pos(s, 0, end, c, true, &self.abbreviations)
            {
                if spoken_len(s[..cut_pos].trim()) >= min_target {
                    return Some((cut_pos, BreakKind::Sentence));
                }
            }
        }

        if spoken_len(s.trim()) > self.max_chars {
            if let Some(pos) = last_clause {
                if spoken_len(s[..pos].trim()) >= min_target.min(self.max_chars / 2) {
                    return Some((pos, BreakKind::Clause));
                }
            }
            if let Some(pos) = last_word {
                return Some((pos, BreakKind::None));
            }
        }
        None
    }
}

fn without_spans(text: String) -> Normalized {
    Normalized {
        text,
        spans: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_llm_deltas_with_multi_step_schedule_and_normalization() {
        let opts = Options {
            markdown: Markdown::Strip,
            ..Options::new("en")
        };
        let mut stream = StreamChunker::new(
            ChunkConfig {
                max_chars: 180,
                min_chars: Some(vec![15, 45, 90]),
                ..Default::default()
            },
            &opts,
        )
        .unwrap();

        let deltas = [
            "Hello **Dr.",
            " Chen**, ",
            "your order is $12.50. ",
            "It arrives at 3:45 PM. ",
            "\"Wait!\" she said. ",
            "That is great news. ",
            "Everything is packed cleanly. ",
            "See you soon!",
        ];
        let mut emitted = Vec::new();
        for d in deltas {
            emitted.extend(stream.push(d));
        }
        emitted.extend(stream.flush());

        assert!(emitted.len() >= 3, "{emitted:?}");
        assert_eq!(emitted[0].text, "Hello Doctor Chen,");
        assert_eq!(emitted[0].break_after, BreakKind::Clause);
        assert!(emitted[1].text.len() >= 45, "{emitted:?}");
        let joined = emitted
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(joined.contains("twelve dollars and fifty cents"), "{joined}");
        assert!(joined.contains("\"Wait!\" she said."), "{joined}");
        assert!(joined.contains("See you soon!"), "{joined}");
    }

    #[test]
    fn stream_waits_for_closed_code_fence_and_blank_line_paragraph() {
        let opts = Options {
            markdown: Markdown::Strip,
            ..Options::new("en")
        };
        let mut stream = StreamChunker::new(280, &opts).unwrap();
        assert!(stream.push("Intro sentence.\n\n```rust\nlet x = 1;").is_empty());
        let mut all = stream.push("\n```\n\nAfter code.");
        all.extend(stream.flush());
        let texts: Vec<&str> = all.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, vec!["Intro sentence.", "After code."]);
        assert_eq!(all[0].break_after, BreakKind::Paragraph);
    }

    #[test]
    fn auto_stream_locks_fallback_locale_until_reset() {
        let mut stream = StreamChunker::new(
            ChunkConfig {
                max_chars: 200,
                min_chars: Some(vec![10]),
                ..Default::default()
            },
            "auto",
        )
        .unwrap();
        // >80 characters with no clear language forces English fallback on chunk 1.
        let ambiguous = "11111 22222 33333 44444 55555 66666 77777 88888 99999. 12345 67890 12345 67890 12345. ";
        let first = stream.push(ambiguous);
        assert!(!first.is_empty());
        // Locked to English until reset(), so subsequent German stays English-normalized.
        let later = [
            stream.push("Guten Morgen, es kostet 12,50 €."),
            stream.flush(),
        ]
        .concat();
        let later_text = later.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" ");
        assert!(later_text.contains("twelve") && !later_text.contains("zwölf"), "{later_text}");

        // After reset(), German is detected cleanly again.
        stream.reset();
        let after_reset = [
            stream.push("Guten Morgen, es kostet 12,50 €."),
            stream.flush(),
        ]
        .concat();
        let reset_text = after_reset.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" ");
        assert!(reset_text.contains("zwölf Euro fünfzig"), "{reset_text}");
    }
}
