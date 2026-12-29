import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  chunk,
  detectLanguage,
  EnPosTagger,
  isSupportedLanguage,
  loadEnPosTagger,
  normalize,
  normalizeWithSpans,
  posTag,
  spokenLen,
  StreamChunker,
  stripMarkdown,
  supportedLanguages,
  tokenizeEn,
} from "./dist/node.mjs";
import * as web from "./dist/web.mjs";

test("quick helpers, language detection, and inline IPA markdown stripping", () => {
  assert.equal(supportedLanguages().length, 25);
  assert.equal(isSupportedLanguage("en"), true);
  assert.equal(isSupportedLanguage("xx"), false);
  assert.equal(spokenLen("Hello world"), 11);
  assert.equal(spokenLen("今天天气真好"), 15);

  assert.equal(
    normalize("Dr. Chen arrives at 3:45 PM with $12.50.", "en"),
    "Doctor Chen arrives at three forty-five P M with twelve dollars and fifty cents.",
  );
  assert.equal(detectLanguage("Guten Morgen, wie geht es dir?"), "de");
  assert.equal(detectLanguage("OK"), undefined);
  assert.equal(
    normalize("Guten Morgen, es kostet 12,50 €.", "auto"),
    "Guten Morgen, es kostet zwölf Euro fünfzig.",
  );
  assert.equal(stripMarkdown("Use **bold** and [docs](https://example.com)"), "Use bold and docs");
  assert.equal(
    stripMarkdown("Say **Pokka** [Pokka](/pˈoʊkə/) from [guide](/docs/guide/)"),
    "Say Pokka [Pokka](/pˈoʊkə/) from guide",
  );
});

test("functional pipeline with tags, lexicon, regional tag, and preservePatterns", () => {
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
  };

  assert.equal(
    normalize(
      'Run **KUBECTL** API with Pokka [laughs] <break time="500ms"/> for $5 (sighs)!',
      opts,
    ),
    'Run kube control A P I with [Pokka](/pˈoʊkə/) [laughs] <break time="500ms"/> for five dollars!',
  );

  assert.equal(
    normalize("HELLO {{USER_42}}, temperature is 10⁻¹².", {
      lang: "en-GB",
      preservePatterns: ["\\{\\{[^}]+\\}\\}"],
    }),
    "HELLO {{USER_42}}, temperature is ten to the minus twelve.",
  );
});

test("chunking: paragraphs, dialogue quotes, conjunctions, minChars, CJK, and custom abbreviations", () => {
  const chunks = chunk("Dr. Chen arrived at $5.\n\nNext paragraph.", { lang: "en", maxChars: 40 });
  assert.deepEqual(chunks, [
    { text: "Doctor Chen arrived at five dollars.", breakAfter: "paragraph" },
    { text: "Next paragraph.", breakAfter: "none" },
  ]);

  const dialogue = chunk('"Wait!" she shouted. "Come in."', { lang: "en", maxChars: 100 });
  assert.deepEqual(
    dialogue.map((c) => c.text),
    ['"Wait!" she shouted.', '"Come in."'],
  );

  const conj = chunk(
    "The engineering team built a brand new system and shipped it to every customer.",
    { lang: "en", maxChars: 55 },
  );
  assert.deepEqual(
    conj.map((c) => c.text),
    ["The engineering team built a brand new system", "and shipped it to every customer."],
  );

  const merged = chunk("Hi. How are you doing today?", {
    lang: "en",
    maxChars: 60,
    minChars: 15,
  });
  assert.deepEqual(
    merged.map((c) => c.text),
    ["Hi. How are you doing today?"],
  );

  const zh = chunk("今天天气真好，我们去公园散步吧。明天也要早起去工作。", {
    lang: "zh",
    maxChars: 45,
  });
  assert.equal(zh.length, 2);

  const zhMerged = chunk("今天天气真好。明天也要早起。", {
    lang: "zh",
    maxChars: 120,
    minChars: 80,
  });
  assert.deepEqual(
    zhMerged.map((c) => c.text),
    ["今天天气真好。明天也要早起。"],
  );

  const legal = chunk("See Art. 5 and take q.d. Before noon. Done.", {
    lang: "en",
    maxChars: 100,
    abbreviations: ["Art.", "q.d."],
  });
  assert.deepEqual(
    legal.map((c) => c.text),
    ["See Art. five and take q.d. Before noon.", "Done."],
  );
});

test("incremental streaming chunker with ramp, reset, auto-lang, and abbreviations", () => {
  const stream = new StreamChunker({
    lang: "en",
    markdown: "strip",
    minChars: [15, 45, 90],
    maxChars: 180,
  });
  const emitted = [];
  for (const d of [
    "Hello **Dr.",
    " Chen**, ",
    "your order is $12.50. ",
    "It arrives at 3:45 PM. ",
    '"Wait!" ',
    "she said. ",
    "See you soon!",
  ]) {
    emitted.push(...stream.push(d));
  }
  emitted.push(...stream.flush());
  assert.deepEqual(emitted[0], { text: "Hello Doctor Chen,", breakAfter: "clause" });
  assert.ok(emitted[1].text.length >= 45, JSON.stringify(emitted));
  const joined = emitted.map((c) => c.text).join(" ");
  assert.ok(joined.includes("twelve dollars and fifty cents"), joined);
  assert.ok(joined.includes('"Wait!" she said.'), joined);
  stream.free();

  const autoStream = new StreamChunker({
    lang: "auto",
    minChars: [5, 60],
    abbreviations: ["Art."],
  });
  const de = [...autoStream.push("Guten Morgen, es kostet 12,50 €. "), ...autoStream.flush()];
  assert.ok(de.map((c) => c.text).join(" ").includes("zwölf Euro fünfzig"));

  autoStream.reset();
  const en = [...autoStream.push("See Art. 5 for details. Next sentence."), ...autoStream.flush()];
  assert.deepEqual(
    en.map((c) => c.text),
    ["See Art. five for details.", "Next sentence."],
  );
  autoStream.free();
});

test("English POS tagger (node wrapper + fromBytes error handling)", () => {
  const tagged = posTag("She read the book yesterday.");
  assert.deepEqual(tagged[1], { token: "read", tag: "VBD" });

  const tagger = loadEnPosTagger();
  const tokens = tokenizeEn("Don't read the wind.");
  assert.deepEqual(tokens, ["Don't", "read", "the", "wind", "."]);
  assert.equal(tagger.tag(tokens).length, tokens.length);
  tagger.free();

  // Freeing a caller-loaded tagger must not break posTag()'s internal cache.
  assert.deepEqual(posTag("She read the book yesterday.")[1], { token: "read", tag: "VBD" });

  assert.throws(() => EnPosTagger.fromBytes(new Uint8Array([1, 2, 3])));
});

test("languages, date order, default tags, and packing", () => {
  assert.equal(normalize("Custa R$ 5", "pt-BR"), normalize("Custa R$ 5", "pt"));
  assert.equal(normalize("04/05/2026", "en-US"), "April fifth, twenty twenty-six");
  assert.equal(normalize("04/05/2026", "en-GB"), "May fourth, twenty twenty-six");

  const tagged = '<break time="500ms"/> [pause=400ms] $5 (sighs) <sigh>';
  assert.equal(
    normalize(tagged),
    '<break time="500ms"/> [pause=400ms] five dollars (sighs) <sigh>',
  );
  assert.equal(
    normalize(tagged, { tags: { parenthesized: "strip", angleTags: "strip" } }),
    '<break time="500ms"/> [pause=400ms] five dollars',
  );

  assert.deepEqual(
    chunk("One. Two. Three. Four. Five. Six.", { maxChars: 18, minChars: 18 }).map((c) => c.text),
    ["One. Two. Three.", "Four. Five. Six."],
  );

  // expand: false skips rule-based number/date expansion while keeping Markdown, tags, lexicon & chunking
  const llmOpts = {
    lang: "auto",
    expand: false,
    markdown: "strip",
    tags: { ssml: "strip", parenthesized: "strip" },
    lexicon: { kubectl: "kube control" },
  };
  assert.equal(
    normalize(
      'Run **kubectl** at 123 Oak Dr. for $12.50 <break time="500ms"/> (sighs)!',
      llmOpts,
    ),
    "Run kube control at 123 Oak Dr. for $12.50!",
  );
  assert.deepEqual(
    chunk("Dr. Chen paid $12.50.\n\nSee **kubectl**.", { ...llmOpts, maxChars: 80 }).map(
      (c) => c.text,
    ),
    ["Dr. Chen paid $12.50.", "See kube control."],
  );
  const llmStream = new StreamChunker({ ...llmOpts, minChars: 0 });
  assert.deepEqual(
    llmStream.push("OK. Next is $5.").map((c) => c.text),
    ["OK."],
  );
  assert.deepEqual(
    llmStream.flush().map((c) => c.text),
    ["Next is $5."],
  );
  llmStream.free();
});

test("invalid options reject cleanly", () => {
  const unsupported = { name: "Error", message: /Unsupported language "english"/ };
  assert.throws(() => normalize("hi", "english"), unsupported);
  assert.throws(() => chunk("hi", { lang: "english" }), unsupported);
  assert.throws(() => new StreamChunker("english"), unsupported);
  assert.throws(() => normalize("hi", { tags: { angle_tags: "strip" } }), /angleTags/);
  assert.throws(() => normalize("hi", { lexicon: { a: { spoken: "b", ipa: "c" } } }), /either/);
  assert.throws(() => normalize("hi", { markdown: "bogus" }));
  assert.throws(() => normalize("hi", { tags: { unknown: "strip" } }));
  assert.throws(() => normalize("hi", { tags: { bracketed: "parse" } }));
  assert.throws(() => normalize("hi", { ipaFormat: "invalid" }));
  assert.throws(() => normalize("hi", { preservePatterns: ["[unclosed"] }));
  assert.throws(() => normalize("hi", { max_chars: 100 }));
  assert.throws(() => normalize("hi", { bogusOption: true }));
  assert.throws(() => normalize("hi", { lexicon: { a: { spoken: "b", case_sensitive: true } } }));
});

test("normalizeWithSpans maps raw words to normalized spans with UTF-16 offsets", () => {
  const raw = "🚀 Dr. Smith spent $42.50 on Dec. 28, 2026 — about 12.5% more!";
  const res = normalizeWithSpans(raw, "en");
  assert.equal(res.text, normalize(raw, "en"));
  assert.deepEqual(
    res.spans.map((s) => s.raw),
    ["Dr.", "Smith", "spent", "$42.50", "on", "Dec. 28", "2026", "about", "12.5%", "more"],
  );
  for (const sp of res.spans) {
    assert.equal(raw.slice(sp.rawStart, sp.rawEnd), sp.raw);
    assert.ok(sp.normStart >= 0 && sp.normStart < sp.normEnd && sp.normEnd <= res.text.length);
  }
  const dr = res.spans.find((s) => s.raw === "Dr.");
  assert.equal(res.text.slice(dr.normStart, dr.normEnd), "Doctor");
  const dollar = res.spans.find((s) => s.raw === "$42.50");
  const dollarNorm = res.text.slice(dollar.normStart, dollar.normEnd);
  assert.ok(dollarNorm.includes("forty-two") && dollarNorm.includes("cents"), dollarNorm);

  // Markdown + stripped tags + lexicon
  const mdRaw = "Run **kubectl** (sighs) from [docs](https://example.com) at $5!";
  const mdRes = normalizeWithSpans(mdRaw, {
    lang: "en",
    markdown: "strip",
    tags: { parenthesized: "strip" },
    lexicon: { kubectl: "kube control" },
  });
  assert.deepEqual(
    mdRes.spans.map((s) => s.raw),
    ["Run", "kubectl", "from", "docs", "at", "$5"],
  );
  for (const sp of mdRes.spans) {
    assert.equal(mdRaw.slice(sp.rawStart, sp.rawEnd), sp.raw);
  }
  const kc = mdRes.spans.find((s) => s.raw === "kubectl");
  assert.equal(mdRes.text.slice(kc.normStart, kc.normEnd), "kube control");

  // Spanish & CJK UTF-16 offsets
  const esRaw = "El 15.º aniversario cuesta 50€ hoy.";
  const esRes = normalizeWithSpans(esRaw, "es");
  assert.deepEqual(
    esRes.spans.map((s) => s.raw),
    ["El", "15.º", "aniversario", "cuesta", "50€", "hoy"],
  );
  for (const sp of esRes.spans) {
    assert.equal(esRaw.slice(sp.rawStart, sp.rawEnd), sp.raw);
  }

  assert.throws(() => normalizeWithSpans("$5", "english"), /Unsupported language/);
});

test("chunk and StreamChunker spans use UTF-16 offsets into the whole input", () => {
  const raw = "🚀 Hi, Dr. Chen. 🚀 It cost $42 million.";
  const words = (chunks) =>
    chunks.flatMap((c) =>
      c.spans.map((s) => {
        assert.equal(raw.slice(s.rawStart, s.rawEnd), s.raw);
        return [s.raw, c.text.slice(s.normStart, s.normEnd)];
      }),
    );
  const expected = [
    ["Hi", "Hi"],
    ["Dr.", "Doctor"],
    ["Chen", "Chen"],
    ["It", "It"],
    ["cost", "cost"],
    ["$42 million", "forty-two million dollars"],
  ];
  assert.deepEqual(words(chunk(raw, { spans: true })), expected);

  const stream = new StreamChunker({ spans: true, minChars: 0 });
  for (let round = 0; round < 2; round++) {
    const chunks = [...raw].flatMap((c) => stream.push(c));
    assert.deepEqual(words([...chunks, ...stream.flush()]), expected);
    stream.reset();
  }
  stream.free();
  assert.equal(chunk(raw)[0].spans, undefined);
});

test("web entrypoint (dist/web.mjs) initializes and runs normalize, chunk, stream, and POS tagger", async () => {
  const wasmBytes = readFileSync(new URL("./dist/wasm/intone_wasm_bg.wasm", import.meta.url));
  await web.default({ module_or_path: wasmBytes });

  assert.equal(web.normalize("Dr. Chen paid $5.", "en"), "Doctor Chen paid five dollars.");
  const webSpans = web.normalizeWithSpans("🚀 Dr. Chen paid $5.", "en");
  assert.equal(webSpans.text, "Doctor Chen paid five dollars.");
  assert.deepEqual(
    webSpans.spans.map((s) => s.raw),
    ["Dr.", "Chen", "paid", "$5"],
  );
  for (const sp of webSpans.spans) {
    assert.equal("🚀 Dr. Chen paid $5.".slice(sp.rawStart, sp.rawEnd), sp.raw);
  }
  assert.deepEqual(web.chunk("See Art. 5. Done.", { lang: "en", abbreviations: ["Art."] }), [
    { text: "See Art. five.", breakAfter: "sentence" },
    { text: "Done.", breakAfter: "none" },
  ]);

  const posBytes = readFileSync(new URL("./assets/en_pos.bin.gz", import.meta.url));
  const webTagger = web.EnPosTagger.fromBytes(new Uint8Array(posBytes));
  assert.deepEqual(webTagger.tagText("She read the book yesterday.")[1], {
    token: "read",
    tag: "VBD",
  });
  webTagger.free();

  // web.posTag retries after a failed fetch and caches by custom URL without leaking.
  const origFetch = globalThis.fetch;
  let calls = 0;
  try {
    globalThis.fetch = async () => {
      calls += 1;
      if (calls === 1) return { ok: false, status: 503 };
      return { ok: true, arrayBuffer: async () => posBytes };
    };
    await assert.rejects(() => web.posTag("She read the book.", "https://example.test/pos.gz"), /503/);
    const first = await web.posTag("She read the book yesterday.", "https://example.test/pos.gz");
    const second = await web.posTag("I read books every morning.", "https://example.test/pos.gz");
    assert.deepEqual(first[1], { token: "read", tag: "VBD" });
    assert.deepEqual(second[1], { token: "read", tag: "VBP" });
    assert.equal(calls, 2);
  } finally {
    globalThis.fetch = origFetch;
  }
});
