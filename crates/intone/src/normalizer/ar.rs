//! Arabic (ar) text normalizer (Modern Standard Arabic cardinal/decimal/unit expansion).
//! Expects Eastern Arabic-Indic digits (`٠-٩`) to have been mapped to ASCII by `mod.rs`.

use super::common::{
    collapse_ws, digits_to_words, format_dot_decimal, next_char, normalize_arabic_seps,
    normalize_superscript_powers, prev_char, replace_bounded, replace_clock_times, replace_percent,
    replace_prefix_currency, replace_standalone_nums, replace_temp, replace_units, western_num_res,
};
use super::hard_text::{format_dmy_date, normalize_hard_text_core, HardTextLang};
use regex::Regex;
use std::sync::OnceLock;

const AR_MONTHS: [&str; 13] = [
    "", "يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو",
    "يوليو", "أغسطس", "سبتمبر", "أكتوبر", "نوفمبر", "ديسمبر",
];

fn ar_format_date(day: u32, month: u32, year: Option<i128>, prefix: &str) -> String {
    format_dmy_date(day, month, year, prefix, &AR_MONTHS, ar_int_to_words)
}

const AR_HARD_TEXT: HardTextLang = HardTextLang {
    dot: "نقطة",
    version_dot: "نقطة",
    slash: "شرطة مائلة",
    at: "آت",
    dash: "شرطة",
    underscore: "شرطة سفلية",
    colon: "نقطتان",
    plus: "زائد",
    number_word: "رقم",
    digits: [
        "صفر", "واحد", "اثنان", "ثلاثة", "أربعة",
        "خمسة", "ستة", "سبعة", "ثمانية", "تسعة",
    ],
    letters: None,
    date_preps: &["في", "يوم", "بتاريخ"],
    phone_preps: &["هاتف", "اتصل", "رقم"],
    int_to_words: ar_int_to_words,
    format_date: ar_format_date,
};

const AR_ONES: &[&str] = &[
    "صفر", "واحد", "اثنان", "ثلاثة", "أربعة", "خمسة", "ستة", "سبعة", "ثمانية", "تسعة",
    "عشرة", "أحد عشر", "اثنا عشر", "ثلاثة عشر", "أربعة عشر", "خمسة عشر", "ستة عشر",
    "سبعة عشر", "ثمانية عشر", "تسعة عشر",
];
const AR_TENS: &[&str] = &[
    "", "عشرة", "عشرون", "ثلاثون", "أربعون", "خمسون", "ستون", "سبعون", "ثمانون", "تسعون",
];
const AR_HUNDREDS: &[&str] = &[
    "", "مئة", "مئتان", "ثلاثمئة", "أربعمئة", "خمسمئة", "ستمئة", "سبعمئة", "ثمانمئة", "تسعمئة",
];

fn ar_under_1000(n: i128) -> String {
    if n < 20 {
        return AR_ONES[n as usize].to_string();
    }
    if n < 100 {
        let (q, r) = (n / 10, n % 10);
        return if r == 0 {
            AR_TENS[q as usize].to_string()
        } else {
            format!("{} و{}", AR_ONES[r as usize], AR_TENS[q as usize])
        };
    }
    let (q, r) = (n / 100, n % 100);
    if r == 0 {
        AR_HUNDREDS[q as usize].to_string()
    } else {
        format!("{} و{}", AR_HUNDREDS[q as usize], ar_under_1000(r))
    }
}

pub fn ar_int_to_words(n: i128) -> String {
    if n == i128::MIN {
        return n.to_string();
    }
    if n < 0 {
        return format!("سالب {}", ar_int_to_words(-n));
    }
    if n < 1000 {
        return ar_under_1000(n);
    }
    if n >= 1_000_000_000_000 {
        return digits_to_words(&n.to_string(), AR_ONES, " ");
    }
    let scales: &[(i128, &str, &str, &str)] = &[
        (1_000_000_000, "مليار", "ملياران", "مليارات"),
        (1_000_000, "مليون", "مليونان", "ملايين"),
        (1_000, "ألف", "ألفان", "آلاف"),
    ];
    for &(div, sg, dual, pl) in scales {
        if n >= div {
            let (q, r) = (n / div, n % div);
            let head = match q {
                1 => sg.to_string(),
                2 => dual.to_string(),
                3..=10 => format!("{} {pl}", AR_ONES[q as usize]),
                _ => format!("{} {sg}", ar_int_to_words(q)),
            };
            return if r == 0 {
                head
            } else {
                format!("{head} و{}", ar_int_to_words(r))
            };
        }
    }
    ar_under_1000(n)
}

pub fn ar_decimal_to_words(raw: &str) -> String {
    format_dot_decimal(raw, "سالب ", " فاصلة ", AR_ONES, " ", ar_int_to_words, true)
}

struct ArExtraRes {
    re_currency_pre: Regex,
    re_currency_post: Regex,
    re_unit: Regex,
}

fn ar_extra_res() -> &'static ArExtraRes {
    static R: OnceLock<ArExtraRes> = OnceLock::new();
    R.get_or_init(|| {
        let num = r"-?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?";
        ArExtraRes {
            re_currency_pre: Regex::new(&format!(r"(\$|€|£)\s*({num})")).unwrap(),
            re_currency_post: Regex::new(&format!(r"({num})\s*(\$|€|£|ر\.س|د\.إ|ج\.م)")).unwrap(),
            re_unit: Regex::new(&format!(
                r"({num})\s*(km/h|كم/س|m²|م²|m³|م³|km|كم|kg|كغ|cm|سم|mm|مم|mg|ml)"
            ))
            .unwrap(),
        }
    })
}

fn ar_currency_name(sym: &str) -> &str {
    match sym {
        "$" => "دولار",
        "€" => "يورو",
        "£" => "جنيه إسترليني",
        "ر.س" => "ريال سعودي",
        "د.إ" => "درهم إماراتي",
        "ج.م" => "جنيه مصري",
        other => other,
    }
}

pub fn normalize_ar(text: &str) -> String {
    let r = western_num_res();
    let ex = ar_extra_res();
    let s = normalize_arabic_seps(text);
    let s = normalize_hard_text_core(&s, &AR_HARD_TEXT);

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = ar_decimal_to_words(base);
        if neg {
            format!("{b} أس سالب {}", ar_int_to_words(exp))
        } else {
            format!("{b} أس {}", ar_int_to_words(exp))
        }
    });
    let s = replace_clock_times(&s, false, |hh, mm| {
        if mm == 0 {
            ar_int_to_words(hh)
        } else {
            format!("{} و{} دقيقة", ar_int_to_words(hh), ar_int_to_words(mm))
        }
    });
    let s = replace_temp(
        &s,
        &r.re_temp,
        ar_decimal_to_words,
        " ",
        "درجة مئوية",
        "درجة فهرنهايت",
    );
    let s = replace_prefix_currency(
        &s,
        &ex.re_currency_pre,
        false,
        ar_decimal_to_words,
        " ",
        ar_currency_name,
    );
    let s = replace_bounded(
        &ex.re_currency_post,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(|c| c.is_ascii_alphanumeric())
                && !next_char(src, end).is_some_and(|c| c.is_ascii_alphanumeric())
        },
        |c| format!("{} {}", ar_decimal_to_words(&c[1]), ar_currency_name(&c[2])),
    );
    let s = replace_percent(&s, &r.re_pct, ar_decimal_to_words, " ", "بالمئة");
    let s = replace_units(&s, &ex.re_unit, false, ar_decimal_to_words, " ", |u| match u {
        "km/h" | "كم/س" => "كيلومتر في الساعة",
        "m²" | "م²" => "متر مربع",
        "m³" | "م³" => "متر مكعب",
        "km" | "كم" => "كيلومتر",
        "kg" | "كغ" => "كيلوغرام",
        "cm" | "سم" => "سنتيمتر",
        "mm" | "مم" => "مليمتر",
        "mg" => "مليغرام",
        "ml" => "مليلتر",
        other => other,
    });
    let s = replace_standalone_nums(&s, &r.re_num, false, ar_decimal_to_words);
    collapse_ws(&s)
}
