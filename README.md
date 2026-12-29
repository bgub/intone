# intone

Fast, zero-ML-dependency, `#![forbid(unsafe_code)]` multilingual TTS text normalizer, markup/tag handler, pronunciation lexicon, sentence & streaming LLM chunker, language detector, and compact English POS tagger.

Built in pure Rust and published for **Rust** (`crates.io`), **Python** (`PyPI`), and **JavaScript / TypeScript** (`npm`, WebAssembly) — designed to drop cleanly in front of any TTS engine (Pokka, Kokoro, Chatterbox, Orpheus, Piper, F5-TTS, Sesame, ElevenLabs, etc.).

## Features

- **25 languages with full hard-text normalization** and zero Python/C/ML dependencies:
  - URLs, emails, filepaths, versions, IPs, ISO & numeric dates, phone numbers, tracking/model codes, currencies, percentages, units, superscripts, clock times, and numbers across all 25 languages (`en`, `fr`, `es`, `pt`, `de`, `cs`, `it`, `nl`, `sv`, `tr`, `id`, `vi`, `pl`, `ru`, `uk`, `ar`, `fa`, `ur`, `hi`, `bn`, `th`, `zh`, `yue`, `ja`, `ko`), including Slavic ordinal dates & case declension (`cs`, `ru`, `uk`, `pl`).
  - **Opt-out for LLM-based TTS (`expand: false` / `expand=False`)**: skip rule-based number/date/abbreviation expansion for models that handle it natively (Gemini Flash TTS, ElevenLabs v3), while still using Markdown stripping, tag routing, custom lexicons, Unicode cleanup, and streaming chunking.
  - **Regional tags and detection**: any regional tag works (`"en-GB"`, `"pt-BR"`, `"zh-HK"` for Cantonese), and `"auto"` detects the language from its script, letter patterns, and common words. Text that is too short or ambiguous to tell (`"OK"`, `"Tom"`) gives `undefined`/`None` from `detectLanguage`/`detect_language`, and `"auto"` reads it as English; streams hold the first chunk back until the language is clear or 80 characters are in. English date order follows the region: `04/05/2026` is April 5 in `"en"`/`"en-US"` and 4 May in `"en-GB"`. Unsupported languages are an error.
- **LLM-to-TTS Markdown stripping** (`Markdown::Strip` / `markdown: "strip"`): converts `[label](url)` -> `label`, `**bold**` / `*italic*` -> plain prose, strips headings/blockquotes/bullets, drops fenced code blocks, and preserves `snake_case` identifiers and inline `[word](/ipa/)` phoneme spans.
- **Audio, emotion & SSML tag handling**: `ssml` (`<break time="500ms"/>`, `<prosody>`) and `bracketed` (`[laughs]`, `[pause=400ms]`) tags are preserved by default; `angle_tags` (`<laugh>`, `<sigh>`) and `parenthesized` (`(sighs)`) are opt-in. Set each kind to `preserve` (numbers and units inside stay untouched), `strip` (removed without awkward spacing), or `text` (normalized like prose). Custom regexes can be preserved too.
- **Custom pronunciation lexicons**: spoken respellings (`kubectl` -> `kube control`, `API` -> `A P I`) and **IPA overrides** (`Pokka` -> `pˈoʊkə`) rendered as Markdown `[word](/ipa/)`, SSML `<phoneme>`, `/ipa/`, raw IPA, or custom templates (`<en:{ipa}>`). Terms match case-insensitively unless marked case-sensitive.
- **Prosody-aware batch & streaming chunking (`chunk`, `StreamChunker`)**:
  - Protects abbreviations across 12 languages (`Dr.`, `z.B.`, `M.`, `Sr.`, `г.`, …) plus custom domain `abbreviations` (`["Art.", "q.d."]`), dialogue quote attributions (`"Wait!" she shouted.`), CJK quote continuations (`「こんにちは。」と言った。`), inline IPA, and audio tags.
  - Balanced oversized splits preferring clauses → coordinating conjunctions (`and`, `but`, `because`, …) → words, plus `min_chars` to merge short sentences. CJK syllables count as 2.5 characters, so one limit gives similar spoken durations across scripts.
  - Incremental `StreamChunker` for streaming LLM deltas. `min_chars` can be a ramp (`[20, 60, 120]` by default when streaming) for fast TTFA on chunk 1 and larger natural chunks once audio playback is underway, plus open code-fence / tag / abbreviation lookahead.
- **Spans back to the original text (`normalize_with_spans`, or `spans` on chunks and streams)**: tells which part of the input each spoken word came from (`$42.50` → `forty-two dollars and fifty cents`), so word timings from a TTS model can highlight the original text or make subtitles. Words that can only be read together share a span (`$42 million` → `forty-two million dollars`), and every spoken word has one. Offsets count what your language counts: UTF-8 bytes in Rust, characters in Python, UTF-16 code units in JS.
- **Compact English POS tagger (`pos_tag`, `EnPosTagger`)**: `1.22 MB` int8 Averaged Perceptron (`en_pos.bin.gz`, Penn Treebank tags) for heteronym disambiguation (`read`, `lead`, `live`, `wind`, etc.). Works natively and in WebAssembly.

---

## Rust

```toml
[dependencies]
intone = { version = "0.1", features = ["embedded-en-pos"] }
```

```rust
use intone::{
    chunk, normalize, normalize_with_spans, pos::pos_tag, ChunkConfig, Entry, Lexicon, Markdown,
    Options, StreamChunker, TagMode, Tags,
};

// Pass a language ("en", "en-GB", "auto", ...) directly
let s = normalize("Dr. Chen arrives at 3:45 PM with $12.50.", "en")?;

// Or also learn where each word came from
let out = normalize_with_spans("Dr. Chen paid $42 million.", "en")?;
let price = out.spans.last().unwrap();
assert_eq!(price.raw, "$42 million"); // input[raw_start..raw_end]
assert_eq!(&out.text[price.norm_start..price.norm_end], "forty-two million dollars");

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
    spans: true, // fill in `chunk.spans`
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

## Python

```bash
pip install intone
```

```python
import intone

# One-liners
intone.normalize("Dr. Chen arrives at 3:45 PM with $12.50.", "en")
intone.normalize("Guten Morgen, es kostet 12,50 €.", "auto")

# Where each word came from. Also: intone.chunk(text, spans=True) and StreamChunker(spans=True)
intone.normalize_with_spans("It cost $42 million.", "en")["spans"][-1]
# {'raw': '$42 million', 'raw_start': 8, 'raw_end': 19, 'norm_start': 8, 'norm_end': 33}

# Reusable plain options dict
opts = dict(
    lang="en",
    markdown="strip",
    tags={"parenthesized": "strip"},  # SSML and [bracketed] tags are kept by default
    lexicon={
        "kubectl": "kube control",
        "API": {"spoken": "A P I", "case_sensitive": True},
        "Pokka": {"ipa": "pˈoʊkə"},
    },
    ipa_format="markdown",
)

intone.normalize("Run **kubectl** with Pokka [laughs] for $5 (sighs)!", **opts)
intone.chunk("Dr. Chen arrived at $5.\n\nNext paragraph.", max_chars=40, min_chars=15, lang="en")

# Incremental LLM -> TTS stream (ramp: fast chunk 1, bigger chunks 2+)
stream = intone.StreamChunker(min_chars=[20, 60, 120], **opts)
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
npm install @bgub/intone
```

```ts
// In Node.js (auto-initialized synchronously on import)
import { chunk, normalize, normalizeWithSpans, posTag, StreamChunker } from "@bgub/intone";

normalize("Dr. Chen arrives at 3:45 PM with $12.50.", "en");
normalize("Guten Morgen, es kostet 12,50 €.", "auto");

// Where each word came from. Also: chunk(text, { spans: true }) and new StreamChunker({ spans: true })
normalizeWithSpans("It cost $42 million.", "en").spans.at(-1);
// { raw: "$42 million", rawStart: 8, rawEnd: 19, normStart: 8, normEnd: 33 }

const opts = {
  lang: "en",
  markdown: "strip",
  tags: { parenthesized: "strip" }, // SSML and [bracketed] tags are kept by default
  lexicon: {
    kubectl: "kube control",
    API: { spoken: "A P I", caseSensitive: true },
    Pokka: { ipa: "pˈoʊkə" },
  },
  ipaFormat: "markdown",
} as const;

normalize("Run **kubectl** with Pokka [laughs] for $5 (sighs)!", opts);
chunk("Dr. Chen arrived at $5.\n\nNext paragraph.", { ...opts, maxChars: 40, minChars: 15 });

// Incremental LLM -> TTS stream (ramp: fast chunk 1, bigger chunks 2+)
const stream = new StreamChunker({ ...opts, minChars: [20, 60, 120] });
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

In browsers, call `await init()` once before calling sync functions (`import init, { normalize, chunk, StreamChunker, posTag } from "@bgub/intone/web"`, where `posTag` is `async` and fetches the optional `en_pos.bin.gz` on first use). The core WASM binary is ~648 KiB gzipped (`1.74 MiB` raw), with the optional `en_pos.bin.gz` POS tagger asset (`1.19 MiB`) loaded only when requested.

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

Apache-2.0. See [LICENSE](https://github.com/bgub/intone/blob/main/LICENSE) and [LICENSES.md](https://github.com/bgub/intone/blob/main/crates/intone/assets/LICENSES.md) for POS tagger and language profile attributions.
