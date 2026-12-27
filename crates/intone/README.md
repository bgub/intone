# intone

Fast, zero-ML-dependency, `#![forbid(unsafe_code)]` multilingual TTS text normalizer, markup/tag handler, pronunciation lexicon, sentence & streaming LLM chunker, language detector, and compact English POS tagger.

Compiles cleanly to native CPU and `wasm32-unknown-unknown` with zero Python, C/C++, or ML framework dependencies.

## Features

- **25 languages**: `en`, `fr`, `es`, `pt`, `de`, `cs`, `it`, `ru`, `uk`, `pl`, `nl`, `sv`, `tr`, `ar`, `fa`, `ur`, `hi`, `bn`, `th`, `vi`, `id`, `zh`, `yue`, `ja`, `ko` (plus regional tags like `"en-GB"` and `"auto"` language detection; `detect_language` returns `None` when text is too short or ambiguous to tell, and `"auto"` then reads it as English).
- **Rich text normalization**: numbers, ordinals, decimals, currencies, percentages, dates, times, URLs, emails, versions, phone numbers, units, and abbreviations — or set `expand: false` for LLM-based TTS engines (Gemini, ElevenLabs v3) to keep only cleanup, Markdown stripping, tag handling, lexicons, and chunking.
- **Functional `Options` pipeline (`normalize`, `chunk`, `chunk_with`)**:
  - **Markdown stripping** (`Markdown::Strip`) for LLM-to-TTS streaming.
  - **Audio / SSML / stage-direction tags** (`Tags`): preserve, strip, or normalize each kind. SSML and `[bracketed]` tags are preserved by default.
  - **Custom pronunciation lexicon**: spoken respellings (`Entry::respell`) and IPA overrides (`Entry::ipa`) rendered as Markdown `[word](/ipa/)`, SSML `<phoneme>`, `/ipa/`, raw IPA, or custom templates.
  - **Multilingual chunking**: abbreviation-, quote-, and markup-safe sentence/clause chunker with `min_chars` fragment merging, balanced oversized splits, and `BreakKind` pause hints.
- **Compact English POS tagger (`intone::pos`)**: `1.22 MB` int8 Averaged Perceptron (`embedded-en-pos` feature, Penn Treebank tags) for heteronym disambiguation (`read`, `lead`, `live`, `wind`, etc.).

## Quick Start

```rust
use intone::{
    chunk, normalize, pos::pos_tag, ChunkConfig, Entry, Lexicon, Markdown, Options, StreamChunker,
    TagMode, Tags,
};

// Pass a language ("en", "en-GB", "auto", ...) directly
let s = normalize("Dr. Chen arrives at 3:45 PM with $12.50.", "en")?;

// Or reusable options
let opts = Options {
    markdown: Markdown::Strip,
    tags: Tags {
        parenthesized: TagMode::Strip,
        ..Default::default() // keeps SSML and [bracketed] tags
    },
    lexicon: Lexicon::from([
        ("kubectl", Entry::respell("kube control")),
        ("API", Entry::respell("A P I").case_sensitive()),
        ("Pokka", Entry::ipa("pˈoʊkə")),
    ]),
    ..Options::new("en")
};
assert_eq!(
    normalize("Run **kubectl** with Pokka [laughs] for $12.50 (sighs)!", &opts)?,
    "Run kube control with [Pokka](/pˈoʊkə/) [laughs] for twelve dollars and fifty cents!"
);

// Batch chunking: a plain number sets max_chars
let chunks = chunk("Hi. Dr. Chen arrived.\n\nNext paragraph.", 280, &opts)?;

let config = ChunkConfig {
    min_chars: Some(vec![25]),
    abbreviations: vec!["Art.".into(), "q.d.".into()],
    ..Default::default()
};
let chunks = chunk("Hi. See Art. 5 for details.", config, &opts)?;

// Streaming LLM -> TTS chunking
let mut stream = StreamChunker::new(280, &opts)?;
for delta in ["Hello **Dr.", " Chen**, ", "your order is $12.50."] {
    for ch in stream.push(delta) {
        println!("[{:?}] {}", ch.break_after, ch.text);
    }
}
for ch in stream.flush() {
    println!("[{:?}] {}", ch.break_after, ch.text);
}

// English POS tagger (`embedded-en-pos` feature)
assert_eq!(pos_tag("She read the book yesterday.")[1], ("read", "VBD"));
```

To measure chunks with your model's tokenizer instead of characters, use `chunk_with(text, config, &opts, count_tokens)`.

## Optional Features

- `embedded-en-pos`: embeds the `1.22 MB` gzip-compressed `en_pos.bin.gz` English POS tagger so `intone::pos::pos_tag(...)` and `EnPosTagger::embedded()` work with zero external files.

## License

Apache-2.0. See [LICENSE](https://github.com/bgub/intone/blob/main/LICENSE) and [LICENSES.md](https://github.com/bgub/intone/blob/main/crates/intone/assets/LICENSES.md) for POS tagger and language profile attributions.
