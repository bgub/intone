#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

const __dirname = dirname(fileURLToPath(import.meta.url));
const jsDir = resolve(__dirname, "..");
const repoRoot = resolve(jsDir, "..");
const distDir = resolve(jsDir, "dist");
const wasmOutDir = resolve(distDir, "wasm");
const assetsDir = resolve(jsDir, "assets");

const WASM_EXPORTS = [
  "normalize",
  "normalizeWithSpans",
  "chunk",
  "StreamChunker",
  "EnPosTagger",
  "detectLanguage",
  "spokenLen",
  "stripMarkdown",
  "supportedLanguages",
  "isSupportedLanguage",
  "tokenizeEn",
].join(",\n  ");

function run(cmd, args, cwd = repoRoot) {
  execFileSync(cmd, args, { cwd, stdio: "inherit" });
}

rmSync(distDir, { recursive: true, force: true });
mkdirSync(wasmOutDir, { recursive: true });
mkdirSync(assetsDir, { recursive: true });

console.log("Building intone-wasm for wasm32-unknown-unknown...");
run("cargo", [
  "build",
  "--profile",
  "wasm-release",
  "--target",
  "wasm32-unknown-unknown",
  "-p",
  "intone-wasm",
]);

const wasmBinary = resolve(
  repoRoot,
  "target",
  "wasm32-unknown-unknown",
  "wasm-release",
  "intone_wasm.wasm",
);

console.log("Running wasm-bindgen...");
run("wasm-bindgen", [
  "--target",
  "web",
  "--out-dir",
  wasmOutDir,
  "--out-name",
  "intone_wasm",
  wasmBinary,
]);

const bgWasm = resolve(wasmOutDir, "intone_wasm_bg.wasm");
try {
  execFileSync("wasm-opt", ["-Oz", bgWasm, "-o", bgWasm], { stdio: "inherit" });
  console.log("Optimized WASM with wasm-opt -Oz");
} catch {
  // wasm-opt is optional
}

for (const [src, dst] of [
  ["crates/intone/assets/en_pos.bin.gz", resolve(assetsDir, "en_pos.bin.gz")],
  ["crates/intone/assets/LICENSES.md", resolve(assetsDir, "LICENSES.md")],
  ["LICENSE", resolve(jsDir, "LICENSE")],
  ["README.md", resolve(jsDir, "README.md")],
]) {
  copyFileSync(resolve(repoRoot, src), dst);
}

writeFileSync(
  resolve(distDir, "web.mjs"),
  `import init, {
  ${WASM_EXPORTS},
} from "./wasm/intone_wasm.js";

let cachedTaggers = new Map();

export async function loadEnPosTagger(url = new URL("../assets/en_pos.bin.gz", import.meta.url)) {
  const res = await fetch(url);
  if (!res.ok) throw new Error(\`Failed to fetch en_pos.bin.gz: \${res.status}\`);
  return EnPosTagger.fromBytes(new Uint8Array(await res.arrayBuffer()));
}

export async function posTag(text, url) {
  const key = url ? String(url) : "";
  let promise = cachedTaggers.get(key);
  if (!promise) {
    promise = loadEnPosTagger(url).catch((err) => {
      cachedTaggers.delete(key);
      throw err;
    });
    cachedTaggers.set(key, promise);
  }
  return (await promise).tagText(text);
}

export {
  init,
  ${WASM_EXPORTS},
};

export default init;
`,
);

writeFileSync(
  resolve(distDir, "node.mjs"),
  `import { readFileSync } from "node:fs";
import {
  initSync,
  ${WASM_EXPORTS},
} from "./wasm/intone_wasm.js";

initSync({ module: readFileSync(new URL("./wasm/intone_wasm_bg.wasm", import.meta.url)) });

let cachedTagger = null;

export function loadEnPosTagger() {
  return EnPosTagger.fromBytes(
    readFileSync(new URL("../assets/en_pos.bin.gz", import.meta.url)),
  );
}

export function posTag(text) {
  if (!cachedTagger) {
    cachedTagger = loadEnPosTagger();
  }
  return cachedTagger.tagText(text);
}

export async function init() {}

export {
  ${WASM_EXPORTS},
};

export default init;
`,
);

const sharedTypes = `export type MarkdownMode = "keep" | "strip";
export type TagKind = "ssml" | "bracketed" | "angleTags" | "parenthesized";
export type TagMode = "preserve" | "strip" | "text";
export type BreakKind = "none" | "clause" | "sentence" | "paragraph";

export type LexiconEntry =
  | string
  | { spoken: string; caseSensitive?: boolean }
  | { ipa: string; caseSensitive?: boolean };

export interface Chunk {
  text: string;
  breakAfter: BreakKind;
  /** Set if you passed \`spans: true\`. A rewritten word split between chunks appears whole in each. */
  spans?: Span[];
}

/**
 * Part of the original text and the normalized text that says it. Usually one word, but words that
 * only make sense together share a span: \`$42 million\` → \`forty-two million dollars\`.
 */
export interface Span {
  /** The original text, \`input.slice(rawStart, rawEnd)\`. */
  raw: string;
  /** Offsets into the whole input, or the whole stream since the start or last \`reset\`. */
  rawStart: number;
  rawEnd: number;
  /** Offsets into the \`text\` that came with this span. */
  normStart: number;
  normEnd: number;
}

export interface Normalized {
  text: string;
  /** In order, never overlapping, and covering every word of \`text\` except kept tags. */
  spans: Span[];
}

export interface PosToken {
  token: string;
  tag: string;
}

export interface NormalizeOptions {
  /** Language code, regional tag ("en-GB"), or "auto". Default: "en" (US conventions). */
  lang?: string;
  /** Expand numbers, dates, currencies, units, URLs, and abbreviations into spoken words. Default: true. Set false for LLM-based TTS engines (Gemini, ElevenLabs v3). */
  expand?: boolean;
  markdown?: MarkdownMode;
  /** Unset kinds keep their defaults: ssml and bracketed are preserved, the rest is plain text. */
  tags?: Partial<Record<TagKind, TagMode>>;
  preservePatterns?: readonly string[];
  lexicon?: Record<string, LexiconEntry>;
  ipaFormat?: "markdown" | "ssml" | "slashes" | "raw" | (string & {});
}

export interface ChunkOptions extends NormalizeOptions {
  /** Longest chunk; CJK syllables count as 2.5 characters. Default: 280. */
  maxChars?: number;
  /** Minimum chunk length, or a ramp per chunk. Default: 0, or [20, 60, 120] when streaming. */
  minChars?: number | readonly number[];
  /** Extra abbreviations that don't end a sentence. */
  abbreviations?: readonly string[];
  /** Tell which part of the input each word came from, for highlighting and subtitles. Default: false. */
  spans?: boolean;
}

export function normalize(text: string, options?: string | NormalizeOptions): string;
export function normalizeWithSpans(text: string, options?: string | NormalizeOptions): Normalized;
export function chunk(text: string, options?: string | ChunkOptions): Chunk[];

export class StreamChunker {
  constructor(options?: string | ChunkOptions);
  push(delta: string): Chunk[];
  flush(): Chunk[];
  reset(): void;
  free(): void;
}

export class EnPosTagger {
  static fromBytes(bytes: Uint8Array): EnPosTagger;
  tag(tokens: string[]): string[];
  tagText(text: string): PosToken[];
  free(): void;
}

/** \`undefined\` if the text is too short or ambiguous to tell, or in an unsupported language. */
export function detectLanguage(text: string): string | undefined;
export function spokenLen(text: string): number;
export function stripMarkdown(text: string): string;
export function supportedLanguages(): string[];
export function isSupportedLanguage(lang: string): boolean;
export function tokenizeEn(text: string): string[];
`;

writeFileSync(
  resolve(distDir, "node.d.ts"),
  `${sharedTypes}
/** No-op in Node.js (WASM initializes synchronously on import); kept for isomorphic code. */
export function init(): Promise<void>;
export default init;
export function loadEnPosTagger(): EnPosTagger;
export function posTag(text: string): PosToken[];
`,
);

writeFileSync(
  resolve(distDir, "web.d.ts"),
  `${sharedTypes}
export function init(moduleOrPath?: unknown): Promise<unknown>;
export default init;
export function loadEnPosTagger(url?: string | URL): Promise<EnPosTagger>;
export function posTag(text: string, url?: string | URL): Promise<PosToken[]>;
`,
);

const wasmBuf = readFileSync(bgWasm);
const wasmGz = gzipSync(wasmBuf, { level: 9 });
const posBuf = readFileSync(resolve(assetsDir, "en_pos.bin.gz"));
console.log(
  `Built intone WASM: ${(wasmBuf.length / 1024).toFixed(1)} KiB raw, ${(wasmGz.length / 1024).toFixed(1)} KiB gzip (+ ${(posBuf.length / 1024).toFixed(1)} KiB optional en_pos.bin.gz)`,
);
