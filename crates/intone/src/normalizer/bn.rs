//! Bengali (bn) text normalizer.
//! Covers full 0–99 Bengali number words, Indian numbering scales (শত/হাজার/লক্ষ/কোটি),
//! Bengali (`০-৯`) and ASCII digits, Taka (৳), percentages, units, and superscripts.

use super::common::{
    collapse_ws, format_dot_decimal, indian_num_res, normalize_superscript_powers,
    normalize_unicode_minus, replace_clock_times, replace_percent, replace_prefix_currency,
    replace_standalone_nums, replace_temp, replace_units, south_asian_int_to_words,
};
use super::hard_text::{format_dmy_date, normalize_hard_text_core, HardTextLang};
use regex::Regex;
use std::sync::OnceLock;

const BN_MONTHS: [&str; 13] = [
    "", "জানুয়ারি", "ফেব্রুয়ারি", "মার্চ", "এপ্রিল", "মে", "জুন",
    "জুলাই", "আগস্ট", "সেপ্টেম্বর", "অক্টোবর", "নভেম্বর", "ডিসেম্বর",
];

fn bn_format_date(day: u32, month: u32, year: Option<i128>, prefix: &str) -> String {
    format_dmy_date(day, month, year, prefix, &BN_MONTHS, bn_int_to_words)
}

const BN_HARD_TEXT: HardTextLang = HardTextLang {
    dot: "ডট",
    version_dot: "ডট",
    slash: "স্ল্যাশ",
    at: "অ্যাট",
    dash: "ড্যাশ",
    underscore: "আন্ডারস্কোর",
    colon: "কোলন",
    plus: "প্লাস",
    number_word: "নম্বর",
    digits: [
        "শূন্য", "এক", "দুই", "তিন", "চার",
        "পাঁচ", "ছয়", "সাত", "আট", "নয়",
    ],
    letters: None,
    date_preps: &["তারিখ", "তারিখে"],
    phone_preps: &["ফোন", "নম্বর", "কল"],
    int_to_words: bn_int_to_words,
    format_date: bn_format_date,
};

const BN_0_99: [&str; 100] = [
    "শূন্য", "এক", "দুই", "তিন", "চার", "পাঁচ", "ছয়", "সাত", "আট", "নয়",
    "দশ", "এগারো", "বারো", "তেরো", "চৌদ্দ", "পনেরো", "ষোল", "সতেরো", "আঠারো", "উনিশ",
    "বিশ", "একুশ", "বাইশ", "তেইশ", "চব্বিশ", "পঁচিশ", "ছাব্বিশ", "সাতাশ", "আটাশ", "উনত্রিশ",
    "ত্রিশ", "একত্রিশ", "বত্রিশ", "তেত্রিশ", "চৌত্রিশ", "পঁয়ত্রিশ", "ছত্রিশ", "সাঁইত্রিশ", "আটত্রিশ", "উনচল্লিশ",
    "চল্লিশ", "একচল্লিশ", "বিয়াল্লিশ", "তেতাল্লিশ", "চুয়াল্লিশ", "পঁয়তাল্লিশ", "ছেচল্লিশ", "সাতচল্লিশ", "আটচল্লিশ", "উনপঞ্চাশ",
    "পঞ্চাশ", "একান্ন", "বাহান্ন", "তিপ্পান্ন", "চুয়ান্ন", "পঞ্চান্ন", "ছাপ্পান্ন", "সাতান্ন", "আটান্ন", "উনষাট",
    "ষাট", "একষট্টি", "বাষট্টি", "তেষট্টি", "চৌষট্টি", "পঁয়ষট্টি", "ছেষট্টি", "সাতষট্টি", "আটষট্টি", "উনসত্তর",
    "সত্তর", "একাত্তর", "বাহাত্তর", "তিয়াত্তর", "চুয়াত্তর", "পঁচাত্তর", "ছিয়াত্তর", "সাতাত্তর", "আটাত্তর", "উনআশি",
    "আশি", "একাশি", "বিরাশি", "তিরাশি", "চুরাশি", "পঁচাশি", "ছিয়াশি", "সাতাশি", "আটাশি", "উননব্বই",
    "নব্বই", "একানব্বই", "বিরানব্বই", "তিরানব্বই", "চুরানব্বই", "পঁচানব্বই", "ছিয়ানব্বই", "সাতানব্বই", "আটানব্বই", "নিরানব্বই",
];

const BN_SCALES: [(i128, &str); 4] = [
    (10_000_000, "কোটি"),
    (100_000, "লক্ষ"),
    (1_000, "হাজার"),
    (100, "শত"),
];

pub fn bn_int_to_words(n: i128) -> String {
    south_asian_int_to_words(n, "মাইনাস", &BN_0_99, &BN_SCALES)
}

pub fn bn_decimal_to_words(raw: &str) -> String {
    format_dot_decimal(
        raw,
        "মাইনাস ",
        " দশমিক ",
        &BN_0_99[..10],
        " ",
        bn_int_to_words,
        false,
    )
}

pub fn normalize_bn(text: &str) -> String {
    static RE_CUR: OnceLock<Regex> = OnceLock::new();
    let re_cur = RE_CUR.get_or_init(|| {
        Regex::new(r"(৳|₹|\$|€|£)\s*(-?(?:\d{1,3}(?:,\d{2,3})+|\d+)(?:\.\d+)?)").unwrap()
    });
    let r = indian_num_res();
    let s = normalize_unicode_minus(text);
    let s = normalize_hard_text_core(&s, &BN_HARD_TEXT);

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = bn_decimal_to_words(base);
        if neg {
            format!("{b} এর ঘাত মাইনাস {}", bn_int_to_words(exp))
        } else {
            format!("{b} এর ঘাত {}", bn_int_to_words(exp))
        }
    });
    let s = replace_clock_times(&s, false, |hh, mm| {
        if mm == 0 {
            format!("{} টা", bn_int_to_words(hh))
        } else {
            format!("{} টা {} মিনিট", bn_int_to_words(hh), bn_int_to_words(mm))
        }
    });
    let s = replace_temp(
        &s,
        &r.re_temp,
        bn_decimal_to_words,
        " ",
        "ডিগ্রি সেলসিয়াস",
        "ডিগ্রি ফারেনহাইট",
    );
    let s = replace_prefix_currency(&s, re_cur, false, bn_decimal_to_words, " ", |sym| {
        match sym {
            "৳" => "টাকা",
            "₹" => "রুপি",
            "$" => "ডলার",
            "€" => "ইউরো",
            _ => "পাউন্ড",
        }
    });
    let s = replace_percent(&s, &r.re_pct, bn_decimal_to_words, " ", "শতাংশ");
    let s = replace_units(&s, &r.re_unit, false, bn_decimal_to_words, " ", |u| match u {
        "km/h" => "কিলোমিটার প্রতি ঘণ্টা",
        "m²" => "বর্গমিটার",
        "m³" => "ঘনমিটার",
        "km" => "কিলোমিটার",
        "kg" => "কিলোগ্রাম",
        "mg" => "মিলিগ্রাম",
        "ml" => "মিলিলিটার",
        "cm" => "সেন্টিমিটার",
        "mm" => "মিলিমিটার",
        other => other,
    });
    let s = replace_standalone_nums(&s, &r.re_num, false, bn_decimal_to_words);
    collapse_ws(&s)
}
