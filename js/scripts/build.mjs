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
  "initSync",
  "normalize",
  "chunk",
  "StreamChunker",
  "EnPosTagger",
  "detectLanguage",
  "spokenLen",
  "stripMarkdown",
  "cleanText",
  "supportedLanguages",
  "isSupportedLanguage",
  "tokenizeEn",
  "normalizerVersion",
].join(",\n  ");

const CREATE_STREAM_FN = `export function createStream(options) {
  const inner = new StreamChunker(options);
  return {
    push: (delta) => inner.push(delta),
    flush: () => inner.flush(),
    reset: () => inner.reset(),
    free: () => inner.free(),
  };
}`;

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

let cachedTaggerPromise = null;

export async function loadEnPosTagger(url = new URL("../assets/en_pos.bin.gz", import.meta.url)) {
  const res = await fetch(url);
  if (!res.ok) throw new Error(\`Failed to fetch en_pos.bin.gz: \${res.status}\`);
  return EnPosTagger.fromBytes(new Uint8Array(await res.arrayBuffer()));
}

export async function posTag(text, url) {
  if (!cachedTaggerPromise || url) {
    const p = loadEnPosTagger(url);
    if (!url) cachedTaggerPromise = p;
    return (await p).tagText(text);
  }
  return (await cachedTaggerPromise).tagText(text);
}

${CREATE_STREAM_FN}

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
import init, {
  ${WASM_EXPORTS},
} from "./wasm/intone_wasm.js";

initSync({ module: readFileSync(new URL("./wasm/intone_wasm_bg.wasm", import.meta.url)) });

let cachedTagger = null;

export function loadEnPosTagger() {
  if (!cachedTagger) {
    cachedTagger = EnPosTagger.fromBytes(
      readFileSync(new URL("../assets/en_pos.bin.gz", import.meta.url)),
    );
  }
  return cachedTagger;
}

export function posTag(text) {
  return loadEnPosTagger().tagText(text);
}

${CREATE_STREAM_FN}

export {
  init,
  ${WASM_EXPORTS},
};

export default async function ready() {}
`,
);

const sharedTypes = `export type MarkdownMode = "keep" | "strip";
export type TagPreset = "ssml" | "bracketed" | "angleTags" | "angle_tags" | "parenthesized";
export type TagMode = "preserve" | "strip";
export type BreakKind = "none" | "clause" | "sentence" | "paragraph";

export type LexiconEntry =
  | string
  | { spoken: string; caseSensitive?: boolean }
  | { ipa: string; caseSensitive?: boolean };

export interface Chunk {
  text: string;
  breakAfter: BreakKind;
}

export interface PosToken {
  token: string;
  tag: string;
}

export interface NormalizeOptions {
  lang?: string;
  variety?: string;
  markdown?: MarkdownMode;
  tags?: Partial<Record<TagPreset, TagMode>>;
  preservePatterns?: string[];
  lexicon?: Record<string, LexiconEntry>;
  ipaFormat?: "markdown" | "ssml" | "slashes" | "raw" | (string & {});
  knownEnWords?: string[];
}

export interface ChunkOptions extends NormalizeOptions {
  maxChars?: number;
  minChars?: number;
  bySentence?: boolean;
  weighted?: boolean;
  abbreviations?: string[];
}

export interface StreamOptions extends NormalizeOptions {
  maxChars?: number;
  schedule?: number[];
  weighted?: boolean;
  abbreviations?: string[];
}

export interface TextStream {
  push(delta: string): Chunk[];
  flush(): Chunk[];
  reset(): void;
  free(): void;
}

export function normalize(text: string, options?: string | NormalizeOptions): string;
export function chunk(text: string, options?: string | ChunkOptions): Chunk[];
export function createStream(options?: string | StreamOptions): TextStream;

export class StreamChunker {
  constructor(options?: string | StreamOptions);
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

export function detectLanguage(text: string): string | undefined;
export function spokenLen(text: string): number;
export function stripMarkdown(text: string): string;
export function cleanText(text: string, lang?: string): string;
export function supportedLanguages(): string[];
export function isSupportedLanguage(lang: string): boolean;
export function tokenizeEn(text: string): string[];
export function normalizerVersion(): string;
export function init(moduleOrPath?: unknown): Promise<unknown>;
export function initSync(module: unknown): unknown;
export default init;
`;

writeFileSync(
  resolve(distDir, "node.d.ts"),
  `${sharedTypes}
export function loadEnPosTagger(): EnPosTagger;
export function posTag(text: string): PosToken[];
`,
);

writeFileSync(
  resolve(distDir, "web.d.ts"),
  `${sharedTypes}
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
