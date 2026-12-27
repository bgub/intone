# intone

Fast, zero-ML-dependency, `#![forbid(unsafe_code)]` multilingual TTS text normalizer, markup/tag handler, pronunciation lexicon, sentence chunker, language detector, and compact English POS tagger.

Compiles cleanly to native CPU and `wasm32-unknown-unknown` with zero Python, C/C++, or ML framework dependencies.

## Features

- **25 languages**: `en`, `fr`, `es`, `pt`, `de`, `cs`, `it`, `ru`, `uk`, `pl`, `nl`, `sv`, `tr`, `ar`, `fa`, `ur`, `hi`, `bn`, `th`, `vi`, `id`, `zh`, `yue`, `ja`, `ko` (plus `"auto"` script + trigram language detection).
- **Rich text normalization**: numbers, ordinals, decimals, currencies, percentages, dates, times, URLs, emails, versions, phone numbers, units, and abbreviations.
- **Functional `Options` pipeline (`normalize`, `chunk`, `chunk_with`)**:
  - **Markdown stripping** (`Markdown::Strip`) for LLM-to-TTS streaming.
  - **Audio / SSML / stage-direction tags** (`TagPreset::Ssml`, `Bracketed`, `AngleTags`, `Parenthesized`) in `Preserve` or `Strip` mode.
  - **Custom pronunciation lexicon**: spoken respellings (`Entry::respell` / `Entry::respell_ci`) and IPA overrides (`Entry::ipa` / `Entry::ipa_ci`) rendered as Markdown `[word](/ipa/)`, SSML `<phoneme>`, `/ipa/`, raw IPA, or custom templates.
  - **Multilingual chunking**: abbreviation-, quote-, and markup-safe sentence/clause chunker with `min_chars` fragment merging, balanced oversized splits, and `BreakKind` pause hints.
- **Compact English POS tagger (`pos_tag`, `EnPosTagger`)**: `1.22 MB` int8 Averaged Perceptron (`embedded-en-pos` feature) with Misaki heteronym helpers (`read`, `lead`, `live`, `wind`, `Polish`/`polish`, `used to`, etc.).

## Quick Start

```rust
use intone::{
    chunk, normalize, Entry, IpaFormat, Lexicon, Markdown, Options, TagMode, TagPreset,
};

let opts = Options {
    lang: "en".into(),
    markdown: Markdown::Strip,
    tags: vec![
        (TagPreset::Bracketed, TagMode::Preserve),
        (TagPreset::Parenthesized, TagMode::Strip),
    ],
    lexicon: Lexicon::from([
        ("kubectl", Entry::respell_ci("kube control")),
        ("Pokka", Entry::ipa("pˈoʊkə")),
    ]),
    ipa_format: IpaFormat::Markdown,
    ..Default::default()
};

let text = normalize("Run **kubectl** with Pokka [laughs] for $12.50 (sighs)!", &opts);
assert_eq!(
    text,
    "Run kube control with [Pokka](/pˈoʊkə/) [laughs] for twelve dollars and fifty cents!"
);

let chunks = chunk("Dr. Chen arrived.\n\nNext paragraph.", 40, &opts);
```

## Optional Features

- `embedded-en-pos`: embeds the `1.22 MB` gzip-compressed `en_pos.bin.gz` English POS tagger so `intone::pos_tag(...)` and `EnPosTagger::embedded()` work with zero external files.

## License

Apache-2.0. See [LICENSE](LICENSE) and [assets/LICENSES.md](assets/LICENSES.md).
