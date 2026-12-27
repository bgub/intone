# intone

Fast, zero-ML-dependency, `#![forbid(unsafe_code)]` multilingual TTS text normalizer, markup/tag handler, pronunciation lexicon, sentence & streaming LLM chunker, language detector, and compact English POS tagger.

Built in pure Rust and published for **Rust** (`crates.io`), **Python** (`PyPI`), and **JavaScript / TypeScript** (`npm`, WebAssembly) — designed to drop cleanly in front of any TTS engine (Pokka, Kokoro, Chatterbox, Orpheus, Piper, F5-TTS, Sesame, ElevenLabs, etc.).

## Features

- **25 languages with full hard-text normalization** and zero Python/C/ML dependencies:
  - URLs, emails, filepaths, versions, IPs, ISO & numeric dates, phone numbers, tracking/model codes, currencies, percentages, units, superscripts, clock times, and numbers across all 25 languages (`en`, `fr`, `es`, `pt`, `de`, `cs`, `it`, `nl`, `sv`, `tr`, `id`, `vi`, `pl`, `ru`, `uk`, `ar`, `fa`, `ur`, `hi`, `bn`, `th`, `zh`, `yue`, `ja`, `ko`), including Slavic ordinal dates & case declension (`cs`, `ru`, `uk`, `pl`).
  - **Automatic language detection (`"auto"`)**: zero-ML script + trigram detector.
- **LLM-to-TTS Markdown stripping** (`Markdown::Strip` / `markdown: "strip"`): converts `[label](url)` -> `label`, `**bold**` / `*italic*` -> plain prose, strips headings/blockquotes/bullets, drops fenced code blocks, and preserves `snake_case` identifiers and inline `[word](/ipa/)` phoneme spans.
- **Audio, emotion & SSML tag handling**: built-in presets for `ssml` (`<break time="500ms"/>`, `<prosody>`), `bracketed` (`[laughs]`, `[pause=400ms]`), `angle_tags` (`<laugh>`, `<sigh>`), and `parenthesized` (`(sighs)`), plus custom regex preservation. Choose `preserve` (protect numbers/units inside tags) or `strip` (remove cleanly without awkward punctuation spacing).
- **Custom pronunciation lexicons**: spoken respellings (`kubectl` -> `kube control`, `API` -> `A P I`) and **IPA overrides** (`Pokka` -> `pˈoʊkə`) rendered as Markdown `[word](/ipa/)`, SSML `<phoneme>`, `/ipa/`, raw IPA, or custom templates (`<en:{ipa}>`).
- **Prosody-aware batch & streaming chunking (`chunk`, `StreamChunker` / `createStream`)**:
  - Protects abbreviations across 12 languages (`Dr.`, `z.B.`, `M.`, `Sr.`, `г.`, …) plus custom domain `abbreviations` (`["Art.", "q.d."]`), dialogue quote attributions (`"Wait!" she shouted.`), CJK quote continuations (`「こんにちは。」と言った。`), inline IPA, and audio tags.
  - Balanced oversized splits preferring clauses → coordinating conjunctions (`and`, `but`, `because`, …) → words, plus `min_chars` fragment merging and optional `weighted` duration counting (`spoken_len`, weighting CJK syllables at 2.5× Latin chars).
  - Incremental `StreamChunker` / `createStream` for streaming LLM deltas with multi-step ramping (`schedule: [20, 60, 120]` by default) for fast TTFA on chunk 1 and larger natural chunks once audio playback is underway, plus open code-fence / tag / abbreviation lookahead.
- **Compact English POS tagger (`pos_tag`, `EnPosTagger`)**: `1.22 MB` int8 Averaged Perceptron (`en_pos.bin.gz`, Penn Treebank tags) with Misaki heteronym resolution helpers (`read`, `lead`, `live`, `wind`, `Polish`/`polish`, `used to`, etc.). Works natively and in WebAssembly.

---

## Rust

```toml
[dependencies]
intone = { version = "0.1", features = ["embedded-en-pos"] }
```

```rust
use intone::{
    chunk, normalize, pos_tag, ChunkConfig, Entry, IpaFormat, Lexicon, Markdown, Options,
    StreamChunker, StreamConfig, TagMode, TagPreset,
};

// One-liners accept a language code ("en", "de", ..., or "auto") directly
let s = normalize("Dr. Chen arrives at 3:45 PM with $12.50.", "en");

// Reusable plain `Options` struct
let opts = Options {
    lang: "en".into(),
    markdown: Markdown::Strip,
    tags: vec![
        (TagPreset::Bracketed, TagMode::Preserve),
        (TagPreset::Ssml, TagMode::Preserve),
        (TagPreset::Parenthesized, TagMode::Strip),
    ],
    lexicon: Lexicon::from([
        ("kubectl", Entry::respell_ci("kube control")),
        ("Pokka", Entry::ipa("pˈoʊkə")),
    ]),
    ipa_format: IpaFormat::Markdown,
    ..Default::default()
};

assert_eq!(
    normalize("Run **kubectl** with Pokka [laughs] for $12.50 (sighs)!", &opts),
    "Run kube control with [Pokka](/pˈoʊkə/) [laughs] for twelve dollars and fifty cents!"
);

// Batch chunking
let chunks = chunk(
    "Hi. Dr. Chen arrived.\n\nNext paragraph.",
    ChunkConfig {
        max_chars: 280,
        min_chars: 25,
        weighted: true,
        abbreviations: vec!["Art.".into(), "q.d.".into()],
        ..Default::default()
    },
    &opts,
);

// Streaming LLM -> TTS chunking
let mut stream = StreamChunker::with_config(StreamConfig::default(), &opts);
for delta in ["Hello **Dr.", " Chen**, ", "your order is $12.50."] {
    for ch in stream.push(delta) {
        println!("[{:?}] {}", ch.break_after, ch.text);
    }
}
for ch in stream.flush() {
    println!("[{:?}] {}", ch.break_after, ch.text);
}

// Built-in English POS tagger
let tagged = pos_tag("She read the book yesterday.");
assert_eq!(tagged[1], ("read", "VBD"));
```

## Python

```bash
pip install intone
```

```python
import intone

# One-liners
intone.normalize("Dr. Chen arrives at 3:45 PM with $12.50.", "en")
intone.normalize("Guten Morgen, es kostet 12,50 €.", "auto")

# Reusable plain options dict
opts = dict(
    lang="en",
    markdown="strip",
    tags={"bracketed": "preserve", "ssml": "preserve", "parenthesized": "strip"},
    lexicon={
        "kubectl": "kube control",
        "API": {"spoken": "A P I", "case_sensitive": True},
        "Pokka": {"ipa": "pˈoʊkə", "case_sensitive": True},
    },
    ipa_format="markdown",
)

intone.normalize("Run **kubectl** with Pokka [laughs] for $5 (sighs)!", **opts)
intone.chunk("Dr. Chen arrived at $5.\n\nNext paragraph.", max_chars=40, min_chars=15, weighted=True, lang="en")

# Incremental LLM -> TTS stream (multi-step schedule: fast chunk 1, bigger chunks 2+)
stream = intone.StreamChunker(schedule=[20, 60, 120], **opts)
for delta in ["Hello **Dr.", " Chen**, ", "your order is $12.50."]:
    for ch in stream.push(delta):
        print(ch["text"], ch["break_after"])
for ch in stream.flush():
    print(ch["text"], ch["break_after"])

# Built-in 1.22 MB English POS tagger (Penn Treebank)
intone.pos_tag("She read the book yesterday.")
```

## JavaScript / TypeScript (Node & Browser WASM)

```bash
npm install intone
```

```ts
// In Node.js (auto-initialized synchronously on import)
import { chunk, createStream, normalize, posTag } from "intone";

normalize("Dr. Chen arrives at 3:45 PM with $12.50.", "en");
normalize("Guten Morgen, es kostet 12,50 €.", "auto");

const opts = {
  lang: "en",
  markdown: "strip",
  tags: { bracketed: "preserve", ssml: "preserve", parenthesized: "strip" },
  lexicon: {
    kubectl: "kube control",
    API: { spoken: "A P I", caseSensitive: true },
    Pokka: { ipa: "pˈoʊkə", caseSensitive: true },
  },
  ipaFormat: "markdown",
} as const;

normalize("Run **kubectl** with Pokka [laughs] for $5 (sighs)!", opts);
chunk("Dr. Chen arrived at $5.\n\nNext paragraph.", { ...opts, maxChars: 40, minChars: 15, weighted: true });

// Incremental LLM -> TTS stream (multi-step schedule: fast chunk 1, bigger chunks 2+)
const stream = createStream({ ...opts, schedule: [20, 60, 120] });
for (const delta of ["Hello **Dr.", " Chen**, ", "your order is $12.50."]) {
  for (const ch of stream.push(delta)) {
    console.log(ch.text, ch.breakAfter);
  }
}
for (const ch of stream.flush()) {
  console.log(ch.text, ch.breakAfter);
}

posTag("She read the book yesterday.");
```

In browsers, call `await init()` once before calling sync functions (`import init, { normalize, chunk, createStream, posTag } from "intone/web"`, where `posTag` is `async` and fetches the optional `en_pos.bin.gz` on first use). The core WASM binary is ~595 KiB gzipped (`1.6 MiB` raw), with the optional `en_pos.bin.gz` POS tagger asset (`1.19 MiB`) loaded only when requested.

## CLI

Both the Rust binary (`cargo install intone-cli`) and the Python package (`pip install intone`) provide the `intone` CLI:

```bash
echo "Dr. Chen paid $12.50 at 3:45 PM." | intone -l en
intone -m -t bracketed:preserve --ipa Pokka=pˈoʊkə "Run **Pokka** [laughs] for $5."
echo "See Art. 5. Next sentence." | intone --chunk --abbrev Art. --json
intone --pos "She read the book yesterday."
intone --detect "Guten Morgen, wie geht es dir?"
cat stream.txt | intone -m --stream --schedule 20,60,120 --json
```

---

## Supported Languages (25)

| Family | Languages |
|---|---|
| Germanic & Romance | `en` (`en-US`, `en-GB`, `en-AU`), `fr`, `es`, `pt`, `de`, `it`, `nl`, `sv` |
| Slavic | `cs`, `pl`, `ru`, `uk` |
| Turkic & Southeast Asian | `tr`, `id`, `vi`, `th` |
| Middle Eastern & South Asian | `ar`, `fa`, `ur`, `hi`, `bn` |
| East Asian | `zh`, `yue`, `ja`, `ko` |

## Development

```bash
# Rust core crate tests, doctests & clippy
cargo test -p intone --all-features
cargo clippy -p intone --all-targets --all-features -- -D warnings

# Python bindings (requires maturin + pytest)
maturin develop --release
pytest -v tests/test_python.py

# WASM / npm package (requires wasm32-unknown-unknown + wasm-bindgen-cli)
cd js && npm run build && npm test
```

## License

Apache-2.0. See [LICENSE](LICENSE) and [crates/intone/assets/LICENSES.md](crates/intone/assets/LICENSES.md) for POS tagger training corpus attributions.
