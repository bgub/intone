//! Vietnamese (vi) text normalizer.
//! Implements authentic spoken Vietnamese number rules (`mười`/`mươi`, `mốt`, `lăm`, `linh`, `không trăm`).

use super::common::{
    collapse_ws, digits_to_words, euro_dot_num_res, format_euro_decimal, is_latin_alnum_or_slash,
    normalize_superscript_powers, normalize_unicode_minus, prev_char, replace_bounded,
    replace_clock_times, replace_percent, replace_prefix_currency, replace_standalone_nums,
    replace_units,
};
use super::hard_text::{normalize_hard_text_core, HardTextLang};
use regex::Regex;
use std::sync::OnceLock;

const VI_MONTHS: [&str; 13] = [
    "", "tháng một", "tháng hai", "tháng ba", "tháng tư", "tháng năm", "tháng sáu", "tháng bảy",
    "tháng tám", "tháng chín", "tháng mười", "tháng mười một", "tháng mười hai",
];

fn vi_format_date(day: u32, month: u32, year: Option<i128>, prefix: &str) -> String {
    let mname = VI_MONTHS.get(month as usize).copied().unwrap_or("");
    let dw = vi_int_to_words(day as i128);
    let lead = if prefix.trim_end().to_lowercase().ends_with("ngày") {
        ""
    } else {
        "ngày "
    };
    match year {
        Some(y) => format!("{lead}{dw} {mname} năm {}", vi_int_to_words(y)),
        None => format!("{lead}{dw} {mname}"),
    }
}

fn vi_hard_cfg() -> &'static HardTextLang {
    static CFG: OnceLock<HardTextLang> = OnceLock::new();
    CFG.get_or_init(|| HardTextLang {
        dot: "chấm",
        version_dot: "chấm",
        slash: "gạch chéo",
        at: "a còng",
        dash: "gạch ngang",
        underscore: "gạch dưới",
        colon: "hai chấm",
        plus: "cộng",
        number_word: "số",
        digits: VI_DIGITS,
        letters: None,
        date_preps: &["ngày", "từ", "đến", "trước"],
        phone_preps: &["gọi", "điện thoại", "số"],
        int_to_words: vi_int_to_words,
        format_date: vi_format_date,
    })
}

const VI_DIGITS: [&str; 10] = [
    "không", "một", "hai", "ba", "bốn", "năm", "sáu", "bảy", "tám", "chín",
];

fn vi_under_1000(n: i128, full_hundreds: bool) -> String {
    let h = (n / 100) as usize;
    let t = ((n % 100) / 10) as usize;
    let u = (n % 10) as usize;
    let mut parts: Vec<&str> = Vec::new();
    if h > 0 || full_hundreds {
        parts.push(VI_DIGITS[h]);
        parts.push("trăm");
    }
    if t == 0 {
        if u > 0 {
            if !parts.is_empty() {
                parts.push("linh");
            }
            parts.push(VI_DIGITS[u]);
        } else if parts.is_empty() {
            parts.push("không");
        }
    } else if t == 1 {
        parts.push("mười");
        match u {
            0 => {}
            5 => parts.push("lăm"),
            _ => parts.push(VI_DIGITS[u]),
        }
    } else {
        parts.push(VI_DIGITS[t]);
        parts.push("mươi");
        match u {
            0 => {}
            1 => parts.push("mốt"),
            5 => parts.push("lăm"),
            _ => parts.push(VI_DIGITS[u]),
        }
    }
    parts.join(" ")
}

pub fn vi_int_to_words(n: i128) -> String {
    if n == i128::MIN {
        return n.to_string();
    }
    if n < 0 {
        return format!("âm {}", vi_int_to_words(-n));
    }
    if n < 1000 {
        return vi_under_1000(n, false);
    }
    if n >= 1_000_000_000_000 {
        return digits_to_words(&n.to_string(), &VI_DIGITS, " ");
    }
    let scales: &[(i128, &str)] = &[
        (1_000_000_000, "tỷ"),
        (1_000_000, "triệu"),
        (1_000, "nghìn"),
    ];
    let mut parts: Vec<String> = Vec::new();
    let mut rem = n;
    for &(div, label) in scales {
        if rem >= div {
            let q = rem / div;
            rem %= div;
            let full = !parts.is_empty();
            parts.push(format!("{} {label}", vi_under_1000(q, full)));
        }
    }
    if rem > 0 {
        parts.push(vi_under_1000(rem, !parts.is_empty()));
    }
    parts.join(" ")
}

pub fn vi_decimal_to_words(num_s: &str) -> String {
    format_euro_decimal(num_s, "không", "âm", "phẩy", &VI_DIGITS, vi_int_to_words, true)
}

struct ViCurRes {
    re_currency_post: Regex,
    re_currency_pre: Regex,
}

fn vi_cur_res() -> &'static ViCurRes {
    static R: OnceLock<ViCurRes> = OnceLock::new();
    R.get_or_init(|| {
        let ip = r"(?:\d{1,3}(?:\.\d{3})+|\d+)";
        ViCurRes {
            re_currency_post: Regex::new(&format!(r"(-?{ip}(?:,\d+)?)\s*(₫|đ\b|VND\b)")).unwrap(),
            re_currency_pre: Regex::new(&format!(r"(\$|€|£)\s*(-?{ip}(?:[,.]\d+)?)")).unwrap(),
        }
    })
}

pub fn normalize_vi(text: &str) -> String {
    let r = euro_dot_num_res();
    let cur = vi_cur_res();
    let s = normalize_unicode_minus(text);
    let s = normalize_hard_text_core(&s, vi_hard_cfg());

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = vi_decimal_to_words(base);
        if neg {
            format!("{b} mũ âm {}", vi_int_to_words(exp))
        } else {
            format!("{b} mũ {}", vi_int_to_words(exp))
        }
    });
    let s = replace_clock_times(&s, true, |hh, mm| {
        if mm == 0 {
            format!("{} giờ", vi_int_to_words(hh))
        } else {
            format!("{} giờ {} phút", vi_int_to_words(hh), vi_int_to_words(mm))
        }
    });
    let s = replace_bounded(
        &cur.re_currency_post,
        &s,
        |src, start, _| !prev_char(src, start).is_some_and(is_latin_alnum_or_slash),
        |c| format!("{} đồng", vi_decimal_to_words(&c[1])),
    );
    let s = replace_prefix_currency(
        &s,
        &cur.re_currency_pre,
        true,
        vi_decimal_to_words,
        " ",
        |sym| match sym {
            "$" => "đô la",
            "€" => "euro",
            _ => "bảng Anh",
        },
    );
    let s = replace_percent(&s, &r.re_pct, vi_decimal_to_words, " ", "phần trăm");
    let s = replace_units(&s, &r.re_unit, true, vi_decimal_to_words, " ", |u| match u {
        "km/h" => "kilômét trên giờ",
        "°C" | "℃" => "độ C",
        "°F" => "độ F",
        "°" => "độ",
        "m²" => "mét vuông",
        "m³" => "mét khối",
        "km" => "kilômét",
        "kg" => "kilôgam",
        "mg" => "miligam",
        "ml" => "mililít",
        "cm" => "xentimét",
        "mm" => "milimét",
        "GB" => "gigabyte",
        "MB" => "megabyte",
        other => other,
    });
    let s = replace_standalone_nums(&s, &r.re_num, true, vi_decimal_to_words);
    collapse_ws(&s)
}
