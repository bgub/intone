//! Multilingual TTS text normalizer (`NORMALIZER_VERSION = "5.0.2"`).
//! Covers all 25 languages (`en`, `fr`, `es`, `pt`, `de`, `cs`, `it`, `ru`, `uk`,
//! `pl`, `nl`, `sv`, `tr`, `ar`, `fa`, `ur`, `hi`, `bn`, `th`, `vi`, `id`, `zh`,
//! `yue`, `ja`, `ko`) and Unicode cleanup.

mod ar;
mod bn;
pub(crate) mod common;
mod cs;
mod de;
mod en;
mod es;
mod fa;
mod fr;
mod hard_text;
mod hi;
mod id;
mod it;
mod ja;
mod ko;
mod nl;
mod pl;
mod pt;
mod ru;
mod sv;
mod th;
mod tr;
mod uk;
mod ur;
mod vi;
mod zh;

use crate::language::{Locale, UnsupportedLanguage};
use common::{collapse_ws, restore_final_period};
use regex::Regex;
use std::borrow::Cow;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

use ar::normalize_ar;
use bn::normalize_bn;
use cs::normalize_cs;
use de::normalize_de;
use en::normalize_en;
use es::normalize_es;
use fa::normalize_fa;
use fr::normalize_fr;
use hi::normalize_hi;
use id::normalize_id;
use it::normalize_it;
use ja::normalize_ja;
use ko::normalize_ko;
use nl::normalize_nl;
use pl::normalize_pl;
use pt::normalize_pt;
use ru::normalize_ru;
use sv::normalize_sv;
use th::normalize_th;
use tr::normalize_tr;
use uk::normalize_uk;
use ur::normalize_ur;
use vi::normalize_vi;
use zh::{normalize_yue, normalize_zh};

pub const NORMALIZER_VERSION: &str = "5.0.2";

// Unicode decimal digits occur in consecutive groups of ten. Convert them
// only for languages with rules that interpret numbers, leaving other scripts untouched.
fn ascii_decimal(c: char) -> char {
    use unicode_general_category::{get_general_category, GeneralCategory::DecimalNumber};
    if c.is_ascii() || get_general_category(c) != DecimalNumber {
        return c;
    }
    let mut first = c as u32;
    while char::from_u32(first - 1).is_some_and(|prev| get_general_category(prev) == DecimalNumber)
    {
        first -= 1;
    }
    char::from_digit((c as u32 - first) % 10, 10).unwrap()
}

/// True if every character is ASCII or an internal PUA sentinel (`\u{E000}..=\u{E01F}`),
/// which is already NFC and contains no emojis, curly quotes, or Unicode Format characters.
#[inline]
fn is_ascii_or_pua_sentinel(text: &str) -> bool {
    let b = text.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] < 0x80 {
            i += 1;
        } else if i + 2 < b.len() && b[i] == 0xEE && b[i + 1] == 0x80 && (0x80..=0x9F).contains(&b[i + 2]) {
            i += 3;
        } else {
            return false;
        }
    }
    true
}

/// Strip emojis/control/format characters (preserving ZWNJ/ZWJ for scripts that need them),
/// normalize curly apostrophes for Latin scripts, collapse whitespace, and NFC-normalize.
///
/// This is the cleanup [`normalize`](crate::normalize) runs first; it leaves numbers alone.
pub fn clean_text(text: &str, lang: &str) -> Result<String, UnsupportedLanguage> {
    Ok(clean(text, Locale::resolve(lang, text)?.lang))
}

pub(crate) fn clean(text: &str, language: &str) -> String {
    // Fast path: ASCII (+ internal PUA sentinels) is already NFC and contains no emojis,
    // curly quotes, or Unicode Format characters.
    if is_ascii_or_pua_sentinel(text) {
        let mut out = String::with_capacity(text.len());
        let mut in_ws = true;
        let bytes = text.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            let b = bytes[i];
            if b < 0x80 {
                if b.is_ascii_whitespace() {
                    if !in_ws {
                        out.push(' ');
                        in_ws = true;
                    }
                } else if b >= 0x20 && b != 0x7F {
                    out.push(b as char);
                    in_ws = false;
                }
                i += 1;
            } else {
                out.push_str(&text[i..i + 3]);
                in_ws = false;
                i += 3;
            }
        }
        if out.ends_with(' ') {
            out.pop();
        }
        return out;
    }

    let keep_joiners = matches!(language, "fa" | "ur" | "ar" | "hi" | "bn" | "th");
    let latin_apos = matches!(
        language,
        "en" | "fr" | "es" | "de" | "it" | "pt" | "nl" | "cs" | "pl" | "sv" | "tr" | "id" | "vi"
    );
    let nfc: String = text.nfc().collect();
    static EMOJI: OnceLock<Regex> = OnceLock::new();
    let emoji = EMOJI.get_or_init(|| {
        Regex::new(concat!(
            r"\p{Extended_Pictographic}[\u{fe0e}\u{fe0f}\p{Emoji_Modifier}]*(?:\u{200d}\p{Extended_Pictographic}[\u{fe0e}\u{fe0f}\p{Emoji_Modifier}]*)+|",
            r"[#*0-9]\u{fe0f}?\u{20e3}|[\p{Extended_Pictographic}\p{Regional_Indicator}\p{Emoji_Modifier}\u{2700}-\u{27bf}\u{fe0e}\u{fe0f}\u{0640}]"
        ))
        .unwrap()
    });
    let nfc = emoji.replace_all(&nfc, "");
    let mut cleaned = String::with_capacity(nfc.len());
    for ch in nfc.chars() {
        if ch.is_control()
            || unicode_general_category::get_general_category(ch)
                == unicode_general_category::GeneralCategory::Format
        {
            if keep_joiners && matches!(ch, '\u{200C}' | '\u{200D}') {
                cleaned.push(ch);
            } else if ch.is_whitespace() {
                cleaned.push(' ');
            }
            continue;
        }
        if latin_apos && matches!(ch, '\u{2018}' | '\u{2019}') {
            cleaned.push('\'');
        } else {
            cleaned.push(ch);
        }
    }
    collapse_ws(&cleaned).nfc().collect()
}

// ============================================================================
// Public entry points
// ============================================================================

/// Run the per-language rule-based normalization pass on already-cleaned/stashed text.
pub(crate) fn normalize_core(
    text: &str,
    locale: Locale,
    is_known_en_word: &dyn Fn(&str) -> bool,
) -> String {
    let s: Cow<'_, str> = if text.is_ascii() {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(text.chars().map(ascii_decimal).collect())
    };

    let out = match locale.lang {
        "en" => normalize_en(&s, is_known_en_word, locale.american),
        "fr" => normalize_fr(&s),
        "es" => normalize_es(&s),
        "pt" => normalize_pt(&s),
        "de" => normalize_de(&s),
        "cs" => normalize_cs(&s),
        "it" => normalize_it(&s),
        "ru" => normalize_ru(&s),
        "uk" => normalize_uk(&s),
        "pl" => normalize_pl(&s),
        "nl" => normalize_nl(&s),
        "sv" => normalize_sv(&s),
        "tr" => normalize_tr(&s),
        "ar" => normalize_ar(&s),
        "fa" => normalize_fa(&s),
        "ur" => normalize_ur(&s),
        "hi" => normalize_hi(&s),
        "bn" => normalize_bn(&s),
        "th" => normalize_th(&s),
        "vi" => normalize_vi(&s),
        "id" => normalize_id(&s),
        "zh" => normalize_zh(&s),
        "yue" => normalize_yue(&s),
        "ja" => normalize_ja(&s),
        "ko" => normalize_ko(&s),
        other => unreachable!("no normalizer for {other}"),
    };
    restore_final_period(text, out)
}
