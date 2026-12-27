//! Incremental LLM-to-TTS streaming chunker (`StreamChunker`).
//!
//! Accepts streamed text deltas (`push`) and uses a multi-step minimum-length `schedule`
//! (default `[20, 60, 120]`) to flush chunk 1 quickly at the first safe clause/sentence for low
//! time-to-first-audio (TTFA), then ramp up to larger multi-sentence chunks while earlier audio
//! plays out loud — protecting open Markdown fences, tags, abbreviations, and quote attributions.

use crate::chunking::{
    is_clause_boundary, sentence_cut_pos, spoken_len, trailing_break, BreakKind, Chunk,
    ChunkConfig, MarkupTracker,
};
use crate::language::detect as detect_language;
use crate::markup::Markdown;
use crate::pipeline::{chunk, normalize, IntoOptions, Options};

/// Configuration for [`StreamChunker`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamConfig {
    /// Maximum length per emitted chunk (default `280`).
    pub max_chars: usize,
    /// Multi-step minimum-length ramp for chunks `0, 1, 2, ...` (default `vec![20, 60, 120]`).
    ///
    /// Chunk `k` waits until at least `schedule[k.min(schedule.len() - 1)]` characters/units
    /// accumulate before cutting at the next safe boundary (clause or sentence for chunk 0;
    /// sentence or paragraph for chunks `1+`). An empty schedule means `0` (flush at every sentence).
    pub schedule: Vec<usize>,
    /// Weight CJK/Hangul syllables at 2.5× Latin chars ([`spoken_len`]) when measuring budgets.
    pub weighted: bool,
    /// Optional domain-specific abbreviations (e.g. `["Art.", "q.d.", "ст."]`) that will not
    /// trigger sentence splits when followed by a period. Default: empty.
    pub abbreviations: Vec<String>,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            max_chars: 280,
            schedule: vec![20, 60, 120],
            weighted: false,
            abbreviations: Vec::new(),
        }
    }
}

/// Stateful incremental normalizer & chunker for streaming LLM token deltas into TTS.
#[derive(Debug, Clone)]
pub struct StreamChunker {
    opts: Options,
    cfg: StreamConfig,
    buf: String,
    emitted: usize,
    locked_lang: Option<String>,
}

impl StreamChunker {
    /// Create a [`StreamChunker`] with default [`StreamConfig`] (`schedule = [20, 60, 120]`,
    /// `max_chars = 280`).
    pub fn new<'a>(options: impl IntoOptions<'a>) -> Self {
        Self::with_config(StreamConfig::default(), options)
    }

    /// Create a [`StreamChunker`] with explicit [`StreamConfig`] and normalization [`Options`].
    pub fn with_config<'a>(config: StreamConfig, options: impl IntoOptions<'a>) -> Self {
        Self {
            opts: options.into_options().into_owned(),
            cfg: config,
            buf: String::new(),
            emitted: 0,
            locked_lang: None,
        }
    }

    /// Reset internal buffer and state (reusing configuration).
    pub fn reset(&mut self) {
        self.buf.clear();
        self.emitted = 0;
        self.locked_lang = None;
    }

    fn min_target_for_next(&self) -> usize {
        self.cfg
            .schedule
            .get(self.emitted)
            .or_else(|| self.cfg.schedule.last())
            .copied()
            .unwrap_or(0)
            .min(self.cfg.max_chars)
    }

    fn measure(&self, s: &str) -> usize {
        if self.cfg.weighted {
            spoken_len(s)
        } else {
            s.chars().count()
        }
    }

    fn effective_opts(&mut self, sample: &str) -> Options {
        let mut o = self.opts.clone();
        if o.lang.eq_ignore_ascii_case("auto") {
            if self.locked_lang.is_none() {
                self.locked_lang = detect_language(sample).map(str::to_string);
            }
            if let Some(ref lang) = self.locked_lang {
                o.lang = lang.clone();
            }
        }
        o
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
            let min_target = self.min_target_for_next();
            let Some((cut_byte, brk)) = self.find_safe_cut(min_target, self.emitted == 0) else {
                break;
            };
            let raw_piece = self.buf[..cut_byte].to_string();
            self.buf = self.buf[cut_byte..]
                .trim_start_matches([' ', '\t', '\r', '\n'])
                .to_string();
            self.emit_normalized(&raw_piece, brk, &mut out);
        }
        out
    }

    /// Flush all remaining buffered text at the end of a stream and return the final [`Chunk`]s.
    pub fn flush(&mut self) -> Vec<Chunk> {
        if self.buf.trim().is_empty() {
            self.buf.clear();
            return Vec::new();
        }
        let remaining = std::mem::take(&mut self.buf);
        let opts = self.effective_opts(&remaining);
        let chunks = chunk(
            &remaining,
            ChunkConfig {
                max_chars: self.cfg.max_chars,
                min_chars: self.min_target_for_next(),
                by_sentence: true,
                weighted: self.cfg.weighted,
                abbreviations: self.cfg.abbreviations.clone(),
            },
            &opts,
        );
        self.emitted += chunks.len();
        chunks
    }

    fn emit_normalized(&mut self, raw: &str, brk: BreakKind, out: &mut Vec<Chunk>) {
        let opts = self.effective_opts(raw);
        let norm = normalize(raw, &opts);
        if norm.is_empty() {
            return;
        }
        if self.measure(&norm) <= self.cfg.max_chars {
            let break_after = if brk == BreakKind::Paragraph {
                BreakKind::Paragraph
            } else {
                trailing_break(&norm, brk)
            };
            self.emitted += 1;
            out.push(Chunk {
                text: norm,
                break_after,
            });
            return;
        }
        let mut sub = chunk(
            &norm,
            ChunkConfig {
                max_chars: self.cfg.max_chars,
                min_chars: 0,
                by_sentence: true,
                weighted: self.cfg.weighted,
                abbreviations: self.cfg.abbreviations.clone(),
            },
            Options::new(opts.lang),
        );
        if brk == BreakKind::Paragraph {
            if let Some(last) = sub.last_mut() {
                last.break_after = BreakKind::Paragraph;
            }
        }
        self.emitted += sub.len();
        out.extend(sub);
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
                if allow_clause && !rest.trim().is_empty() && self.measure(s[..end].trim()) >= min_target {
                    return Some((end, BreakKind::Clause));
                }
            }
            if let Some(cut_pos) =
                sentence_cut_pos(s, 0, end, c, true, &self.cfg.abbreviations)
            {
                if self.measure(s[..cut_pos].trim()) >= min_target {
                    return Some((cut_pos, BreakKind::Sentence));
                }
            }
        }

        if self.measure(s.trim()) > self.cfg.max_chars {
            if let Some(pos) = last_clause {
                if self.measure(s[..pos].trim()) >= min_target.min(self.cfg.max_chars / 2) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_llm_deltas_with_multi_step_schedule_and_normalization() {
        let opts = Options {
            markdown: Markdown::Strip,
            ..Options::new("en")
        };
        let mut stream = StreamChunker::with_config(
            StreamConfig {
                max_chars: 180,
                schedule: vec![15, 45, 90],
                weighted: false,
                abbreviations: Vec::new(),
            },
            &opts,
        );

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
        let mut stream = StreamChunker::new(&opts);
        assert!(stream.push("Intro sentence.\n\n```rust\nlet x = 1;").is_empty());
        let mut all = stream.push("\n```\n\nAfter code.");
        all.extend(stream.flush());
        let texts: Vec<&str> = all.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, vec!["Intro sentence.", "After code."]);
        assert_eq!(all[0].break_after, BreakKind::Paragraph);
    }
}
