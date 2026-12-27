//! Swedish (sv) text normalizer.

use super::common::{
    collapse_ws, digits_to_words, euro_space_num_res, format_euro_decimal, is_latin_alnum_or_slash,
    next_char, normalize_superscript_powers, normalize_unicode_minus, prev_char, replace_bounded,
    replace_clock_times, replace_percent, replace_prefix_currency, replace_standalone_nums,
    replace_units, strip_space_seps,
};
use super::hard_text::{format_dmy_date, normalize_hard_text_core, HardTextLang};
use regex::Regex;
use std::sync::OnceLock;

const SV_MONTHS: [&str; 13] = [
    "", "januari", "februari", "mars", "april", "maj", "juni", "juli", "augusti", "september",
    "oktober", "november", "december",
];

fn sv_format_date(day: u32, month: u32, year: Option<i128>, prefix: &str) -> String {
    format_dmy_date(day, month, year, prefix, &SV_MONTHS, sv_int_to_words)
}

fn sv_hard_cfg() -> &'static HardTextLang {
    static CFG: OnceLock<HardTextLang> = OnceLock::new();
    CFG.get_or_init(|| HardTextLang {
        dot: "punkt",
        version_dot: "punkt",
        slash: "snedstreck",
        at: "snabel-a",
        dash: "bindestreck",
        underscore: "understreck",
        colon: "kolon",
        plus: "plus",
        number_word: "nummer",
        digits: ["noll", "ett", "två", "tre", "fyra", "fem", "sex", "sju", "åtta", "nio"],
        letters: None,
        date_preps: &["den", "från", "till", "före", "sedan"],
        phone_preps: &["ring", "tel", "telefon", "nummer"],
        int_to_words: sv_int_to_words,
        format_date: sv_format_date,
    })
}

const SV_ONES: [&str; 20] = [
    "noll", "ett", "två", "tre", "fyra", "fem", "sex", "sju", "åtta", "nio", "tio", "elva", "tolv",
    "tretton", "fjorton", "femton", "sexton", "sjutton", "arton", "nitton",
];
const SV_TENS: [&str; 10] = [
    "", "tio", "tjugo", "trettio", "fyrtio", "femtio", "sextio", "sjuttio", "åttio", "nittio",
];

fn sv_under_1000(n: i128) -> String {
    if n < 20 {
        return SV_ONES[n as usize].to_string();
    }
    if n < 100 {
        let (q, r) = ((n / 10) as usize, (n % 10) as usize);
        return if r == 0 {
            SV_TENS[q].to_string()
        } else {
            format!("{}{}", SV_TENS[q], SV_ONES[r])
        };
    }
    let (h, rem) = ((n / 100) as usize, n % 100);
    let head = if h == 1 {
        "ett hundra".to_string()
    } else {
        format!("{} hundra", SV_ONES[h])
    };
    if rem == 0 {
        head
    } else {
        format!("{head} {}", sv_under_1000(rem))
    }
}

pub fn sv_int_to_words(n: i128) -> String {
    if n == i128::MIN {
        return n.to_string();
    }
    if n < 0 {
        return format!("minus {}", sv_int_to_words(-n));
    }
    if n < 1000 {
        return sv_under_1000(n);
    }
    if n < 1_000_000 {
        let (q, r) = (n / 1000, n % 1000);
        let head = if q == 1 {
            "ett tusen".to_string()
        } else {
            format!("{} tusen", sv_under_1000(q))
        };
        return if r == 0 {
            head
        } else {
            format!("{head} {}", sv_under_1000(r))
        };
    }
    for &(div, sg, pl) in &[
        (1_000_000_000i128, "en miljard", "miljarder"),
        (1_000_000, "en miljon", "miljoner"),
    ] {
        if n >= div && n < div * 1000 {
            let (q, r) = (n / div, n % div);
            let head = if q == 1 {
                sg.to_string()
            } else {
                format!("{} {pl}", sv_int_to_words(q))
            };
            return if r == 0 {
                head
            } else {
                format!("{head} {}", sv_int_to_words(r))
            };
        }
    }
    digits_to_words(&n.to_string(), &SV_ONES[..10], " ")
}

pub fn sv_decimal_to_words(num_s: &str) -> String {
    format_euro_decimal(num_s, "noll", "minus", "komma", &SV_ONES[..10], sv_int_to_words, true)
}

struct SvCurRes {
    re_kr_post: Regex,
    re_currency_pre: Regex,
}

fn sv_cur_res() -> &'static SvCurRes {
    static R: OnceLock<SvCurRes> = OnceLock::new();
    R.get_or_init(|| {
        let ip = r"(?:\d{1,3}(?:[\u{00A0}\u{202F} ]\d{3})+|\d+)";
        SvCurRes {
            re_kr_post: Regex::new(&format!(r"(-?{ip})(?:,(\d{{1,2}}))?\s*(?:kr|SEK)\b")).unwrap(),
            re_currency_pre: Regex::new(&format!(r"(€|\$|£)\s*(-?{ip}(?:[,.]\d+)?)")).unwrap(),
        }
    })
}

pub fn normalize_sv(text: &str) -> String {
    let r = euro_space_num_res();
    let cur = sv_cur_res();
    let s = normalize_unicode_minus(text);
    let s = normalize_hard_text_core(&s, sv_hard_cfg());

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = sv_decimal_to_words(base);
        if neg {
            format!("{b} upphöjt till minus {}", sv_int_to_words(exp))
        } else {
            format!("{b} upphöjt till {}", sv_int_to_words(exp))
        }
    });
    let s = replace_clock_times(&s, true, |hh, mm| {
        if mm == 0 {
            sv_int_to_words(hh)
        } else {
            format!("{} {}", sv_int_to_words(hh), sv_int_to_words(mm))
        }
    });
    let s = replace_bounded(
        &cur.re_kr_post,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(is_latin_alnum_or_slash)
                && !next_char(src, end).is_some_and(|c| c.is_alphabetic())
        },
        |c| {
            let n: i128 = strip_space_seps(&c[1]).parse().unwrap_or(0);
            let u = if n.unsigned_abs() == 1 { "krona" } else { "kronor" };
            let nw = if n == 1 {
                "en".to_string()
            } else {
                sv_int_to_words(n)
            };
            if let Some(fp) = c.get(2) {
                let ore: i128 = fp.as_str().parse().unwrap_or(0);
                if ore > 0 {
                    return format!("{nw} {u} och {} öre", sv_int_to_words(ore));
                }
            }
            format!("{nw} {u}")
        },
    );
    let s = replace_prefix_currency(
        &s,
        &cur.re_currency_pre,
        true,
        sv_decimal_to_words,
        " ",
        |sym| match sym {
            "€" => "euro",
            "$" => "dollar",
            _ => "pund",
        },
    );
    let s = replace_percent(&s, &r.re_pct, sv_decimal_to_words, " ", "procent");
    let s = replace_units(&s, &r.re_unit, true, sv_decimal_to_words, " ", |u| match u {
        "km/h" => "kilometer i timmen",
        "°C" | "℃" => "grader Celsius",
        "°F" => "grader Fahrenheit",
        "°" => "grader",
        "m²" => "kvadratmeter",
        "m³" => "kubikmeter",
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
    let s = replace_standalone_nums(&s, &r.re_num, true, sv_decimal_to_words);
    collapse_ws(&s)
}
