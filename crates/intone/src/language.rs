//! Language tags, plus zero-ML script + trigram/word-frequency detection for all 25 supported
//! languages.

use std::collections::HashMap;
use std::fmt;
use std::sync::OnceLock;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
use unicode_script::{Script, UnicodeScript};

/// Primary codes of all supported languages. Regional tags such as `"en-GB"`, `"pt_BR"`, and
/// `"zh-HK"` (Cantonese) are accepted wherever a language is expected.
pub const SUPPORTED_LANGUAGES: &[&str] = &[
    "en", "fr", "es", "pt", "de", "cs", "it", "ru", "uk", "pl", "nl", "sv", "tr", "ar", "fa", "ur",
    "hi", "bn", "th", "vi", "id", "zh", "yue", "ja", "ko",
];

/// The requested language is neither supported nor `"auto"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedLanguage(String);

impl fmt::Display for UnsupportedLanguage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Unsupported language {:?}; expected 'auto' or one of: {} (regional tags like 'en-GB' also work)",
            self.0,
            SUPPORTED_LANGUAGES.join(", ")
        )
    }
}

impl std::error::Error for UnsupportedLanguage {}

/// A supported language plus the only regional distinction the normalizers act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Locale {
    pub lang: &'static str,
    /// North American English conventions: month-first dates and "negative" numbers.
    pub american: bool,
}

impl Locale {
    fn new(lang: &'static str) -> Self {
        Self {
            lang,
            american: lang == "en",
        }
    }

    /// Parse a language tag case-insensitively. `None` means `"auto"`.
    pub(crate) fn parse(tag: &str) -> Result<Option<Self>, UnsupportedLanguage> {
        let unsupported = || UnsupportedLanguage(tag.to_string());
        let lower = tag.to_ascii_lowercase();
        if lower == "auto" {
            return Ok(None);
        }
        let mut subtags = lower.split(['-', '_']);
        let primary = subtags.next().unwrap_or_default();
        let rest: Vec<&str> = subtags.collect();
        if rest
            .iter()
            .any(|t| !(1..=8).contains(&t.len()) || !t.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            return Err(unsupported());
        }
        let has = |options: &[&str]| rest.iter().any(|t| options.contains(t));
        let primary = match primary {
            "zh" if has(&["hk", "mo", "yue"]) => "yue",
            "cmn" => "zh",
            other => other,
        };
        let lang = SUPPORTED_LANGUAGES
            .iter()
            .find(|l| **l == primary)
            .ok_or_else(unsupported)?;
        let mut locale = Self::new(lang);
        if locale.american {
            let region = rest.iter().find(|t| t.len() == 2);
            locale.american = region.is_none_or(|r| matches!(*r, "us" | "ca" | "ph"));
        }
        Ok(Some(locale))
    }

    pub(crate) fn detect(text: &str) -> Option<Self> {
        detect(text).map(Self::new)
    }

    pub(crate) fn resolve(tag: &str, text: &str) -> Result<Self, UnsupportedLanguage> {
        Ok(Self::parse(tag)?
            .or_else(|| Self::detect(text))
            .unwrap_or_default())
    }
}

/// US English, the default everywhere and the fallback when detection can't tell.
impl Default for Locale {
    fn default() -> Self {
        Self::new("en")
    }
}

/// Whether `lang` (a code like `"en"` or a regional tag like `"en-GB"`) is supported.
pub fn is_supported_language(lang: &str) -> bool {
    matches!(Locale::parse(lang), Ok(Some(_)))
}

/// Trigram and word scores per language, grouped by script.
static PROFILES: &str = include_str!("../assets/lang_profiles.txt");

/// The best language must lead the runner-up by this many points (2 points = a factor of e)...
const MARGIN: u32 = 4;
/// ...by more over English, because unclear text is read as English anyway...
const MARGIN_OVER_ENGLISH: u32 = 10;
/// ...and by more when there is little text to go on.
const SHORT_TEXT_FEATURES: u32 = 8;
/// Head start for supported languages over the ones that are only there to be ruled out.
const SUPPORTED_BONUS: u32 = 9;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Latin,
    Cyrillic,
    Arabic,
    Devanagari,
    Bengali,
    Thai,
    /// Han and kana.
    Cjk,
    Hangul,
    Unsupported,
}

impl Group {
    /// `None` for characters shared between scripts, such as digits and punctuation.
    fn of(c: char) -> Option<Self> {
        Some(match c.script() {
            Script::Latin => Self::Latin,
            Script::Cyrillic => Self::Cyrillic,
            Script::Arabic => Self::Arabic,
            Script::Devanagari => Self::Devanagari,
            Script::Bengali => Self::Bengali,
            Script::Thai => Self::Thai,
            Script::Han | Script::Hiragana | Script::Katakana => Self::Cjk,
            Script::Hangul => Self::Hangul,
            Script::Common | Script::Inherited | Script::Unknown => return None,
            _ => Self::Unsupported,
        })
    }

    /// Rough share of a word that one character stands for, in quarters, for scripts that don't
    /// reliably put spaces between words.
    fn quarter_words_per_char(self) -> Option<usize> {
        match self {
            Self::Thai => Some(1),
            Self::Cjk => Some(2),
            Self::Hangul => Some(3),
            _ => None,
        }
    }
}

/// The script most of the words are in. On a tie Latin loses, because brand names and loanwords
/// in Latin letters are common in other scripts and the reverse is rare.
fn dominant_group(text: &str) -> Option<Group> {
    let mut quarter_words = [0usize; Group::Unsupported as usize + 1];
    let mut groups = [None; Group::Unsupported as usize + 1];
    let mut word = None;
    for c in text.chars() {
        let Some(group) = Group::of(c) else {
            if c.is_whitespace() || c.is_ascii_punctuation() && c != '\'' {
                word = None;
            }
            continue;
        };
        let amount = match group.quarter_words_per_char() {
            Some(quarters) => quarters,
            None if word == Some(group) => 0,
            None => 4,
        };
        word = Some(group);
        quarter_words[group as usize] += amount;
        groups[group as usize] = Some(group);
    }
    // `max_by_key` keeps the last of equals, and Latin comes first.
    groups
        .into_iter()
        .flatten()
        .max_by_key(|g| quarter_words[*g as usize])
}

/// Cyrillic letters that aren't in every alphabet, and the ones each language does use. Relatives
/// share so many words that a letter from outside the alphabet is the better clue.
const VARIABLE_LETTERS: &str = "ёйщъыьэюяиіїєґўјљњћђџѓќѕ";
const OWN_LETTERS: &[(&str, &str)] = &[
    ("ru", "ёйщъыьэюяи"),
    ("uk", "йщьюяиіїєґ"),
    ("bg", "йщъьюяи"),
    ("be", "ёйыьэюяіў"),
    ("sr", "ијљњћђџ"),
    ("mk", "ијљњџѓќѕ"),
];
const FOREIGN_LETTER_PENALTY: u32 = 8;

struct Profiles {
    langs: Vec<&'static str>,
    /// Points per language for each trigram and `_word_`.
    features: HashMap<&'static str, Vec<(u8, u8)>>,
}

impl Profiles {
    fn load(section: &str) -> Self {
        let mut langs = Vec::new();
        let mut features: HashMap<_, Vec<_>> = HashMap::new();
        let mut lines = PROFILES.lines().skip_while(|line| *line != section).skip(1);
        for line in lines.by_ref().take_while(|line| !line.starts_with('[')) {
            let mut fields = line.split(' ');
            let lang = langs.len() as u8;
            langs.extend(fields.next());
            for (points, names) in fields.filter_map(|field| field.split_once(':')) {
                let points = points.parse().unwrap_or(0);
                for name in names.split(',') {
                    features.entry(name).or_default().push((lang, points));
                }
            }
        }
        Self { langs, features }
    }

    /// The best-scoring supported language, or `None` when it's a close call.
    fn best(&self, text: &str, group: Group) -> Option<&'static str> {
        let mut scores: Vec<u32> = self
            .langs
            .iter()
            .map(|lang| {
                if SUPPORTED_LANGUAGES.contains(lang) {
                    SUPPORTED_BONUS
                } else {
                    0
                }
            })
            .collect();
        let mut total = 0u32;
        let mut add = |feature: &str| {
            total += 1;
            for &(lang, points) in self.features.get(feature).into_iter().flatten() {
                scores[lang as usize] += u32::from(points);
            }
        };

        let lower = text
            .split_whitespace()
            .filter(|t| !t.contains("://") && !t.contains('@') && !t.starts_with("www."))
            .flat_map(|t| t.nfc().chain([' ']))
            .collect::<String>()
            .to_lowercase()
            .replace('’', "'");
        let in_word = |c: char| match Group::of(c) {
            Some(g) => g == group && !c.is_numeric(),
            None => c == '\'' || c == '\u{200C}' || is_combining_mark(c),
        };
        let mut padded = String::new();
        for word in lower.split(|c| !in_word(c)) {
            let word = word.trim_matches('\'');
            if word.is_empty() {
                continue;
            }
            padded.clear();
            padded.push('_');
            padded.push_str(word);
            padded.push('_');
            let mut starts = padded.char_indices().map(|(i, _)| i);
            let ends = padded.char_indices().map(|(i, c)| i + c.len_utf8()).skip(2);
            let mut chars = 2;
            for end in ends {
                chars += 1;
                add(&padded[starts.next().unwrap_or(0)..end]);
            }
            if chars > 3 {
                add(&padded);
            }
        }

        for (lang, own) in OWN_LETTERS {
            if let Some(i) = self.langs.iter().position(|l| l == lang) {
                let foreign = lower
                    .chars()
                    .filter(|&c| VARIABLE_LETTERS.contains(c) && !own.contains(c))
                    .count() as u32;
                scores[i] = scores[i].saturating_sub(foreign * FOREIGN_LETTER_PENALTY);
            }
        }

        let (best, &score) = scores.iter().enumerate().max_by_key(|(_, s)| **s)?;
        let margin = MARGIN + SHORT_TEXT_FEATURES.saturating_sub(total);
        let clear = scores.iter().enumerate().all(|(i, other)| {
            let margin = match self.langs[i] {
                "en" => margin.max(MARGIN_OVER_ENGLISH),
                _ => margin,
            };
            i == best || score >= other + margin
        });
        let lang = self.langs[best];
        clear
            .then(|| SUPPORTED_LANGUAGES.iter().find(|l| **l == lang).copied())
            .flatten()
    }
}

fn detect_by_profile(text: &str, group: Group) -> Option<&'static str> {
    static LATIN: OnceLock<Profiles> = OnceLock::new();
    static CYRILLIC: OnceLock<Profiles> = OnceLock::new();
    static ARABIC: OnceLock<Profiles> = OnceLock::new();
    let (cell, section) = match group {
        Group::Latin => (&LATIN, "[latin]"),
        Group::Cyrillic => (&CYRILLIC, "[cyrillic]"),
        Group::Arabic => (&ARABIC, "[arabic]"),
        _ => return None,
    };
    cell.get_or_init(|| Profiles::load(section)).best(text, group)
}

fn detect_arabic(text: &str) -> &'static str {
    detect_by_profile(text, Group::Arabic).unwrap_or_else(|| {
        let has = |set: &str| text.contains(|c| set.contains(c));
        if has("ٹڈڑںےھہ") {
            "ur"
        } else if has("پچژگکی") {
            "fa"
        } else {
            "ar"
        }
    })
}

fn detect_cjk(text: &str) -> &'static str {
    let count = |f: fn(char) -> bool| text.chars().filter(|&c| f(c)).count();
    let kana = count(|c| matches!(c.script(), Script::Hiragana | Script::Katakana));
    let han = count(|c| c.script() == Script::Han);
    let has = |set: &str| text.contains(|c| set.contains(c));
    // A lone の turns up in Chinese brand names. The second set is characters only Japan simplified.
    if kana * 10 > han || has("発売円駅価気検対応図権沢広県団様働込") {
        "ja"
    } else if has("嘅喺唔咗佢哋嘢畀係咁冇啲嗰喎啦嚟乜睇瞓攞噉嗌俾啱嘞㗎") {
        "yue"
    } else {
        "zh"
    }
}

/// Detect which of the 25 supported languages `text` is in.
///
/// Returns `None` when it can't tell: no letters, too little text ("OK", "no"), a near tie, or a
/// language that isn't supported (a few common neighbors, such as Danish, are recognized as such).
pub fn detect(text: &str) -> Option<&'static str> {
    let group = dominant_group(text)?;
    match group {
        Group::Latin | Group::Cyrillic => detect_by_profile(text, group),
        Group::Arabic => Some(detect_arabic(text)),
        Group::Devanagari => Some("hi"),
        Group::Bengali => Some("bn"),
        Group::Thai => Some("th"),
        Group::Cjk => Some(detect_cjk(text)),
        Group::Hangul => Some("ko"),
        Group::Unsupported => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_and_latin_profiles() {
        for (text, lang) in [
            ("廣東話係唔係好好聽", "yue"),
            ("银行行长", "zh"),
            ("مرحبا", "ar"),
            ("یہ اردو ہے", "ur"),
            ("سلام چطوری", "fa"),
            ("สวัสดี", "th"),
            ("বাংলা", "bn"),
            ("नमस्ते दुनिया", "hi"),
            ("Привіт", "uk"),
            ("Привет, как дела?", "ru"),
            ("안녕하세요", "ko"),
            ("雨が降っています", "ja"),
            ("Good morning, how are you doing today?", "en"),
            ("Bonjour, les amis sont dans la maison.", "fr"),
            ("Guten Morgen, wie geht es dir?", "de"),
            ("Buenos días, ¿cómo estás hoy?", "es"),
            ("Ciao, come stai oggi?", "it"),
            ("Bom dia, tudo bem com você?", "pt"),
            ("Goedemorgen, hoe gaat het met jou?", "nl"),
            ("Dzień dobry, jak się masz?", "pl"),
            ("Dobrý den, jak se máte?", "cs"),
            ("God morgon, hur mår du idag?", "sv"),
            ("Günaydın, nasılsın bugün?", "tr"),
            ("Selamat pagi, apa kabar hari ini?", "id"),
            ("Xin chào, bạn khỏe không?", "vi"),
            // Short messages
            ("Hello", "en"),
            ("Merci", "fr"),
            ("Danke", "de"),
            ("Gracias", "es"),
            ("Turn on the lights", "en"),
            ("네", "ko"),
            // Close relatives
            ("Este livro é para a minha irmã.", "pt"),
            ("Este libro es para mi hermana.", "es"),
            ("Ми вже давно тебе не бачили.", "uk"),
            // Words from another script
            ("Let's say 안녕 to everyone", "en"),
            ("The word さくら means cherry", "en"),
            ("He said 你好 to me", "en"),
            ("他用iPhone拍照", "zh"),
            ("WhatsApp和Instagram都很好", "zh"),
            ("Galaxy 케이스 있어요?", "ko"),
            ("iPhone 15 発売", "ja"),
        ] {
            assert_eq!(detect(text), Some(lang), "failed on {text:?}");
        }
        for unclear in [
            "",
            "1234",
            "👍",
            "OK",
            "No",
            "Ja",
            "See Art. 5 for details. Next sentence.",
            "https://example.com/foo",
            "Hvordan har du det i dag?",       // Danish
            "Mitä sinulle kuuluu tänään?",     // Finnish
            "Здравей, как си днес?",           // Bulgarian
            "Καλημέρα, τι κάνεις;",            // Greek
        ] {
            assert_eq!(detect(unclear), None, "failed on {unclear:?}");
        }
    }

    #[test]
    fn language_tags() {
        let lang = |tag| Locale::parse(tag).unwrap().unwrap().lang;
        for (tag, want) in [
            ("EN", "en"),
            ("en-GB", "en"),
            ("pt_BR", "pt"),
            ("zh-CN", "zh"),
            ("zh-Hant-TW", "zh"),
            ("cmn-Hans-CN", "zh"),
            ("zh-HK", "yue"),
            ("yue-HK", "yue"),
        ] {
            assert_eq!(lang(tag), want, "{tag}");
        }
        assert_eq!(Locale::parse("Auto"), Ok(None));
        for tag in ["", "english", "fi", "en-", "en-GB!", "e"] {
            assert!(Locale::parse(tag).is_err(), "{tag:?}");
        }

        let american = |tag| Locale::parse(tag).unwrap().unwrap().american;
        assert!(american("en") && american("en-US") && american("en-Latn-US"));
        assert!(!american("en-GB") && !american("en-au") && !american("de-US"));
    }
}
