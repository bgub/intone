//! Pure-Rust zero-dependency Averaged Perceptron English POS tagger & Misaki heteronym resolver.
//!
//! Bit-exact mirror of `intone's Python runtime` reading the same compact
//! `PPOS` v1 binary asset (`en_pos.bin.gz`). Compiles cleanly to native CPU and
//! `wasm32-unknown-unknown` with exact `i32` integer scoring over `i8` weights.

use flate2::read::GzDecoder;
use std::borrow::Cow;
use std::io::Read;
#[cfg(feature = "embedded-en-pos")]
use std::sync::OnceLock;

#[inline]
fn is_en_word_char(c: char) -> bool {
    c.is_ascii_alphabetic()
        || matches!(c, '\u{00C0}'..='\u{00D6}' | '\u{00D8}'..='\u{00F6}' | '\u{00F8}'..='\u{00FF}')
}

/// Tokenize English text into the word + punctuation stream expected by [`EnPosTagger::tag`].
///
/// Matches contractions and hyphenated words (`don't`, `well-read`) as single tokens and
/// splits punctuation into individual tokens.
pub fn tokenize_en(text: &str) -> Vec<&str> {
    let mut out = Vec::with_capacity((text.len() / 5).max(8));
    let bytes = text.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;
    while i < n {
        let b = bytes[i];
        if b < 0x80 {
            if b.is_ascii_whitespace() {
                i += 1;
                continue;
            }
            if b.is_ascii_alphabetic() {
                let start = i;
                i += 1;
                while i < n {
                    let nb = bytes[i];
                    if nb < 0x80 {
                        if nb.is_ascii_alphabetic() {
                            i += 1;
                        } else if (nb == b'\'' || nb == b'-') && i + 1 < n {
                            let next_b = bytes[i + 1];
                            if next_b.is_ascii_alphabetic() {
                                i += 2;
                            } else if next_b >= 0x80 {
                                let ch = text[i + 1..].chars().next().unwrap();
                                if is_en_word_char(ch) {
                                    i += 1 + ch.len_utf8();
                                } else {
                                    break;
                                }
                            } else {
                                break;
                            }
                        } else {
                            break;
                        }
                    } else {
                        let ch = text[i..].chars().next().unwrap();
                        if is_en_word_char(ch) {
                            i += ch.len_utf8();
                        } else {
                            break;
                        }
                    }
                }
                out.push(&text[start..i]);
            } else {
                out.push(&text[i..i + 1]);
                i += 1;
            }
        } else {
            let ch = text[i..].chars().next().unwrap();
            let clen = ch.len_utf8();
            if ch.is_whitespace() {
                i += clen;
                continue;
            }
            if is_en_word_char(ch) {
                let start = i;
                i += clen;
                while i < n {
                    let c2 = text[i..].chars().next().unwrap();
                    if is_en_word_char(c2) {
                        i += c2.len_utf8();
                    } else if (c2 == '\'' || c2 == '-') && i + 1 < n {
                        let c3 = text[i + 1..].chars().next().unwrap();
                        if is_en_word_char(c3) {
                            i += 1 + c3.len_utf8();
                        } else {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                out.push(&text[start..i]);
            } else {
                out.push(&text[i..i + clen]);
                i += clen;
            }
        }
    }
    out
}

/// Tokenize and tag raw English text with Penn Treebank POS tags using the embedded `1.22 MB`
/// `en_pos.bin.gz` model.
#[cfg(feature = "embedded-en-pos")]
pub fn pos_tag(text: &str) -> Vec<(&str, &'static str)> {
    EnPosTagger::embedded().tag_text(text)
}

/// Optional Misaki-dictionary heteronym resolution helpers built on top of [`EnPosTagger`].
pub mod misaki {
    use std::collections::HashMap;

    const NON_POS_KEYS: &[&str] = &[
        "STRONG",
        "CONSONANT",
        "VOWEL",
        "ARGUE",
        "DRAIN",
        "SEW",
        "None",
    ];

    /// Return true if a Misaki dict entry is POS-keyed (and not semantic/phonological/weak-strong).
    pub fn is_resolvable_heteronym(entry: &HashMap<String, Option<String>>) -> bool {
        !entry.keys().any(|k| NON_POS_KEYS.contains(&k.as_str()))
    }

    /// Resolve a Misaki heteronym dict using a Penn Treebank POS tag.
    ///
    /// Mirrors `Misaki heteronym resolution` bit-for-bit.
    pub fn resolve_en_heteronym<'a>(
        word: &str,
        entry: &'a HashMap<String, Option<String>>,
        tag: &str,
        next_word: Option<&str>,
    ) -> Option<&'a str> {
        if !is_resolvable_heteronym(entry) {
            return None;
        }

        let low = word.to_lowercase();

        // `used`: /jˈust/ ONLY when immediately followed by "to" (case-insensitive);
        // otherwise /jˈuzd/ ("He used a hammer").
        if low == "used" {
            let key = if next_word.is_some_and(|nw| nw.eq_ignore_ascii_case("to")) {
                "VBD"
            } else {
                "DEFAULT"
            };
            return entry.get(key).and_then(|v| v.as_deref());
        }

        // `Polish` vs `polish`: capitalized `Polish` -> /pˈOlɪʃ/ unless verb ("Polish the silver");
        // lowercase `polish` (verb or noun, e.g. "nail polish") -> /pˈɑlɪʃ/.
        if low == "polish" {
            let key = if word == "Polish" && !tag.starts_with("VB") {
                "ADJ"
            } else {
                "VERB"
            };
            return entry.get(key).and_then(|v| v.as_deref());
        }

        // Exact PTB tag first (VBD, VBN, DT only — intentionally excluding VBP so
        // present non-3sg "I read books" uses DEFAULT /ɹˈid/ instead of past tense).
        if matches!(tag, "VBD" | "VBN" | "DT") {
            if let Some(val) = entry.get(tag) {
                return val.as_deref();
            }
        }

        // Coarse Penn Treebank -> Misaki tag mapping.
        let mapped = if tag.starts_with("NN") {
            Some("NOUN")
        } else if tag.starts_with("VB") {
            Some("VERB")
        } else if tag.starts_with("JJ") {
            Some("ADJ")
        } else if tag.starts_with("RB") {
            Some("ADV")
        } else {
            None
        };

        if let Some(mkey) = mapped {
            if let Some(val) = entry.get(mkey) {
                return val.as_deref();
            }
        }

        entry.get("DEFAULT").and_then(|v| v.as_deref())
    }
}

pub use misaki::{is_resolvable_heteronym, resolve_en_heteronym};

#[inline]
fn norm_word(w: &str) -> Cow<'_, str> {
    let b = w.as_bytes();
    if b.len() == 4 && b.iter().all(u8::is_ascii_digit) {
        return Cow::Borrowed("!YEAR");
    }
    if b.first().is_some_and(u8::is_ascii_digit) {
        return Cow::Borrowed("!DIGITS");
    }
    if b.iter().all(|&c| c < 0x80 && !c.is_ascii_uppercase()) {
        return Cow::Borrowed(w);
    }
    Cow::Owned(w.to_lowercase())
}

fn word_shape(raw: &str, is_start: bool) -> &'static str {
    let mut char_count = 0usize;
    let mut has_upper = false;
    let mut has_lower = false;
    let mut first_upper = false;
    for (idx, ch) in raw.chars().enumerate() {
        char_count += 1;
        if ch.is_uppercase() {
            has_upper = true;
            if idx == 0 {
                first_upper = true;
            }
        } else if ch.is_lowercase() {
            has_lower = true;
        }
    }
    if char_count > 1 && has_upper && !has_lower {
        return "U";
    }
    if first_upper {
        if is_start {
            "S"
        } else {
            "T"
        }
    } else {
        "l"
    }
}

fn suffix3(s: &str) -> &str {
    match s.char_indices().rev().nth(2) {
        Some((idx, _)) => &s[idx..],
        None => s,
    }
}

fn first_char_str(s: &str) -> &str {
    match s.chars().next() {
        Some(c) => &s[..c.len_utf8()],
        None => "",
    }
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.data.len())
            .ok_or_else(|| "Unexpected EOF in en_pos binary".to_string())?;
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn read_u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    fn read_u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn read_utf8(&mut self, len: usize) -> Result<&'a [u8], String> {
        let raw = self.take(len)?;
        std::str::from_utf8(raw).map_err(|e| format!("Invalid UTF-8 in en_pos binary: {e}"))?;
        Ok(raw)
    }
}

#[inline]
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub struct EnPosTagger {
    classes: Vec<String>,
    /// Shared UTF-8 byte arena for `tagdict` words and `feat_index` feature keys.
    arena: Box<[u8]>,
    /// `(off, len, class_idx)` entries for unambiguous words.
    tagdict: Box<[(u32, u8, u8)]>,
    /// Open-addressed FNV-1a hash slots (`u32::MAX` = empty) indexing `tagdict`.
    tagdict_slots: Box<[u32]>,
    /// `(off, len, weight_start, weight_len)` entries for perceptron features.
    feat_index: Box<[(u32, u16, u32, u8)]>,
    /// Open-addressed FNV-1a hash slots (`u32::MAX` = empty) indexing `feat_index`.
    feat_slots: Box<[u32]>,
    /// Cached `(weight_start, weight_len)` for the `"b"` bias feature.
    bias_weights: Option<(u32, u8)>,
    /// Flat packed `(tag_idx, weight_i8)` entries for cache-friendly, low-overhead lookup.
    weights_data: Box<[(u8, i8)]>,
}

impl EnPosTagger {
    /// Load a `PPOS` v1 binary file (raw or gzip-compressed) from disk.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_file(path: impl AsRef<std::path::Path>) -> Result<Self, String> {
        let bytes = std::fs::read(path.as_ref())
            .map_err(|e| format!("Failed to read {}: {e}", path.as_ref().display()))?;
        Self::from_bytes(&bytes)
    }

    /// Return a lazily initialized singleton using the embedded `en_pos.bin.gz` model.
    #[cfg(feature = "embedded-en-pos")]
    pub fn embedded() -> &'static Self {
        static TAGGER: OnceLock<EnPosTagger> = OnceLock::new();
        TAGGER.get_or_init(|| {
            const BYTES: &[u8] = include_bytes!("../assets/en_pos.bin.gz");
            Self::from_bytes(BYTES).expect("embedded en_pos.bin.gz is valid PPOS v1")
        })
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let owned;
        let data: &[u8] = if bytes.len() >= 2 && bytes[0] == 0x1F && bytes[1] == 0x8B {
            let cap_hint = if bytes.len() >= 18 {
                let tail = &bytes[bytes.len() - 4..];
                (u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]) as usize)
                    .min(32 * 1024 * 1024)
            } else {
                bytes.len() * 4
            };
            let mut dec = GzDecoder::new(bytes);
            let mut buf = Vec::with_capacity(cap_hint);
            dec.read_to_end(&mut buf)
                .map_err(|e| format!("Failed to gunzip en_pos.bin.gz: {e}"))?;
            owned = buf;
            &owned
        } else {
            bytes
        };

        let mut cur = Cursor::new(data);
        if cur.take(4).ok() != Some(b"PPOS".as_slice()) {
            return Err("Invalid en_pos binary header (expected PPOS magic)".to_string());
        }
        let version = cur.read_u8()?;
        let flags = cur.read_u8()?;
        if version != 1 || flags != 0 {
            return Err(format!("Unsupported PPOS version={version} flags={flags}"));
        }
        let n_classes = cur.read_u16()? as usize;

        let mut classes = Vec::with_capacity(n_classes);
        for _ in 0..n_classes {
            let clen = cur.read_u8()? as usize;
            let raw = cur.read_utf8(clen)?;
            classes.push(std::str::from_utf8(raw).unwrap().to_string());
        }

        let mut arena = Vec::with_capacity(data.len() / 2);

        let n_tagdict = cur.read_u32()? as usize;
        let mut tagdict = Vec::with_capacity(n_tagdict);
        let td_cap = (n_tagdict.saturating_mul(2).max(16)).next_power_of_two();
        let td_mask = td_cap - 1;
        let mut tagdict_slots = vec![u32::MAX; td_cap];
        for idx in 0..n_tagdict {
            let wlen = cur.read_u8()?;
            let tag_idx = cur.read_u8()?;
            if (tag_idx as usize) >= n_classes {
                return Err("Out-of-range tag_idx in tagdict".to_string());
            }
            let raw = cur.read_utf8(wlen as usize)?;
            let off = u32::try_from(arena.len()).map_err(|_| "en_pos arena overflow")?;
            arena.extend_from_slice(raw);
            tagdict.push((off, wlen, tag_idx));
            let mut slot = (fnv1a_64(raw) as usize) & td_mask;
            while tagdict_slots[slot] != u32::MAX {
                slot = (slot + 1) & td_mask;
            }
            tagdict_slots[slot] = idx as u32;
        }

        let n_features = cur.read_u32()? as usize;
        let mut feat_index = Vec::with_capacity(n_features);
        let mut weights_data = Vec::with_capacity(n_features * 3);
        let ft_cap = (n_features.saturating_mul(2).max(16)).next_power_of_two();
        let ft_mask = ft_cap - 1;
        let mut feat_slots = vec![u32::MAX; ft_cap];
        let mut bias_weights = None;
        for idx in 0..n_features {
            let flen = cur.read_u16()?;
            let nw = cur.read_u8()?;
            let raw = cur.read_utf8(flen as usize)?;
            let off = u32::try_from(arena.len()).map_err(|_| "en_pos arena overflow")?;
            arena.extend_from_slice(raw);
            let start = weights_data.len() as u32;
            let weight_bytes = cur.take((nw as usize) * 2)?;
            for &[ci, w] in weight_bytes.as_chunks::<2>().0 {
                if (ci as usize) >= n_classes {
                    return Err("Out-of-range class index in weights".to_string());
                }
                weights_data.push((ci, w as i8));
            }
            if raw == b"b" {
                bias_weights = Some((start, nw));
            }
            feat_index.push((off, flen, start, nw));
            let mut slot = (fnv1a_64(raw) as usize) & ft_mask;
            while feat_slots[slot] != u32::MAX {
                slot = (slot + 1) & ft_mask;
            }
            feat_slots[slot] = idx as u32;
        }

        Ok(Self {
            classes,
            arena: arena.into_boxed_slice(),
            tagdict: tagdict.into_boxed_slice(),
            tagdict_slots: tagdict_slots.into_boxed_slice(),
            feat_index: feat_index.into_boxed_slice(),
            feat_slots: feat_slots.into_boxed_slice(),
            bias_weights,
            weights_data: weights_data.into_boxed_slice(),
        })
    }

    #[inline]
    fn get_tagdict(&self, word: &str) -> Option<usize> {
        let target = word.as_bytes();
        let mask = self.tagdict_slots.len() - 1;
        let mut slot = (fnv1a_64(target) as usize) & mask;
        loop {
            let idx = self.tagdict_slots[slot];
            if idx == u32::MAX {
                return None;
            }
            let &(o, l, ci) = &self.tagdict[idx as usize];
            if &self.arena[o as usize..o as usize + l as usize] == target {
                return Some(ci as usize);
            }
            slot = (slot + 1) & mask;
        }
    }

    #[inline]
    fn add_feat_bytes(&self, target: &[u8], scores: &mut [i32]) {
        let mask = self.feat_slots.len() - 1;
        let mut slot = (fnv1a_64(target) as usize) & mask;
        loop {
            let idx = self.feat_slots[slot];
            if idx == u32::MAX {
                return;
            }
            let &(o, l, start, nw) = &self.feat_index[idx as usize];
            if &self.arena[o as usize..o as usize + l as usize] == target {
                let s = start as usize;
                for &(ci, w) in &self.weights_data[s..s + nw as usize] {
                    scores[ci as usize] += w as i32;
                }
                return;
            }
            slot = (slot + 1) & mask;
        }
    }

    /// Tag a sequence of English word/punctuation tokens with Penn Treebank POS tags.
    pub fn tag<'a>(&'a self, tokens: &[&str]) -> Vec<&'a str> {
        let n = tokens.len();
        if n == 0 {
            return Vec::new();
        }
        let n_cls = self.classes.len();
        let mut context: Vec<Cow<'_, str>> = Vec::with_capacity(n + 4);
        context.push(Cow::Borrowed("-START-"));
        context.push(Cow::Borrowed("-START2-"));
        for &tok in tokens {
            context.push(norm_word(tok));
        }
        context.push(Cow::Borrowed("-END-"));
        context.push(Cow::Borrowed("-END2-"));

        let mut prev: &str = "-START-";
        let mut prev2: &str = "-START2-";
        let mut out: Vec<&'a str> = Vec::with_capacity(n);
        let mut stack_scores = [0i32; 64];
        let mut heap_scores: Vec<i32> = if n_cls > stack_scores.len() {
            vec![0i32; n_cls]
        } else {
            Vec::new()
        };
        let scores: &mut [i32] = if n_cls <= stack_scores.len() {
            &mut stack_scores[..n_cls]
        } else {
            &mut heap_scores[..n_cls]
        };
        let mut fbuf = [0u8; 128];
        let mut overflow_buf = Vec::new();

        for (j, &tok) in tokens.iter().enumerate() {
            let tag_str: &'a str = if let Some(ci) = self.get_tagdict(tok) {
                self.classes[ci].as_str()
            } else {
                scores.fill(0);
                let i = j + 2;
                let w = context[i].as_ref();
                let w_m1 = context[i - 1].as_ref();
                let w_m2 = context[i - 2].as_ref();
                let w_p1 = context[i + 1].as_ref();
                let w_p2 = context[i + 2].as_ref();
                let s0 = suffix3(w);
                let sh = word_shape(tok, j == 0);

                // 1. bias
                if let Some((start, nw)) = self.bias_weights {
                    let s = start as usize;
                    for &(ci, w) in &self.weights_data[s..s + nw as usize] {
                        scores[ci as usize] += w as i32;
                    }
                }

                // Helper macro writing into the stack buffer with zero heap allocations.
                macro_rules! score_f {
                    ($($part:expr),+) => {{
                        let mut total = 0usize;
                        $(total += $part.len();)+
                        if total <= fbuf.len() {
                            let mut pos = 0usize;
                            $(
                                let pb = $part.as_bytes();
                                fbuf[pos..pos + pb.len()].copy_from_slice(pb);
                                pos += pb.len();
                            )+
                            self.add_feat_bytes(&fbuf[..pos], scores);
                        } else {
                            overflow_buf.clear();
                            $(overflow_buf.extend_from_slice($part.as_bytes());)+
                            self.add_feat_bytes(&overflow_buf, scores);
                        }
                    }};
                }

                score_f!("s0:", s0);
                score_f!("p0:", first_char_str(w));
                score_f!("t1:", prev);
                score_f!("t2:", prev2);
                score_f!("t12:", prev, " ", prev2);
                score_f!("w0:", w);
                score_f!("tw:", prev, " ", w);
                score_f!("wm1:", w_m1);
                score_f!("sm1:", suffix3(w_m1));
                score_f!("wm2:", w_m2);
                score_f!("wp1:", w_p1);
                score_f!("sp1:", suffix3(w_p1));
                score_f!("wp2:", w_p2);
                score_f!("sh:", sh);
                score_f!("ts:", prev, " ", s0);
                score_f!("w-10:", w_m1, " ", w);
                score_f!("w0+1:", w, " ", w_p1);

                let mut best_ci = 0usize;
                let mut best_s = scores[0];
                for (ci, &s) in scores.iter().enumerate().skip(1) {
                    if s > best_s {
                        best_s = s;
                        best_ci = ci;
                    }
                }
                self.classes[best_ci].as_str()
            };
            out.push(tag_str);
            prev2 = prev;
            prev = tag_str;
        }
        out
    }

    /// Convenience helper: tokenize raw English text with [`tokenize_en`] and return `(token, tag)` pairs.
    pub fn tag_text<'s, 't>(&'s self, text: &'t str) -> Vec<(&'t str, &'s str)> {
        let tokens = tokenize_en(text);
        let tags = self.tag(&tokens);
        tokens.into_iter().zip(tags).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn map_of(pairs: &[(&str, Option<&str>)]) -> HashMap<String, Option<String>> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.map(str::to_string)))
            .collect()
    }

    #[test]
    fn test_unicode_suffix_and_shape() {
        assert_eq!(suffix3("café"), "afé");
        assert_eq!(suffix3("ab"), "ab");
        assert_eq!(suffix3("hello"), "llo");
        assert_eq!(word_shape("NASA", false), "U");
        assert_eq!(word_shape("Polish", false), "T");
        assert_eq!(word_shape("Polish", true), "S");
        assert_eq!(word_shape("polish", false), "l");
        assert_eq!(word_shape("A", true), "S");
    }

    #[test]
    fn test_resolve_misaki_rules() {
        let read_e = map_of(&[
            ("DEFAULT", Some("ɹˈid")),
            ("ADJ", Some("ɹˈɛd")),
            ("VBD", Some("ɹˈɛd")),
            ("VBN", Some("ɹˈɛd")),
            ("VBP", Some("ɹˈɛd")),
        ]);
        assert_eq!(
            resolve_en_heteronym("read", &read_e, "VBD", None),
            Some("ɹˈɛd")
        );
        assert_eq!(
            resolve_en_heteronym("read", &read_e, "VBN", None),
            Some("ɹˈɛd")
        );
        assert_eq!(
            resolve_en_heteronym("read", &read_e, "JJ", None),
            Some("ɹˈɛd")
        );
        // VBP MUST fall back to DEFAULT (present tense), NOT past tense!
        assert_eq!(
            resolve_en_heteronym("read", &read_e, "VBP", None),
            Some("ɹˈid")
        );
        assert_eq!(
            resolve_en_heteronym("read", &read_e, "VB", None),
            Some("ɹˈid")
        );

        let used_e = map_of(&[("DEFAULT", Some("jˈuzd")), ("VBD", Some("jˈust"))]);
        assert_eq!(
            resolve_en_heteronym("used", &used_e, "VBD", Some("to")),
            Some("jˈust")
        );
        assert_eq!(
            resolve_en_heteronym("used", &used_e, "VBD", Some("TO")),
            Some("jˈust")
        );
        assert_eq!(
            resolve_en_heteronym("used", &used_e, "VBD", Some("a")),
            Some("jˈuzd")
        );
        assert_eq!(
            resolve_en_heteronym("used", &used_e, "VBD", None),
            Some("jˈuzd")
        );

        let polish_e = map_of(&[("ADJ", Some("pˈOlɪʃ")), ("VERB", Some("pˈɑlɪʃ"))]);
        assert_eq!(
            resolve_en_heteronym("Polish", &polish_e, "JJ", None),
            Some("pˈOlɪʃ")
        );
        assert_eq!(
            resolve_en_heteronym("Polish", &polish_e, "NNP", None),
            Some("pˈOlɪʃ")
        );
        assert_eq!(
            resolve_en_heteronym("Polish", &polish_e, "VB", None),
            Some("pˈɑlɪʃ")
        );
        assert_eq!(
            resolve_en_heteronym("polish", &polish_e, "NN", None),
            Some("pˈɑlɪʃ")
        );
        assert_eq!(
            resolve_en_heteronym("polish", &polish_e, "VB", None),
            Some("pˈɑlɪʃ")
        );

        let aa_e = map_of(&[("DEFAULT", Some("ˈɑˌɑ")), ("NOUN", None)]);
        assert_eq!(resolve_en_heteronym("AA", &aa_e, "NNP", None), None);
        assert_eq!(resolve_en_heteronym("AA", &aa_e, "UH", None), Some("ˈɑˌɑ"));

        let the_e = map_of(&[("CONSONANT", Some("ðə")), ("VOWEL", Some("ði"))]);
        assert!(!is_resolvable_heteronym(&the_e));
        assert_eq!(resolve_en_heteronym("the", &the_e, "DT", None), None);

        let have_e = map_of(&[("DEFAULT", Some("hæv")), ("None", Some("hˈæv"))]);
        assert!(!is_resolvable_heteronym(&have_e));
    }

    #[test]
    fn test_ppos_v1_binary_roundtrip() {
        let mut raw = Vec::new();
        raw.extend_from_slice(b"PPOS");
        raw.extend_from_slice(&[1u8, 0u8]);
        raw.extend_from_slice(&2u16.to_le_bytes());
        for cls in ["NN", "VB"] {
            raw.push(cls.len() as u8);
            raw.extend_from_slice(cls.as_bytes());
        }
        raw.extend_from_slice(&1u32.to_le_bytes());
        raw.extend_from_slice(&[3u8, 0u8]);
        raw.extend_from_slice(b"cat");
        raw.extend_from_slice(&1u32.to_le_bytes());
        let f = b"w0:run";
        raw.extend_from_slice(&(f.len() as u16).to_le_bytes());
        raw.push(1u8);
        raw.extend_from_slice(f);
        raw.extend_from_slice(&[1u8, 10i8 as u8]);

        let tagger = EnPosTagger::from_bytes(&raw).unwrap();
        assert_eq!(tagger.tag(&["cat", "run"]), vec!["NN", "VB"]);
        assert_eq!(
            tokenize_en("She's well-read, isn't she?"),
            vec!["She's", "well-read", ",", "isn't", "she", "?"]
        );
    }

    #[cfg(feature = "embedded-en-pos")]
    #[test]
    fn test_embedded_en_pos_heteronyms() {
        let tagger = EnPosTagger::embedded();
        let past = tagger.tag_text("She read the entire book yesterday.");
        assert_eq!(past[1], ("read", "VBD"));
        let pres = tagger.tag_text("I read books every morning.");
        assert_eq!(pres[1], ("read", "VBP"));
    }
}
