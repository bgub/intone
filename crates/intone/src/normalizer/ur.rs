//! Urdu (ur) text normalizer.
//! Covers full 0–99 Urdu number words, South Asian scales (سو/ہزار/لاکھ/کروڑ/ارب),
//! Urdu/Persian (`۰-۹`) and ASCII digits, percentages, currencies, units, and superscripts.

use super::common::{
    collapse_ws, format_dot_decimal, indian_num_res, normalize_arabic_seps,
    normalize_superscript_powers, replace_clock_times, replace_percent, replace_prefix_currency,
    replace_standalone_nums, replace_temp, replace_units, south_asian_int_to_words,
};
use super::hard_text::{format_dmy_date, normalize_hard_text_core, HardTextLang};
use regex::Regex;
use std::sync::OnceLock;

const UR_MONTHS: [&str; 13] = [
    "", "جنوری", "فروری", "مارچ", "اپریل", "مئی", "جون",
    "جولائی", "اگست", "ستمبر", "اکتوبر", "نومبر", "دسمبر",
];

fn ur_format_date(day: u32, month: u32, year: Option<i128>, prefix: &str) -> String {
    format_dmy_date(day, month, year, prefix, &UR_MONTHS, ur_int_to_words)
}

const UR_HARD_TEXT: HardTextLang = HardTextLang {
    dot: "ڈاٹ",
    version_dot: "ڈاٹ",
    slash: "سلیش",
    at: "ایٹ",
    dash: "ڈیش",
    underscore: "انڈرسکور",
    colon: "کولن",
    plus: "پلس",
    number_word: "نمبر",
    digits: [
        "صفر", "ایک", "دو", "تین", "چار",
        "پانچ", "چھ", "سات", "آٹھ", "نو",
    ],
    letters: None,
    date_preps: &["کو", "تاریخ"],
    phone_preps: &["فون", "نمبر", "کال"],
    int_to_words: ur_int_to_words,
    format_date: ur_format_date,
};

const UR_0_99: [&str; 100] = [
    "صفر", "ایک", "دو", "تین", "چار", "پانچ", "چھ", "سات", "آٹھ", "نو",
    "دس", "گیارہ", "بارہ", "تیرہ", "چودہ", "پندرہ", "سولہ", "سترہ", "اٹھارہ", "انیس",
    "بیس", "اکیس", "بائیس", "تئیس", "چوبیس", "پچیس", "چھبیس", "ستائیس", "اٹھائیس", "انتیس",
    "تیس", "اکتیس", "بتیس", "تینتیس", "چونتیس", "پینتیس", "چھتیس", "سینتیس", "اڑتیس", "انتالیس",
    "چالیس", "اکتالیس", "بیالیس", "تینتالیس", "چوالیس", "پینتالیس", "چھیالیس", "سینتالیس", "اڑتالیس", "انچاس",
    "پچاس", "اکاون", "باون", "ترپن", "چون", "پچپن", "چھپن", "ستاون", "اٹھاون", "انسٹھ",
    "ساٹھ", "اکسٹھ", "باسٹھ", "ترسٹھ", "چونسٹھ", "پینسٹھ", "چھیاسٹھ", "سڑسٹھ", "اڑسٹھ", "انہتر",
    "ستر", "اکہتر", "بہتر", "تہتر", "چوہتر", "پچہتر", "چھہتر", "ستتر", "اٹھتر", "اناسی",
    "اسی", "اکیاسی", "بیاسی", "تراسی", "چوراسی", "پچاسی", "چھیاسی", "ستاسی", "اٹھاسی", "نواسی",
    "نوے", "اکانوے", "بانوے", "ترانوے", "چورانوے", "پچانوے", "چھیانوے", "ستانوے", "اٹھانوے", "ننانوے",
];

const UR_SCALES: [(i128, &str); 5] = [
    (1_000_000_000, "ارب"),
    (10_000_000, "کروڑ"),
    (100_000, "لاکھ"),
    (1_000, "ہزار"),
    (100, "سو"),
];

pub fn ur_int_to_words(n: i128) -> String {
    south_asian_int_to_words(n, "منفی", &UR_0_99, &UR_SCALES)
}

pub fn ur_decimal_to_words(raw: &str) -> String {
    format_dot_decimal(
        raw,
        "منفی ",
        " اعشاریہ ",
        &UR_0_99[..10],
        " ",
        ur_int_to_words,
        false,
    )
}

pub fn normalize_ur(text: &str) -> String {
    static RE_CUR: OnceLock<Regex> = OnceLock::new();
    let re_cur = RE_CUR.get_or_init(|| {
        Regex::new(r"(Rs\.?|PKR|\$|€|£)\s*(-?(?:\d{1,3}(?:,\d{2,3})+|\d+)(?:\.\d+)?)").unwrap()
    });
    let r = indian_num_res();
    let s = normalize_arabic_seps(text);
    let s = normalize_hard_text_core(&s, &UR_HARD_TEXT);

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = ur_decimal_to_words(base);
        if neg {
            format!("{b} کی طاقت منفی {}", ur_int_to_words(exp))
        } else {
            format!("{b} کی طاقت {}", ur_int_to_words(exp))
        }
    });
    let s = replace_clock_times(&s, false, |hh, mm| {
        if mm == 0 {
            format!("{} بجے", ur_int_to_words(hh))
        } else {
            format!("{} بج کر {} منٹ", ur_int_to_words(hh), ur_int_to_words(mm))
        }
    });
    let s = replace_temp(
        &s,
        &r.re_temp,
        ur_decimal_to_words,
        " ",
        "ڈگری سیلسیس",
        "ڈگری فارن ہائیٹ",
    );
    let s = replace_prefix_currency(&s, re_cur, false, ur_decimal_to_words, " ", |sym| {
        match sym {
            "$" => "ڈالر",
            "€" => "یورو",
            "£" => "پاؤنڈ",
            _ => "روپے",
        }
    });
    let s = replace_percent(&s, &r.re_pct, ur_decimal_to_words, " ", "فیصد");
    let s = replace_units(&s, &r.re_unit, false, ur_decimal_to_words, " ", |u| match u {
        "km/h" => "کلومیٹر فی گھنٹہ",
        "m²" => "مربع میٹر",
        "m³" => "مکعب میٹر",
        "km" => "کلومیٹر",
        "kg" => "کلوگرام",
        "mg" => "ملی گرام",
        "ml" => "ملی لیٹر",
        "cm" => "سینٹی میٹر",
        "mm" => "ملی میٹر",
        other => other,
    });
    let s = replace_standalone_nums(&s, &r.re_num, false, ur_decimal_to_words);
    collapse_ws(&s)
}
