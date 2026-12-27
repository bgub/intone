//! Japanese (ja) text normalizer.
//! Expands Arabic numerals, dates, times, currencies, percentages, units, and
//! Unicode superscript powers into standard Japanese kanji/kana spoken forms.

use super::common::{
    collapse_ws, digits_to_words, format_dot_decimal, is_ascii_alnum_or_slash, next_char,
    normalize_superscript_powers, normalize_unicode_minus, prev_char, replace_bounded,
    replace_clock_times, replace_percent, replace_prefix_currency, replace_standalone_nums,
    replace_temp, replace_units, western_num_res,
};
use super::hard_text::{
    normalize_codes_and_phones, normalize_web_files_versions, normalize_zero_padded_hyphen_codes,
    HardTextLang,
};
use regex::{Captures, Regex};
use std::sync::OnceLock;

fn ja_format_date(day: u32, month: u32, year: Option<i128>, _prefix: &str) -> String {
    let md = format!(
        "{}月{}日",
        ja_int_to_words(month as i128),
        ja_int_to_words(day as i128)
    );
    match year {
        Some(y) => format!("{}年{md}", ja_int_to_words(y)),
        None => md,
    }
}

const JA_HARD_TEXT: HardTextLang = HardTextLang {
    dot: "ドット",
    version_dot: "ドット",
    slash: "スラッシュ",
    at: "アット",
    dash: "ハイフン",
    underscore: "アンダースコア",
    colon: "コロン",
    plus: "プラス",
    number_word: "番号",
    digits: ["ゼロ", "一", "二", "三", "四", "五", "六", "七", "八", "九"],
    letters: None,
    date_preps: &[],
    phone_preps: &["電話", "番号"],
    int_to_words: ja_int_to_words,
    format_date: ja_format_date,
};

const JA_DIGITS: [&str; 10] = ["〇", "一", "二", "三", "四", "五", "六", "七", "八", "九"];

fn ja_under_10000(n: i128) -> String {
    let mut out = String::new();
    let places: &[(i128, &str)] = &[(1000, "千"), (100, "百"), (10, "十")];
    let mut rem = n;
    for &(div, unit) in places {
        let d = rem / div;
        rem %= div;
        if d > 0 {
            if d > 1 {
                out.push_str(JA_DIGITS[d as usize]);
            }
            out.push_str(unit);
        }
    }
    if rem > 0 {
        out.push_str(JA_DIGITS[rem as usize]);
    }
    out
}

pub fn ja_int_to_words(n: i128) -> String {
    if n == i128::MIN {
        return n.to_string();
    }
    if n < 0 {
        return format!("マイナス{}", ja_int_to_words(-n));
    }
    if n == 0 {
        return "ゼロ".to_string();
    }
    if n >= 10_000_000_000_000_000 {
        return digits_to_words(&n.to_string(), &JA_DIGITS, "");
    }
    let scales: &[(i128, &str)] = &[
        (1_000_000_000_000, "兆"),
        (100_000_000, "億"),
        (10_000, "万"),
    ];
    let mut out = String::new();
    let mut rem = n;
    for &(div, unit) in scales {
        if rem >= div {
            let q = rem / div;
            rem %= div;
            out.push_str(&ja_under_10000(q));
            out.push_str(unit);
        }
    }
    if rem > 0 {
        out.push_str(&ja_under_10000(rem));
    }
    out
}

pub fn ja_decimal_to_words(raw: &str) -> String {
    format_dot_decimal(raw, "マイナス", "点", &JA_DIGITS, "", ja_int_to_words, false)
}

struct JaExtraRes {
    re_times: Regex,
    re_iso_date: Regex,
    re_currency_pre: Regex,
    re_currency_post: Regex,
    re_unit: Regex,
    re_range: Regex,
}

fn ja_extra_res() -> &'static JaExtraRes {
    static R: OnceLock<JaExtraRes> = OnceLock::new();
    R.get_or_init(|| {
        let ip = r"(?:\d{1,3}(?:,\d{3})+|\d+)";
        let num = format!(r"-?{ip}(?:\.\d+)?");
        JaExtraRes {
            re_times: Regex::new(r"(-?\d+(?:\.\d+)?)\s*×\s*").unwrap(),
            re_iso_date: Regex::new(r"(\d{4})[/-](\d{1,2})[/-](\d{1,2})").unwrap(),
            re_currency_pre: Regex::new(&format!(r"(¥|￥|\$|€|£)\s*({num})")).unwrap(),
            re_currency_post: Regex::new(&format!(r"({num})\s*円")).unwrap(),
            re_unit: Regex::new(&format!(
                r"({num})\s*(km/h|km²|cm²|cm³|m²|m³|km|kg|mg|ml|cm|mm)"
            ))
            .unwrap(),
            re_range: Regex::new(&format!(r"({ip}(?:\.\d+)?)\s*[-–—~〜]\s*({ip}(?:\.\d+)?)")).unwrap(),
        }
    })
}

pub fn normalize_ja(text: &str) -> String {
    let r = western_num_res();
    let ex = ja_extra_res();
    let s = normalize_unicode_minus(text);
    let s = normalize_web_files_versions(&s, &JA_HARD_TEXT);

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = ja_decimal_to_words(base);
        if neg {
            format!("{b}のマイナス{}乗", ja_int_to_words(exp))
        } else {
            format!("{b}の{}乗", ja_int_to_words(exp))
        }
    });
    let s = ex
        .re_times
        .replace_all(&s, |c: &Captures| format!("{}掛ける", ja_decimal_to_words(&c[1])))
        .into_owned();
    let s = replace_bounded(
        &ex.re_iso_date,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(|c| is_ascii_alnum_or_slash(c) || c == '-')
                && !next_char(src, end).is_some_and(|c| is_ascii_alnum_or_slash(c) || c == '-')
        },
        |c| {
            let mo: u32 = c[2].parse().unwrap_or(0);
            let dy: u32 = c[3].parse().unwrap_or(0);
            if (1..=12).contains(&mo) && (1..=31).contains(&dy) {
                format!(
                    "{}年{}月{}日",
                    ja_int_to_words(c[1].parse().unwrap_or(0)),
                    ja_int_to_words(mo as i128),
                    ja_int_to_words(dy as i128)
                )
            } else {
                c[0].to_string()
            }
        },
    );
    let s = normalize_codes_and_phones(&s, &JA_HARD_TEXT);
    let s = normalize_zero_padded_hyphen_codes(&s, &JA_HARD_TEXT);
    let s = replace_clock_times(&s, false, |hh, mm| {
        if mm == 0 {
            format!("{}時", ja_int_to_words(hh))
        } else {
            format!("{}時{}分", ja_int_to_words(hh), ja_int_to_words(mm))
        }
    });
    let s = replace_temp(&s, &r.re_temp, ja_decimal_to_words, "", "度", "華氏度");
    let s = replace_prefix_currency(
        &s,
        &ex.re_currency_pre,
        false,
        ja_decimal_to_words,
        "",
        |sym| match sym {
            "¥" | "￥" => "円",
            "$" => "ドル",
            "€" => "ユーロ",
            _ => "ポンド",
        },
    );
    let s = replace_bounded(
        &ex.re_currency_post,
        &s,
        |src, start, _| {
            !prev_char(src, start).is_some_and(|c| c.is_ascii_alphanumeric() || c == '.')
        },
        |c| format!("{}円", ja_decimal_to_words(&c[1])),
    );
    let s = replace_percent(&s, &r.re_pct, ja_decimal_to_words, "", "パーセント");
    let s = replace_units(&s, &ex.re_unit, false, ja_decimal_to_words, "", |u| match u {
        "km/h" => "キロメートル毎時",
        "km²" => "平方キロメートル",
        "cm²" => "平方センチメートル",
        "cm³" => "立方センチメートル",
        "m²" => "平方メートル",
        "m³" => "立方メートル",
        "km" => "キロメートル",
        "kg" => "キログラム",
        "mg" => "ミリグラム",
        "ml" => "ミリリットル",
        "cm" => "センチメートル",
        "mm" => "ミリメートル",
        other => other,
    });
    let s = replace_bounded(
        &ex.re_range,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(|c| is_ascii_alnum_or_slash(c) || c == '-')
                && !next_char(src, end).is_some_and(|c| is_ascii_alnum_or_slash(c) || c == '-')
        },
        |c| format!("{}から{}", ja_decimal_to_words(&c[1]), ja_decimal_to_words(&c[2])),
    );
    let s = replace_standalone_nums(&s, &r.re_num, false, ja_decimal_to_words);
    collapse_ws(&s)
}
