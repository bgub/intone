//! Shared boundary helpers, number/decimal formatters, compiled numeric regexes,
//! and composable normalization passes shared across the 25 language normalizers.

use regex::{Captures, Regex};
use std::sync::OnceLock;

// ============================================================================
// Boundary & string helpers
// ============================================================================

#[inline]
pub(crate) fn has_ascii_digit(s: &str) -> bool {
    s.bytes().any(|b| b.is_ascii_digit())
}

pub(crate) fn replace_bounded<F, B>(re: &Regex, text: &str, check: B, mut repl: F) -> String
where
    B: Fn(&str, usize, usize) -> bool,
    F: FnMut(&Captures) -> String,
{
    let Some(first_m) = re.find(text) else {
        return text.to_string();
    };
    let mut out: Option<String> = None;
    let mut last = 0usize;
    let mut next_match = Some(first_m);
    while let Some(m) = next_match {
        let search_from = if check(text, m.start(), m.end()) {
            let caps = re.captures_at(text, m.start()).unwrap();
            let buf = out.get_or_insert_with(|| String::with_capacity(text.len()));
            buf.push_str(&text[last..m.start()]);
            buf.push_str(&repl(&caps));
            last = m.end();
            if m.end() > m.start() {
                m.end()
            } else if m.end() < text.len() {
                m.end() + text[m.end()..].chars().next().unwrap().len_utf8()
            } else {
                break;
            }
        } else if m.start() < text.len() {
            m.start() + text[m.start()..].chars().next().unwrap().len_utf8()
        } else {
            break;
        };
        next_match = if search_from <= text.len() {
            re.find_at(text, search_from)
        } else {
            None
        };
    }
    match out {
        Some(mut buf) => {
            buf.push_str(&text[last..]);
            buf
        }
        None => text.to_string(),
    }
}

/// Put back the final period when a rule consumed it as part of an abbreviation: the dot in
/// "Acme Inc." also ends the sentence, but expanding to "Incorporated" drops it.
pub(crate) fn restore_final_period(input: &str, mut out: String) -> String {
    const QUOTES: [char; 7] = ['"', '\'', '”', '’', '“', '»', '«'];
    let body = input.trim_end().trim_end_matches(QUOTES);
    if !body.ends_with('.') || body.ends_with("..") {
        return out;
    }
    let end = out.trim_end().trim_end_matches(QUOTES).len();
    if out[..end].chars().next_back().is_some_and(is_word_char) {
        out.insert(end, '.');
    }
    out
}

/// Letters, digits, and the combining marks that end many Indic, Thai, and Arabic words.
fn is_word_char(c: char) -> bool {
    use unicode_general_category::{get_general_category, GeneralCategory::*};
    c.is_alphanumeric()
        || matches!(
            get_general_category(c),
            NonspacingMark | SpacingMark | EnclosingMark
        )
}

pub(crate) fn prev_char(s: &str, idx: usize) -> Option<char> {
    s[..idx].chars().next_back()
}

pub(crate) fn next_char(s: &str, idx: usize) -> Option<char> {
    s[idx..].chars().next()
}

/// True only when `s[end..]` begins with `.` followed immediately by an ASCII alphanumeric
/// (i.e. another version/number segment), NOT a sentence-ending period.
pub(crate) fn next_is_dot_alnum(s: &str, end: usize) -> bool {
    let rest = &s[end..];
    rest.starts_with('.')
        && rest
            .as_bytes()
            .get(1)
            .is_some_and(u8::is_ascii_alphanumeric)
}

pub(crate) fn is_ascii_alnum_or_slash(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '/'
}

pub(crate) fn is_latin_alnum_or_slash(c: char) -> bool {
    c.is_alphanumeric() || c == '/'
}

pub(crate) fn is_fr_alnum_or_slash(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '/' || ('\u{00C0}'..='\u{00FF}').contains(&c)
}

pub(crate) fn is_fr_alnum_dot_comma(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '.' || c == ',' || ('\u{00C0}'..='\u{00FF}').contains(&c)
}

pub(crate) fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut first = true;
    for part in s.split_whitespace() {
        if !first {
            out.push(' ');
        }
        out.push_str(part);
        first = false;
    }
    out
}

pub(crate) fn spell_out(w: &str) -> String {
    let mut s = String::with_capacity(w.len() * 2);
    for (i, c) in w.chars().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        s.push(c);
    }
    s
}

/// Normalize Unicode minus (`−`, U+2212) to ASCII `-` so numeric rules
/// handle `−12 °C` and `−3 °C` identically to `-12 °C`.
pub(crate) fn normalize_unicode_minus(text: &str) -> String {
    if !text.contains('\u{2212}') {
        return text.to_string();
    }
    text.replace('\u{2212}', "-")
}

/// Normalize Unicode minus plus Arabic decimal (`٫`), thousands (`٬`), and percent (`٪`) signs.
pub(crate) fn normalize_arabic_seps(text: &str) -> String {
    normalize_unicode_minus(text)
        .replace('\u{066B}', ".")
        .replace('\u{066C}', ",")
        .replace('\u{066A}', "%")
}

pub(crate) fn strip_space_seps(s: &str) -> String {
    s.chars()
        .filter(|&c| !matches!(c, ' ' | '\u{00A0}' | '\u{202F}'))
        .collect()
}

pub(crate) fn strip_dot_space_seps(s: &str) -> String {
    s.chars()
        .filter(|&c| !matches!(c, '.' | ' ' | '\u{00A0}' | '\u{202F}'))
        .collect()
}

/// Parse 1- or 2-digit fractional currency cents (`"5"` -> `50`, `"05"` -> `5`, `"50"` -> `50`).
pub(crate) fn parse_cents(fp: &str) -> i128 {
    let v = fp.parse::<i128>().unwrap_or(0);
    if fp.len() == 1 { v * 10 } else { v }
}

/// Spell ASCII digits in `s` using `digits[0..10]`, joined by `sep`.
pub(crate) fn digits_to_words(s: &str, digits: &[&str], sep: &str) -> String {
    let mut out = String::new();
    let mut first = true;
    for b in s.bytes().filter(u8::is_ascii_digit) {
        if !first {
            out.push_str(sep);
        }
        out.push_str(digits[(b - b'0') as usize]);
        first = false;
    }
    out
}

/// Split a European-formatted number into `(is_negative, clean_int_digits, optional_frac_digits)`.
/// Recognizes `,` as decimal separator and 3-digit `.` groups (`1.250`, `1.250.000`) as thousands
/// unless leading `0` (e.g. `0.250` stays decimal).
pub(crate) fn split_euro_num(raw: &str) -> (bool, String, Option<String>) {
    let neg = raw.starts_with('-');
    let body = raw.trim_start_matches(['+', '-']);
    if let Some((ip, fp)) = body.split_once(',') {
        return (neg, strip_dot_space_seps(ip), Some(fp.to_string()));
    }
    if let Some((ip, fp)) = body.split_once('.') {
        let is_thousands = fp.len() == 3
            && fp.bytes().all(|b| b.is_ascii_digit())
            && !ip.is_empty()
            && ip.len() <= 3
            && ip != "0";
        if is_thousands || body.matches('.').count() >= 2 {
            return (neg, strip_dot_space_seps(body), None);
        }
        return (neg, strip_dot_space_seps(ip), Some(fp.to_string()));
    }
    (neg, strip_dot_space_seps(body), None)
}

// ============================================================================
// Shared cardinal & decimal formatters
// ============================================================================

/// Format a dot-decimal number (commas stripped as thousands separators).
/// `minus_prefix` should include any trailing space (e.g. `"ऋण "` or `"ลบ"`).
/// `decimal_joiner` should include any surrounding spaces (e.g. `" दशमलव "` or `"จุด"`).
pub(crate) fn format_dot_decimal(
    raw: &str,
    minus_prefix: &str,
    decimal_joiner: &str,
    digits: &[&str],
    digit_sep: &str,
    int_fn: fn(i128) -> String,
    short_frac_as_int: bool,
) -> String {
    let clean = raw.replace(',', "");
    let neg = clean.starts_with('-');
    let body = clean.trim_start_matches(['+', '-']);
    let val = if let Some((ip, fp)) = body.split_once('.') {
        let head = int_fn(ip.parse().unwrap_or(0));
        let tail = if short_frac_as_int && fp.len() <= 2 && !fp.starts_with('0') {
            int_fn(fp.parse().unwrap_or(0))
        } else {
            digits_to_words(fp, digits, digit_sep)
        };
        format!("{head}{decimal_joiner}{tail}")
    } else {
        int_fn(body.parse().unwrap_or(0))
    };
    if neg {
        format!("{minus_prefix}{val}")
    } else {
        val
    }
}

/// Format a European-formatted number (`,` decimal, `.`/space thousands via [`split_euro_num`]).
pub(crate) fn format_euro_decimal(
    num_s: &str,
    zero: &str,
    minus: &str,
    decimal_word: &str,
    digits: &[&str],
    int_fn: fn(i128) -> String,
    short_frac_as_int: bool,
) -> String {
    let (neg, ip, fp_opt) = split_euro_num(num_s);
    let head = if ip.is_empty() {
        zero.to_string()
    } else {
        int_fn(ip.parse().unwrap_or(0))
    };
    let val = if let Some(fp) = fp_opt {
        let tail = if short_frac_as_int && fp.len() <= 2 && !fp.starts_with('0') {
            int_fn(fp.parse().unwrap_or(0))
        } else {
            digits_to_words(&fp, digits, " ")
        };
        format!("{head} {decimal_word} {tail}")
    } else {
        head
    };
    if neg {
        format!("{minus} {val}")
    } else {
        val
    }
}

/// Shared South Asian (Hindi, Bengali, Urdu) cardinal formatter using a 0–99 table
/// and descending Indian scale pairs `(divisor, label)`.
pub(crate) fn south_asian_int_to_words(
    n: i128,
    minus: &str,
    table_0_99: &[&str; 100],
    scales: &[(i128, &str)],
) -> String {
    if n == i128::MIN {
        return n.to_string();
    }
    if n < 0 {
        return format!(
            "{minus} {}",
            south_asian_int_to_words(-n, minus, table_0_99, scales)
        );
    }
    if n < 100 {
        return table_0_99[n as usize].to_string();
    }
    if n >= 100_000_000_000 {
        return digits_to_words(&n.to_string(), &table_0_99[..10], " ");
    }
    let mut parts: Vec<String> = Vec::new();
    let mut rem = n;
    for &(div, label) in scales {
        if rem >= div {
            let q = rem / div;
            rem %= div;
            parts.push(format!(
                "{} {label}",
                south_asian_int_to_words(q, minus, table_0_99, scales)
            ));
        }
    }
    if rem > 0 {
        parts.push(table_0_99[rem as usize].to_string());
    }
    parts.join(" ")
}

// ============================================================================
// East Slavic (Russian & Ukrainian) shared cardinal / plural / decimal helpers
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SlavicGender {
    Masc,
    Fem,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SlavicCase {
    Gen,
    Dat,
    Ins,
}

/// Declarative oblique-case cardinal table for Slavic languages (`ru`, `uk`, `pl`),
/// covering `0..=999_999_999` cleanly with zero duplicated recursion.
pub(crate) struct SlavicCaseTable {
    pub ones: [&'static str; 20],
    pub tens: [&'static str; 10],
    pub hundreds: [&'static str; 10],
    pub thousand: (&'static str, &'static str), // (1, 2+)
    pub million: (&'static str, &'static str),  // (1, 2+)
}

impl SlavicCaseTable {
    fn under_1000(&self, n: i128) -> String {
        let mut parts: Vec<&str> = Vec::new();
        let h = (n / 100) as usize;
        let rem = n % 100;
        if h > 0 {
            parts.push(self.hundreds[h]);
        }
        if rem > 0 || parts.is_empty() {
            if rem < 20 {
                parts.push(self.ones[rem as usize]);
            } else {
                parts.push(self.tens[(rem / 10) as usize]);
                let u = (rem % 10) as usize;
                if u > 0 {
                    parts.push(self.ones[u]);
                }
            }
        }
        parts.join(" ")
    }

    pub(crate) fn decline_int(&self, n: i128, fallback: fn(i128) -> String) -> String {
        if !(0..1_000_000_000).contains(&n) {
            return fallback(n);
        }
        if n < 1000 {
            return self.under_1000(n);
        }
        let mut parts: Vec<String> = Vec::new();
        let mut rem = n;
        for (div, (sg, pl)) in [(1_000_000i128, self.million), (1_000, self.thousand)] {
            if rem >= div {
                let q = rem / div;
                rem %= div;
                if q == 1 {
                    parts.push(sg.to_string());
                } else {
                    parts.push(format!("{} {pl}", self.under_1000(q)));
                }
            }
        }
        if rem > 0 {
            parts.push(self.under_1000(rem));
        }
        parts.join(" ")
    }
}

/// Bundle of Genitive, Dative, and Instrumental cardinal tables for a Slavic language.
pub(crate) struct SlavicDeclension {
    pub gen: SlavicCaseTable,
    pub dat: SlavicCaseTable,
    pub ins: SlavicCaseTable,
}

impl SlavicDeclension {
    pub(crate) fn decline_int(
        &self,
        n: i128,
        case: SlavicCase,
        fallback: fn(i128) -> String,
    ) -> String {
        match case {
            SlavicCase::Gen => self.gen.decline_int(n, fallback),
            SlavicCase::Dat => self.dat.decline_int(n, fallback),
            SlavicCase::Ins => self.ins.decline_int(n, fallback),
        }
    }
}

/// Format a Slavic ordinal date (`15 апреля 2026` -> `пятнадцатого апреля ...`) using a
/// 1-indexed `days_gen` table (`days_gen[1..=31]`) and `months` table (`months[1..=12]`).
pub(crate) fn format_slavic_ordinal_date(
    day: u32,
    month: u32,
    year: Option<i128>,
    days_gen: &[&str; 32],
    months: &[&str; 13],
    int_to_words: fn(i128) -> String,
) -> String {
    let dw = days_gen
        .get(day as usize)
        .filter(|s| !s.is_empty())
        .map(|s| (*s).to_string())
        .unwrap_or_else(|| int_to_words(day as i128));
    let mname = months.get(month as usize).copied().unwrap_or("");
    match year {
        Some(y) => format!("{dw} {mname} {}", int_to_words(y)),
        None => format!("{dw} {mname}"),
    }
}

/// Expand written-out Slavic `DD <genitive-month>` dates (`15 апреля` -> `пятнадцатого апреля`).
pub(crate) fn replace_slavic_day_month(
    text: &str,
    re_day_month: &Regex,
    days_gen: &[&str; 32],
) -> String {
    re_day_month
        .replace_all(text, |c: &Captures| {
            let d: usize = c[1].parse().unwrap_or(0);
            format!("{} {}", days_gen.get(d).copied().unwrap_or(&c[1]), &c[2])
        })
        .into_owned()
}

/// Decline bare integer after an unambiguous Slavic preposition (`из 5` -> `из пяти`,
/// `без 2` -> `без двух`, `do 20` -> `do dwudziestu`), skipping decimals/times/ratios.
pub(crate) fn replace_prep_declined_nums(
    text: &str,
    re_prep_num: &Regex,
    case_for_prep: impl Fn(&str) -> Option<SlavicCase>,
    decline: impl Fn(i128, SlavicCase) -> String,
) -> String {
    replace_bounded(
        re_prep_num,
        text,
        |src, start, end| {
            !prev_char(src, start).is_some_and(char::is_alphabetic)
                && !next_char(src, end).is_some_and(|c| {
                    c.is_alphanumeric()
                        || matches!(c, ':' | '/' | '%')
                        || (matches!(c, ',' | '.')
                            && src[end + c.len_utf8()..]
                                .chars()
                                .next()
                                .is_some_and(|nc| nc.is_ascii_digit()))
                })
        },
        |c| {
            let prep = &c[1];
            let Some(case) = case_for_prep(&prep.to_lowercase()) else {
                return c[0].to_string();
            };
            let n: i128 = c[2].parse().unwrap_or(0);
            format!("{prep} {}", decline(n, case))
        },
    )
}

pub(crate) fn east_slavic_plural<'a>(n: i128, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let a = n.unsigned_abs() % 100;
    if (11..=14).contains(&a) {
        return many;
    }
    match a % 10 {
        1 => one,
        2..=4 => few,
        _ => many,
    }
}

pub(crate) struct EastSlavicNumbers {
    pub ones_m: [&'static str; 20],
    pub fem_one: &'static str,
    pub fem_two: &'static str,
    pub tens: [&'static str; 10],
    pub hundreds: [&'static str; 10],
    pub minus: &'static str,
    pub scales: [(i128, SlavicGender, &'static str, &'static str, &'static str); 3],
    pub whole_sg: &'static str,
    pub whole_pl: &'static str,
    pub tenth: (&'static str, &'static str),
    pub hundredth: (&'static str, &'static str),
    pub thousandth: (&'static str, &'static str),
    pub comma_word: &'static str,
}

impl EastSlavicNumbers {
    pub fn under_1000(&self, n: i128, gender: SlavicGender) -> String {
        let mut parts: Vec<&str> = Vec::new();
        let h = (n / 100) as usize;
        let rem = n % 100;
        if h > 0 {
            parts.push(self.hundreds[h]);
        }
        let one_word = |u: i128| match (u, gender) {
            (1, SlavicGender::Fem) => self.fem_one,
            (2, SlavicGender::Fem) => self.fem_two,
            _ => self.ones_m[u as usize],
        };
        if rem > 0 || parts.is_empty() {
            if rem < 20 {
                parts.push(one_word(rem));
            } else {
                parts.push(self.tens[(rem / 10) as usize]);
                let u = rem % 10;
                if u > 0 {
                    parts.push(one_word(u));
                }
            }
        }
        parts.join(" ")
    }

    pub fn int_gender(&self, n: i128, gender: SlavicGender) -> String {
        if n == i128::MIN {
            return n.to_string();
        }
        if n < 0 {
            return format!("{} {}", self.minus, self.int_gender(-n, gender));
        }
        if n == 0 {
            return self.ones_m[0].to_string();
        }
        if n >= 1_000_000_000_000 {
            return digits_to_words(&n.to_string(), &self.ones_m[..10], " ");
        }
        let mut parts: Vec<String> = Vec::new();
        let mut rem = n;
        for &(div, g, one, few, many) in &self.scales {
            if rem >= div {
                let q = rem / div;
                rem %= div;
                parts.push(format!(
                    "{} {}",
                    self.under_1000(q, g),
                    east_slavic_plural(q, one, few, many)
                ));
            }
        }
        if rem > 0 {
            parts.push(self.under_1000(rem, gender));
        }
        parts.join(" ")
    }

    pub fn decimal(&self, num_s: &str) -> String {
        let (neg, ip, fp_opt) = split_euro_num(num_s);
        let n_int: i128 = ip.parse().unwrap_or(0);
        let val = if let Some(fp) = fp_opt {
            let int_w = self.int_gender(n_int, SlavicGender::Fem);
            let cel = east_slavic_plural(n_int, self.whole_sg, self.whole_pl, self.whole_pl);
            let fp_clean = fp.trim_end_matches('0');
            let fp_use = if fp_clean.is_empty() {
                fp.as_str()
            } else {
                fp_clean
            };
            if fp_use.len() <= 3 {
                let fval: i128 = fp_use.parse().unwrap_or(0);
                let fw = self.int_gender(fval, SlavicGender::Fem);
                let (d_sg, d_pl) = match fp_use.len() {
                    1 => self.tenth,
                    2 => self.hundredth,
                    _ => self.thousandth,
                };
                let denom = east_slavic_plural(fval, d_sg, d_pl, d_pl);
                format!("{int_w} {cel} {fw} {denom}")
            } else {
                format!(
                    "{} {} {}",
                    self.int_gender(n_int, SlavicGender::Masc),
                    self.comma_word,
                    digits_to_words(&fp, &self.ones_m[..10], " ")
                )
            }
        } else {
            self.int_gender(n_int, SlavicGender::Masc)
        };
        if neg {
            format!("{} {val}", self.minus)
        } else {
            val
        }
    }
}

// ============================================================================
// Shared compiled numeric regex pools & composable passes
// ============================================================================

pub(crate) struct BasicNumRes {
    pub re_temp: Regex,
    pub re_pct: Regex,
    pub re_unit: Regex,
    pub re_num: Regex,
}

fn build_basic_num_res(num: &str, units: &str) -> BasicNumRes {
    BasicNumRes {
        re_temp: Regex::new(&format!(r"({num})\s*(°C|℃|°F|℉)")).unwrap(),
        re_pct: Regex::new(&format!(r"({num})\s*%")).unwrap(),
        re_unit: Regex::new(&format!(r"({num})\s*({units})")).unwrap(),
        re_num: Regex::new(&format!(r"({num})")).unwrap(),
    }
}

const BASIC_METRIC_UNITS: &str = r"km/h|m²|m³|km|kg|mg|ml|cm|mm";
const EURO_METRIC_UNITS: &str = r"km/h|°C|℃|°F|°|m²|m³|km|kg|mg|ml|cm|mm|GB|MB";

/// Western comma grouping (`1,234.56`), used by `ar`, `fa`, `th`, `ja`, `ko`.
pub(crate) fn western_num_res() -> &'static BasicNumRes {
    static R: OnceLock<BasicNumRes> = OnceLock::new();
    R.get_or_init(|| build_basic_num_res(r"-?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?", BASIC_METRIC_UNITS))
}

/// Indian/Western comma grouping (`1,23,456.78` or `123,456.78`), used by `hi`, `bn`, `ur`.
pub(crate) fn indian_num_res() -> &'static BasicNumRes {
    static R: OnceLock<BasicNumRes> = OnceLock::new();
    R.get_or_init(|| {
        build_basic_num_res(
            r"-?(?:\d{1,3}(?:,\d{2,3})+|\d+)(?:\.\d+)?",
            BASIC_METRIC_UNITS,
        )
    })
}

/// European dot-grouped (`1.234,56`), used by `tr`, `id`, `vi`.
pub(crate) fn euro_dot_num_res() -> &'static BasicNumRes {
    static R: OnceLock<BasicNumRes> = OnceLock::new();
    R.get_or_init(|| build_basic_num_res(r"-?(?:\d{1,3}(?:\.\d{3})+|\d+)(?:[,.]\d+)?", EURO_METRIC_UNITS))
}

/// European space-grouped (`1 234,56`), used by `sv`, `pl`, `uk`, `ru`.
pub(crate) fn euro_space_num_res() -> &'static BasicNumRes {
    static R: OnceLock<BasicNumRes> = OnceLock::new();
    R.get_or_init(|| {
        build_basic_num_res(
            r"-?(?:\d{1,3}(?:[\u{00A0}\u{202F} ]\d{3})+|\d+)(?:[,.]\d+)?",
            EURO_METRIC_UNITS,
        )
    })
}

/// European dot-or-space grouped (`1.234,56` or `1 234,56`), used by `nl`.
pub(crate) fn euro_dot_space_num_res() -> &'static BasicNumRes {
    static R: OnceLock<BasicNumRes> = OnceLock::new();
    R.get_or_init(|| {
        build_basic_num_res(
            r"-?(?:\d{1,3}(?:[.\u{00A0}\u{202F}]\d{3})+|\d+)(?:[,.]\d+)?",
            EURO_METRIC_UNITS,
        )
    })
}

/// Expand valid 24-hour clock times (`HH:MM`, `0..=23` and `0..=59`).
/// When `unicode_alnum` is true, guards against adjacent Unicode letters/digits (Latin/Cyrillic);
/// otherwise guards only against ASCII letters/digits so CJK/Indic/Arabic text works without spaces.
pub(crate) fn replace_clock_times<F>(text: &str, unicode_alnum: bool, mut fmt: F) -> String
where
    F: FnMut(i128, i128) -> String,
{
    static RE_TIME: OnceLock<Regex> = OnceLock::new();
    let re = RE_TIME.get_or_init(|| Regex::new(r"(\d{1,2}):(\d{2})").unwrap());
    let is_adj = |c: char| {
        if unicode_alnum {
            c.is_alphanumeric() || c == ':'
        } else {
            c.is_ascii_alphanumeric() || c == ':'
        }
    };
    replace_bounded(
        re,
        text,
        |src, start, end| {
            !prev_char(src, start).is_some_and(is_adj) && !next_char(src, end).is_some_and(is_adj)
        },
        |c| {
            let hh: i128 = c[1].parse().unwrap_or(99);
            let mm: i128 = c[2].parse().unwrap_or(99);
            if (0..=23).contains(&hh) && (0..=59).contains(&mm) {
                fmt(hh, mm)
            } else {
                c[0].to_string()
            }
        },
    )
}

pub(crate) fn replace_temp(
    text: &str,
    re_temp: &Regex,
    dec_fn: fn(&str) -> String,
    sep: &str,
    c_word: &str,
    f_word: &str,
) -> String {
    re_temp
        .replace_all(text, |c: &Captures| {
            let u = match &c[2] {
                "°C" | "℃" => c_word,
                _ => f_word,
            };
            format!("{}{sep}{u}", dec_fn(&c[1]))
        })
        .into_owned()
}

pub(crate) fn replace_percent(
    text: &str,
    re_pct: &Regex,
    dec_fn: fn(&str) -> String,
    sep: &str,
    pct_word: &str,
) -> String {
    if !text.contains('%') || !has_ascii_digit(text) {
        return text.to_string();
    }
    re_pct
        .replace_all(text, |c: &Captures| format!("{}{sep}{pct_word}", dec_fn(&c[1])))
        .into_owned()
}

pub(crate) fn replace_prefix_currency<F>(
    text: &str,
    re_cur: &Regex,
    latin_boundary: bool,
    dec_fn: fn(&str) -> String,
    sep: &str,
    mut map_sym: F,
) -> String
where
    F: for<'a> FnMut(&'a str) -> &'a str,
{
    if !has_ascii_digit(text) {
        return text.to_string();
    }
    replace_bounded(
        re_cur,
        text,
        |src, start, end| {
            if latin_boundary {
                !prev_char(src, start).is_some_and(is_latin_alnum_or_slash)
                    && !next_char(src, end).is_some_and(|c| c.is_alphanumeric())
            } else {
                !prev_char(src, start).is_some_and(|c| c.is_ascii_alphanumeric())
                    && !next_char(src, end).is_some_and(|c| c.is_ascii_alphanumeric())
            }
        },
        |c| format!("{}{sep}{}", dec_fn(&c[2]), map_sym(&c[1])),
    )
}

pub(crate) fn replace_units<F>(
    text: &str,
    re_unit: &Regex,
    latin_boundary: bool,
    dec_fn: fn(&str) -> String,
    sep: &str,
    mut map_unit: F,
) -> String
where
    F: for<'a> FnMut(&'a str) -> &'a str,
{
    if !has_ascii_digit(text) {
        return text.to_string();
    }
    replace_bounded(
        re_unit,
        text,
        |src, start, end| {
            if latin_boundary {
                !prev_char(src, start).is_some_and(is_latin_alnum_or_slash)
                    && !next_char(src, end).is_some_and(|c| c.is_alphabetic())
            } else {
                !prev_char(src, start).is_some_and(|c| c.is_ascii_alphanumeric() || c == '.')
                    && !next_char(src, end).is_some_and(|c| c.is_ascii_alphanumeric())
            }
        },
        |c| format!("{}{sep}{}", dec_fn(&c[1]), map_unit(&c[2])),
    )
}

pub(crate) fn replace_standalone_nums(
    text: &str,
    re_num: &Regex,
    unicode_alnum: bool,
    dec_fn: fn(&str) -> String,
) -> String {
    if !has_ascii_digit(text) {
        return text.to_string();
    }
    let is_adj = |c: char| {
        if unicode_alnum {
            is_latin_alnum_or_slash(c)
        } else {
            is_ascii_alnum_or_slash(c)
        }
    };
    replace_bounded(
        re_num,
        text,
        |src, start, end| {
            !prev_char(src, start).is_some_and(is_adj) && !next_char(src, end).is_some_and(is_adj)
        },
        |c| dec_fn(&c[1]),
    )
}

// ============================================================================
// Unicode superscript powers
// ============================================================================

/// Decode a Unicode superscript integer such as `⁻¹²`, `⁶`, `⁺³`, `²`.
/// Returns `(is_negative, abs_value)`.
pub(crate) fn decode_superscript_int(sup: &str) -> Option<(bool, i128)> {
    let mut chars = sup.chars().peekable();
    let neg = match chars.peek().copied() {
        Some('\u{207B}') => {
            chars.next();
            true
        }
        Some('\u{207A}') => {
            chars.next();
            false
        }
        _ => false,
    };
    let mut val: i128 = 0;
    let mut saw_digit = false;
    for ch in chars {
        let d: i128 = match ch {
            '\u{2070}' => 0,
            '\u{00B9}' => 1,
            '\u{00B2}' => 2,
            '\u{00B3}' => 3,
            '\u{2074}' => 4,
            '\u{2075}' => 5,
            '\u{2076}' => 6,
            '\u{2077}' => 7,
            '\u{2078}' => 8,
            '\u{2079}' => 9,
            _ => return None,
        };
        saw_digit = true;
        val = val.checked_mul(10)?.checked_add(d)?;
    }
    saw_digit.then_some((neg, val))
}

/// Expand numeric Unicode superscript powers (`10⁻¹²`, `10⁶`, `2³`, `10⁻³`) using a
/// language-specific formatter `fmt_pow(base_str, is_neg, abs_exp)`.
pub(crate) fn normalize_superscript_powers<F>(text: &str, mut fmt_pow: F) -> String
where
    F: FnMut(&str, bool, i128) -> String,
{
    if text.is_ascii()
        || !text.chars().any(|c| {
            matches!(
                c,
                '\u{2070}' | '\u{00B9}' | '\u{00B2}' | '\u{00B3}' | '\u{2074}'..='\u{207B}'
            )
        })
    {
        return text.to_string();
    }
    static RE_SUP: OnceLock<Regex> = OnceLock::new();
    let re = RE_SUP.get_or_init(|| {
        Regex::new(
            r"(-?\d+(?:[.,]\d+)?)([\u{207A}\u{207B}]?[\u{2070}\u{00B9}\u{00B2}\u{00B3}\u{2074}-\u{2079}]+)",
        )
        .unwrap()
    });
    replace_bounded(
        re,
        text,
        |src, start, _end| {
            !prev_char(src, start).is_some_and(|c| c.is_ascii_alphanumeric() || c == '.')
        },
        |c| {
            if let Some((neg, exp)) = decode_superscript_int(&c[2]) {
                fmt_pow(&c[1], neg, exp)
            } else {
                c[0].to_string()
            }
        },
    )
}
