//! Turkish (tr) text normalizer.
//! Handles Turkish prefix percentages (`%50` -> `yüzde elli`) as well as postfix `50%`,
//! TL/₺ currencies, times, temperatures, units, and superscript powers.

use super::common::{
    collapse_ws, digits_to_words, euro_dot_num_res, format_euro_decimal, is_latin_alnum_or_slash,
    next_char, normalize_superscript_powers, normalize_unicode_minus, parse_cents, prev_char,
    replace_bounded, replace_clock_times, replace_standalone_nums, replace_units,
    strip_dot_space_seps,
};
use super::hard_text::{format_dmy_date, normalize_hard_text_core, HardTextLang};
use regex::{Captures, Regex};
use std::sync::OnceLock;

const TR_MONTHS: [&str; 13] = [
    "", "Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül",
    "Ekim", "Kasım", "Aralık",
];

fn tr_format_date(day: u32, month: u32, year: Option<i128>, prefix: &str) -> String {
    format_dmy_date(day, month, year, prefix, &TR_MONTHS, tr_int_to_words)
}

fn tr_hard_cfg() -> &'static HardTextLang {
    static CFG: OnceLock<HardTextLang> = OnceLock::new();
    CFG.get_or_init(|| HardTextLang {
        dot: "nokta",
        version_dot: "nokta",
        slash: "bölü",
        at: "et",
        dash: "tire",
        underscore: "alt çizgi",
        colon: "iki nokta",
        plus: "artı",
        number_word: "numara",
        digits: TR_ONES,
        letters: None,
        date_preps: &["tarih", "tarihinde", "itibarıyla"],
        phone_preps: &["ara", "tel", "telefon", "numara"],
        int_to_words: tr_int_to_words,
        format_date: tr_format_date,
    })
}

const TR_ONES: [&str; 10] = [
    "sıfır", "bir", "iki", "üç", "dört", "beş", "altı", "yedi", "sekiz", "dokuz",
];
const TR_TENS: [&str; 10] = [
    "", "on", "yirmi", "otuz", "kırk", "elli", "altmış", "yetmiş", "seksen", "doksan",
];

fn tr_under_1000(n: i128) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let h = (n / 100) as usize;
    let t = ((n % 100) / 10) as usize;
    let u = (n % 10) as usize;
    if h > 0 {
        if h > 1 {
            parts.push(TR_ONES[h]);
        }
        parts.push("yüz");
    }
    if t > 0 {
        parts.push(TR_TENS[t]);
    }
    if u > 0 || parts.is_empty() {
        parts.push(TR_ONES[u]);
    }
    parts.join(" ")
}

pub fn tr_int_to_words(n: i128) -> String {
    if n == i128::MIN {
        return n.to_string();
    }
    if n < 0 {
        return format!("eksi {}", tr_int_to_words(-n));
    }
    if n == 0 {
        return "sıfır".to_string();
    }
    if n >= 1_000_000_000_000 {
        return digits_to_words(&n.to_string(), &TR_ONES, " ");
    }
    let scales: &[(i128, &str, bool)] = &[
        (1_000_000_000, "milyar", true),
        (1_000_000, "milyon", true),
        (1_000, "bin", false),
    ];
    let mut parts: Vec<String> = Vec::new();
    let mut rem = n;
    for &(div, label, keep_one) in scales {
        if rem >= div {
            let q = rem / div;
            rem %= div;
            if q == 1 && !keep_one {
                parts.push(label.to_string());
            } else {
                parts.push(format!("{} {label}", tr_under_1000(q)));
            }
        }
    }
    if rem > 0 {
        parts.push(tr_under_1000(rem));
    }
    parts.join(" ")
}

pub fn tr_decimal_to_words(num_s: &str) -> String {
    format_euro_decimal(num_s, "sıfır", "eksi", "virgül", &TR_ONES, tr_int_to_words, true)
}

struct TrExtraRes {
    re_pct_pre: Regex,
    re_currency_post: Regex,
    re_currency_pre: Regex,
}

fn tr_extra_res() -> &'static TrExtraRes {
    static R: OnceLock<TrExtraRes> = OnceLock::new();
    R.get_or_init(|| {
        let ip = r"(?:\d{1,3}(?:\.\d{3})+|\d+)";
        TrExtraRes {
            re_pct_pre: Regex::new(&format!(r"%\s*(-?{ip}(?:[,.]\d+)?)")).unwrap(),
            re_currency_post: Regex::new(&format!(r"(-?{ip})(?:,(\d{{1,2}}))?\s*(₺|TL|€|\$|£)"))
                .unwrap(),
            re_currency_pre: Regex::new(&format!(r"(₺|\$|€|£)\s*(-?{ip})(?:[,.](\d{{1,2}}))?"))
                .unwrap(),
        }
    })
}

fn tr_currency(sym: &str, neg: bool, int_raw: &str, frac_opt: Option<&str>) -> String {
    let n: i128 = strip_dot_space_seps(int_raw).parse().unwrap_or(0);
    let pref = if neg { "eksi " } else { "" };
    let (u, sub) = match sym {
        "₺" | "TL" => ("lira", "kuruş"),
        "$" => ("dolar", "sent"),
        "€" => ("avro", "sent"),
        _ => ("sterlin", "peni"),
    };
    if let Some(fp) = frac_opt {
        let cents = parse_cents(fp);
        if cents > 0 {
            if n == 0 {
                return format!("{pref}{} {sub}", tr_int_to_words(cents));
            }
            return format!(
                "{pref}{} {u} {} {sub}",
                tr_int_to_words(n),
                tr_int_to_words(cents)
            );
        }
    }
    format!("{pref}{} {u}", tr_int_to_words(n))
}

pub fn normalize_tr(text: &str) -> String {
    let r = euro_dot_num_res();
    let ex = tr_extra_res();
    let s = normalize_unicode_minus(text);
    let s = normalize_hard_text_core(&s, tr_hard_cfg());

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = tr_decimal_to_words(base);
        if neg {
            format!("{b} üzeri eksi {}", tr_int_to_words(exp))
        } else {
            format!("{b} üzeri {}", tr_int_to_words(exp))
        }
    });
    let s = replace_clock_times(&s, true, |hh, mm| {
        if mm == 0 {
            tr_int_to_words(hh)
        } else {
            format!("{} {}", tr_int_to_words(hh), tr_int_to_words(mm))
        }
    });
    // Turkish percentages: both `%50` and `50%` -> `yüzde elli`
    let s = ex
        .re_pct_pre
        .replace_all(&s, |c: &Captures| format!("yüzde {}", tr_decimal_to_words(&c[1])))
        .into_owned();
    let s = r
        .re_pct
        .replace_all(&s, |c: &Captures| format!("yüzde {}", tr_decimal_to_words(&c[1])))
        .into_owned();
    let s = replace_bounded(
        &ex.re_currency_post,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(is_latin_alnum_or_slash)
                && !next_char(src, end).is_some_and(|c| c.is_alphabetic())
        },
        |c| {
            let raw = &c[1];
            tr_currency(
                &c[3],
                raw.starts_with('-'),
                raw.trim_start_matches('-'),
                c.get(2).map(|m| m.as_str()),
            )
        },
    );
    let s = replace_bounded(
        &ex.re_currency_pre,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(is_latin_alnum_or_slash)
                && !next_char(src, end).is_some_and(|c| c.is_alphanumeric())
        },
        |c| {
            let raw = &c[2];
            tr_currency(
                &c[1],
                raw.starts_with('-'),
                raw.trim_start_matches('-'),
                c.get(3).map(|m| m.as_str()),
            )
        },
    );
    let s = replace_units(&s, &r.re_unit, true, tr_decimal_to_words, " ", |u| match u {
        "km/h" => "kilometre bölü saat",
        "°C" | "℃" | "°" => "derece",
        "°F" => "derece Fahrenhayt",
        "m²" => "metrekare",
        "m³" => "metreküp",
        "km" => "kilometre",
        "kg" => "kilogram",
        "mg" => "miligram",
        "ml" => "mililitre",
        "cm" => "santimetre",
        "mm" => "milimetre",
        "GB" => "gigabayt",
        "MB" => "megabayt",
        other => other,
    });
    let s = replace_standalone_nums(&s, &r.re_num, true, tr_decimal_to_words);
    collapse_ws(&s)
}
