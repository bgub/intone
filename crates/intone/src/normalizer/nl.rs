//! Dutch (nl) text normalizer.

use super::common::{
    collapse_ws, digits_to_words, euro_dot_space_num_res, format_euro_decimal,
    is_latin_alnum_or_slash, next_char, normalize_superscript_powers, normalize_unicode_minus,
    parse_cents, prev_char, replace_bounded, replace_clock_times, replace_percent,
    replace_standalone_nums, replace_units, strip_dot_space_seps,
};
use super::hard_text::{format_dmy_date, normalize_hard_text_core, HardTextLang};
use regex::Regex;
use std::sync::OnceLock;

const NL_MONTHS: [&str; 13] = [
    "", "januari", "februari", "maart", "april", "mei", "juni", "juli", "augustus", "september",
    "oktober", "november", "december",
];

fn nl_format_date(day: u32, month: u32, year: Option<i128>, prefix: &str) -> String {
    format_dmy_date(day, month, year, prefix, &NL_MONTHS, nl_int_to_words)
}

fn nl_hard_cfg() -> &'static HardTextLang {
    static CFG: OnceLock<HardTextLang> = OnceLock::new();
    CFG.get_or_init(|| HardTextLang {
        dot: "punt",
        version_dot: "punt",
        slash: "slash",
        at: "apenstaartje",
        dash: "streepje",
        underscore: "underscore",
        colon: "dubbele punt",
        plus: "plus",
        number_word: "nummer",
        digits: ["nul", "een", "twee", "drie", "vier", "vijf", "zes", "zeven", "acht", "negen"],
        letters: None,
        date_preps: &["op", "van", "tot", "voor", "sinds"],
        phone_preps: &["bel", "tel", "telefoon", "nummer"],
        int_to_words: nl_int_to_words,
        format_date: nl_format_date,
    })
}

const NL_ONES: [&str; 20] = [
    "nul", "een", "twee", "drie", "vier", "vijf", "zes", "zeven", "acht", "negen",
    "tien", "elf", "twaalf", "dertien", "veertien", "vijftien", "zestien", "zeventien",
    "achttien", "negentien",
];
const NL_TENS: [&str; 10] = [
    "", "tien", "twintig", "dertig", "veertig", "vijftig", "zestig", "zeventig", "tachtig",
    "negentig",
];

fn nl_under_1000(n: i128) -> String {
    if n < 20 {
        return NL_ONES[n as usize].to_string();
    }
    if n < 100 {
        let (q, r) = ((n / 10) as usize, (n % 10) as usize);
        if r == 0 {
            return NL_TENS[q].to_string();
        }
        let conj = if matches!(r, 2 | 3) { "ën" } else { "en" };
        return format!("{}{conj}{}", NL_ONES[r], NL_TENS[q]);
    }
    let (h, rem) = ((n / 100) as usize, n % 100);
    let head = if h == 1 {
        "honderd".to_string()
    } else {
        format!("{}honderd", NL_ONES[h])
    };
    if rem == 0 {
        head
    } else {
        format!("{head}{}", nl_under_1000(rem))
    }
}

pub fn nl_int_to_words(n: i128) -> String {
    if n == i128::MIN {
        return n.to_string();
    }
    if n < 0 {
        return format!("min {}", nl_int_to_words(-n));
    }
    if n < 1000 {
        return nl_under_1000(n);
    }
    if n < 1_000_000 {
        let (q, r) = (n / 1000, n % 1000);
        let head = if q == 1 {
            "duizend".to_string()
        } else {
            format!("{}duizend", nl_under_1000(q))
        };
        return if r == 0 {
            head
        } else {
            format!("{head} {}", nl_under_1000(r))
        };
    }
    for &(div, label) in &[(1_000_000_000i128, "miljard"), (1_000_000, "miljoen")] {
        if n >= div && n < div * 1000 {
            let (q, r) = (n / div, n % div);
            let head = format!("{} {label}", nl_int_to_words(q));
            return if r == 0 {
                head
            } else {
                format!("{head} {}", nl_int_to_words(r))
            };
        }
    }
    digits_to_words(&n.to_string(), &NL_ONES[..10], " ")
}

pub fn nl_decimal_to_words(num_s: &str) -> String {
    format_euro_decimal(num_s, "nul", "min", "komma", &NL_ONES[..10], nl_int_to_words, true)
}

struct NlCurRes {
    re_currency_pre: Regex,
    re_currency_post: Regex,
}

fn nl_cur_res() -> &'static NlCurRes {
    static R: OnceLock<NlCurRes> = OnceLock::new();
    R.get_or_init(|| {
        let ip = r"(?:\d{1,3}(?:[.\u{00A0}\u{202F}]\d{3})+|\d+)";
        NlCurRes {
            re_currency_pre: Regex::new(&format!(r"(€|\$|£)\s*(-?{ip})(?:,(\d{{1,2}}))?")).unwrap(),
            re_currency_post: Regex::new(&format!(r"(-?{ip})(?:,(\d{{1,2}}))?\s*(€|\$|£)")).unwrap(),
        }
    })
}

fn nl_currency(sym: &str, neg: bool, int_raw: &str, frac_opt: Option<&str>) -> String {
    let n: i128 = strip_dot_space_seps(int_raw).parse().unwrap_or(0);
    let pref = if neg { "min " } else { "" };
    let unit = match sym {
        "€" => "euro",
        "$" => "dollar",
        _ => "pond",
    };
    if let Some(fp) = frac_opt {
        let cents = parse_cents(fp);
        if cents > 0 {
            if n == 0 {
                return format!("{pref}{} cent", nl_int_to_words(cents));
            }
            return format!("{pref}{} {unit} {}", nl_int_to_words(n), nl_int_to_words(cents));
        }
    }
    format!("{pref}{} {unit}", nl_int_to_words(n))
}

pub fn normalize_nl(text: &str) -> String {
    let r = euro_dot_space_num_res();
    let cur = nl_cur_res();
    let s = normalize_unicode_minus(text);
    let s = normalize_hard_text_core(&s, nl_hard_cfg());

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = nl_decimal_to_words(base);
        if neg {
            format!("{b} tot de macht min {}", nl_int_to_words(exp))
        } else if exp == 2 {
            format!("{b} kwadraat")
        } else {
            format!("{b} tot de macht {}", nl_int_to_words(exp))
        }
    });
    let s = replace_clock_times(&s, true, |hh, mm| {
        if mm == 0 {
            format!("{} uur", nl_int_to_words(hh))
        } else {
            format!("{} uur {}", nl_int_to_words(hh), nl_int_to_words(mm))
        }
    });
    let s = replace_bounded(
        &cur.re_currency_pre,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(is_latin_alnum_or_slash)
                && !next_char(src, end).is_some_and(|c| c.is_alphanumeric())
        },
        |c| {
            let raw = &c[2];
            nl_currency(
                &c[1],
                raw.starts_with('-'),
                raw.trim_start_matches('-'),
                c.get(3).map(|m| m.as_str()),
            )
        },
    );
    let s = replace_bounded(
        &cur.re_currency_post,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(is_latin_alnum_or_slash)
                && !next_char(src, end).is_some_and(|c| c.is_alphabetic())
        },
        |c| {
            let raw = &c[1];
            nl_currency(
                &c[3],
                raw.starts_with('-'),
                raw.trim_start_matches('-'),
                c.get(2).map(|m| m.as_str()),
            )
        },
    );
    let s = replace_percent(&s, &r.re_pct, nl_decimal_to_words, " ", "procent");
    let s = replace_units(&s, &r.re_unit, true, nl_decimal_to_words, " ", |u| match u {
        "km/h" => "kilometer per uur",
        "°C" | "℃" => "graden Celsius",
        "°F" => "graden Fahrenheit",
        "°" => "graden",
        "m²" => "vierkante meter",
        "m³" => "kubieke meter",
        "km" => "kilometer",
        "kg" => "kilogram",
        "mg" => "milligram",
        "ml" => "milliliter",
        "cm" => "centimeter",
        "mm" => "millimeter",
        "GB" => "gigabyte",
        "MB" => "megabyte",
        other => other,
    });
    let s = replace_standalone_nums(&s, &r.re_num, true, nl_decimal_to_words);
    collapse_ws(&s)
}
