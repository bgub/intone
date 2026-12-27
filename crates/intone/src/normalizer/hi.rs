//! Hindi (hi) text normalizer.
//! Covers full 0–99 irregular Hindi number words, Indian numbering scales (हज़ार/लाख/करोड़/अरब),
//! Devanagari (`०-९`) and ASCII digits, currencies, percentages, times, units, and superscripts.

use super::common::{
    collapse_ws, format_dot_decimal, indian_num_res, normalize_superscript_powers,
    normalize_unicode_minus, replace_clock_times, replace_percent, replace_prefix_currency,
    replace_standalone_nums, replace_temp, replace_units, south_asian_int_to_words,
};
use super::hard_text::{format_dmy_date, normalize_hard_text_core, HardTextLang};
use regex::Regex;
use std::sync::OnceLock;

const HI_MONTHS: [&str; 13] = [
    "", "जनवरी", "फ़रवरी", "मार्च", "अप्रैल", "मई", "जून",
    "जुलाई", "अगस्त", "सितंबर", "अक्टूबर", "नवंबर", "दिसंबर",
];

fn hi_format_date(day: u32, month: u32, year: Option<i128>, prefix: &str) -> String {
    format_dmy_date(day, month, year, prefix, &HI_MONTHS, hi_int_to_words)
}

const HI_HARD_TEXT: HardTextLang = HardTextLang {
    dot: "डॉट",
    version_dot: "डॉट",
    slash: "स्लैश",
    at: "एट",
    dash: "डैश",
    underscore: "अंडरस्कोर",
    colon: "कोलन",
    plus: "प्लस",
    number_word: "नंबर",
    digits: [
        "शून्य", "एक", "दो", "तीन", "चार",
        "पाँच", "छह", "सात", "आठ", "नौ",
    ],
    letters: None,
    date_preps: &["को", "तारीख़", "तारीख"],
    phone_preps: &["फ़ोन", "फोन", "नंबर", "कॉल"],
    int_to_words: hi_int_to_words,
    format_date: hi_format_date,
};

const HI_0_99: [&str; 100] = [
    "शून्य", "एक", "दो", "तीन", "चार", "पाँच", "छह", "सात", "आठ", "नौ",
    "दस", "ग्यारह", "बारह", "तेरह", "चौदह", "पंद्रह", "सोलह", "सत्रह", "अठारह", "उन्नीस",
    "बीस", "इक्कीस", "बाईस", "तेईस", "चौबीस", "पच्चीस", "छब्बीस", "सत्ताईस", "अट्ठाईस", "उनतीस",
    "तीस", "इकतीस", "बत्तीस", "तैंतीस", "चौंतीस", "पैंतीस", "छत्तीस", "सैंतीस", "अड़तीस", "उनतालीस",
    "चालीस", "इकतालीस", "बयालीस", "तैंतालीस", "चौवालीस", "पैंतालीस", "छियालीस", "सैंतालीस", "अड़तालीस", "उनचास",
    "पचास", "इक्यावन", "बावन", "तिरपन", "चौवन", "पचपन", "छप्पन", "सत्तावन", "अट्ठावन", "उनसठ",
    "साठ", "इकसठ", "बासठ", "तिरसठ", "चौंसठ", "पैंसठ", "छियासठ", "सड़सठ", "अड़सठ", "उनहत्तर",
    "सत्तर", "इकहत्तर", "बहत्तर", "तिहत्तर", "चौहत्तर", "पचहत्तर", "छिहत्तर", "सतहत्तर", "अठहत्तर", "उनासी",
    "अस्सी", "इक्यासी", "बयासी", "तिरासी", "चौरासी", "पचासी", "छियासी", "सत्तासी", "अट्ठासी", "नवासी",
    "नब्बे", "इक्यानवे", "बानवे", "तिरानवे", "चौरानवे", "पचानवे", "छियानवे", "सत्तानवे", "अट्ठानवे", "निन्यानवे",
];

const HI_SCALES: [(i128, &str); 5] = [
    (1_000_000_000, "अरब"),
    (10_000_000, "करोड़"),
    (100_000, "लाख"),
    (1_000, "हज़ार"),
    (100, "सौ"),
];

pub fn hi_int_to_words(n: i128) -> String {
    south_asian_int_to_words(n, "ऋण", &HI_0_99, &HI_SCALES)
}

pub fn hi_decimal_to_words(raw: &str) -> String {
    format_dot_decimal(
        raw,
        "ऋण ",
        " दशमलव ",
        &HI_0_99[..10],
        " ",
        hi_int_to_words,
        false,
    )
}

pub fn normalize_hi(text: &str) -> String {
    static RE_CUR: OnceLock<Regex> = OnceLock::new();
    let re_cur = RE_CUR.get_or_init(|| {
        Regex::new(r"(₹|Rs\.?|\$|€|£)\s*(-?(?:\d{1,3}(?:,\d{2,3})+|\d+)(?:\.\d+)?)").unwrap()
    });
    let r = indian_num_res();
    let s = normalize_unicode_minus(text);
    let s = normalize_hard_text_core(&s, &HI_HARD_TEXT);

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = hi_decimal_to_words(base);
        if neg {
            format!("{b} की घात ऋण {}", hi_int_to_words(exp))
        } else {
            format!("{b} की घात {}", hi_int_to_words(exp))
        }
    });
    let s = replace_clock_times(&s, false, |hh, mm| {
        if mm == 0 {
            format!("{} बजे", hi_int_to_words(hh))
        } else {
            format!("{} बजकर {} मिनट", hi_int_to_words(hh), hi_int_to_words(mm))
        }
    });
    let s = replace_temp(
        &s,
        &r.re_temp,
        hi_decimal_to_words,
        " ",
        "डिग्री सेल्सियस",
        "डिग्री फ़ारेनहाइट",
    );
    let s = replace_prefix_currency(&s, re_cur, false, hi_decimal_to_words, " ", |sym| {
        match sym {
            "$" => "डॉलर",
            "€" => "यूरो",
            "£" => "पाउंड",
            _ => "रुपये",
        }
    });
    let s = replace_percent(&s, &r.re_pct, hi_decimal_to_words, " ", "प्रतिशत");
    let s = replace_units(&s, &r.re_unit, false, hi_decimal_to_words, " ", |u| match u {
        "km/h" => "किलोमीटर प्रति घंटा",
        "m²" => "वर्ग मीटर",
        "m³" => "घन मीटर",
        "km" => "किलोमीटर",
        "kg" => "किलोग्राम",
        "mg" => "मिलीग्राम",
        "ml" => "मिलीलीटर",
        "cm" => "सेंटीमीटर",
        "mm" => "मिलीमीटर",
        other => other,
    });
    let s = replace_standalone_nums(&s, &r.re_num, false, hi_decimal_to_words);
    collapse_ws(&s)
}
