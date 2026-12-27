//! Persian / Farsi (fa) text normalizer.
//! Expects Persian (`۰-۹`) and Arabic-Indic (`٠-٩`) digits to have been mapped to ASCII by `mod.rs`.

use super::common::{
    collapse_ws, digits_to_words, format_dot_decimal, normalize_arabic_seps,
    normalize_superscript_powers, replace_clock_times, replace_percent, replace_prefix_currency,
    replace_standalone_nums, replace_temp, replace_units, western_num_res,
};
use super::hard_text::{format_dmy_date, normalize_hard_text_core, HardTextLang};
use regex::Regex;
use std::sync::OnceLock;

const FA_MONTHS: [&str; 13] = [
    "", "ژانویه", "فوریه", "مارس", "آوریل", "مه", "ژوئن",
    "ژوئیه", "اوت", "سپتامبر", "اکتبر", "نوامبر", "دسامبر",
];

fn fa_format_date(day: u32, month: u32, year: Option<i128>, prefix: &str) -> String {
    format_dmy_date(day, month, year, prefix, &FA_MONTHS, fa_int_to_words)
}

const FA_HARD_TEXT: HardTextLang = HardTextLang {
    dot: "نقطه",
    version_dot: "نقطه",
    slash: "اسلش",
    at: "ات",
    dash: "خط تیره",
    underscore: "آندرلاین",
    colon: "دو نقطه",
    plus: "بعلاوه",
    number_word: "شماره",
    digits: [
        "صفر", "یک", "دو", "سه", "چهار",
        "پنج", "شش", "هفت", "هشت", "نه",
    ],
    letters: None,
    date_preps: &["در", "تاریخ", "روز"],
    phone_preps: &["تلفن", "شماره", "تماس"],
    int_to_words: fa_int_to_words,
    format_date: fa_format_date,
};

const FA_ONES: [&str; 20] = [
    "صفر", "یک", "دو", "سه", "چهار", "پنج", "شش", "هفت", "هشت", "نه",
    "ده", "یازده", "دوازده", "سیزده", "چهارده", "پانزده", "شانزده", "هفده", "هجده", "نوزده",
];
const FA_TENS: [&str; 10] = [
    "", "ده", "بیست", "سی", "چهل", "پنجاه", "شصت", "هفتاد", "هشتاد", "نود",
];
const FA_HUNDREDS: [&str; 10] = [
    "", "صد", "دویست", "سیصد", "چهارصد", "پانصد", "ششصد", "هفتصد", "هشتصد", "نهصد",
];

fn fa_under_1000(n: i128) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let h = (n / 100) as usize;
    let rem = n % 100;
    if h > 0 {
        parts.push(FA_HUNDREDS[h]);
    }
    if rem > 0 || parts.is_empty() {
        if rem < 20 {
            parts.push(FA_ONES[rem as usize]);
        } else {
            parts.push(FA_TENS[(rem / 10) as usize]);
            let u = (rem % 10) as usize;
            if u > 0 {
                parts.push(FA_ONES[u]);
            }
        }
    }
    parts.join(" و ")
}

pub fn fa_int_to_words(n: i128) -> String {
    if n == i128::MIN {
        return n.to_string();
    }
    if n < 0 {
        return format!("منفی {}", fa_int_to_words(-n));
    }
    if n == 0 {
        return "صفر".to_string();
    }
    if n >= 1_000_000_000_000 {
        return digits_to_words(&n.to_string(), &FA_ONES[..10], " ");
    }
    let scales: &[(i128, &str)] = &[
        (1_000_000_000, "میلیارد"),
        (1_000_000, "میلیون"),
        (1_000, "هزار"),
    ];
    let mut parts: Vec<String> = Vec::new();
    let mut rem = n;
    for &(div, label) in scales {
        if rem >= div {
            let q = rem / div;
            rem %= div;
            if div == 1_000 && q == 1 && parts.is_empty() {
                parts.push(label.to_string());
            } else {
                parts.push(format!("{} {label}", fa_under_1000(q)));
            }
        }
    }
    if rem > 0 {
        parts.push(fa_under_1000(rem));
    }
    parts.join(" و ")
}

pub fn fa_decimal_to_words(raw: &str) -> String {
    format_dot_decimal(
        raw,
        "منفی ",
        " ممیز ",
        &FA_ONES[..10],
        " ",
        fa_int_to_words,
        true,
    )
}

pub fn normalize_fa(text: &str) -> String {
    static RE_CUR: OnceLock<Regex> = OnceLock::new();
    let re_cur = RE_CUR.get_or_init(|| {
        Regex::new(r"(\$|€|£)\s*(-?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?)").unwrap()
    });
    let r = western_num_res();
    let s = normalize_arabic_seps(text);
    let s = normalize_hard_text_core(&s, &FA_HARD_TEXT);

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = fa_decimal_to_words(base);
        if neg {
            format!("{b} به توان منفی {}", fa_int_to_words(exp))
        } else {
            format!("{b} به توان {}", fa_int_to_words(exp))
        }
    });
    let s = replace_clock_times(&s, false, |hh, mm| {
        if mm == 0 {
            fa_int_to_words(hh)
        } else {
            format!("{} و {} دقیقه", fa_int_to_words(hh), fa_int_to_words(mm))
        }
    });
    let s = replace_temp(
        &s,
        &r.re_temp,
        fa_decimal_to_words,
        " ",
        "درجه سانتی‌گراد",
        "درجه فارنهایت",
    );
    let s = replace_prefix_currency(&s, re_cur, false, fa_decimal_to_words, " ", |sym| {
        match sym {
            "$" => "دلار",
            "€" => "یورو",
            _ => "پوند",
        }
    });
    let s = replace_percent(&s, &r.re_pct, fa_decimal_to_words, " ", "درصد");
    let s = replace_units(&s, &r.re_unit, false, fa_decimal_to_words, " ", |u| match u {
        "km/h" => "کیلومتر بر ساعت",
        "m²" => "متر مربع",
        "m³" => "متر مکعب",
        "km" => "کیلومتر",
        "kg" => "کیلوگرم",
        "mg" => "میلی‌گرم",
        "ml" => "میلی‌لیتر",
        "cm" => "سانتی‌متر",
        "mm" => "میلی‌متر",
        other => other,
    });
    let s = replace_standalone_nums(&s, &r.re_num, false, fa_decimal_to_words);
    collapse_ws(&s)
}
