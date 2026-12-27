//! Indonesian (id) text normalizer.

use super::common::{
    collapse_ws, digits_to_words, euro_dot_num_res, format_euro_decimal,
    normalize_superscript_powers, normalize_unicode_minus, replace_clock_times, replace_percent,
    replace_prefix_currency, replace_standalone_nums, replace_units,
};
use super::hard_text::{format_dmy_date, normalize_hard_text_core, HardTextLang};
use regex::{Captures, Regex};
use std::sync::OnceLock;

const ID_MONTHS: [&str; 13] = [
    "", "Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September",
    "Oktober", "November", "Desember",
];

fn id_format_date(day: u32, month: u32, year: Option<i128>, prefix: &str) -> String {
    format_dmy_date(day, month, year, prefix, &ID_MONTHS, id_int_to_words)
}

fn id_hard_cfg() -> &'static HardTextLang {
    static CFG: OnceLock<HardTextLang> = OnceLock::new();
    CFG.get_or_init(|| HardTextLang {
        dot: "titik",
        version_dot: "titik",
        slash: "garis miring",
        at: "et",
        dash: "strip",
        underscore: "garis bawah",
        colon: "titik dua",
        plus: "plus",
        number_word: "nomor",
        digits: ["nol", "satu", "dua", "tiga", "empat", "lima", "enam", "tujuh", "delapan", "sembilan"],
        letters: None,
        date_preps: &["tanggal", "pada", "dari", "hingga", "sampai"],
        phone_preps: &["hubungi", "telepon", "tel", "nomor"],
        int_to_words: id_int_to_words,
        format_date: id_format_date,
    })
}

const ID_ONES: [&str; 12] = [
    "nol", "satu", "dua", "tiga", "empat", "lima", "enam", "tujuh", "delapan", "sembilan",
    "sepuluh", "sebelas",
];

fn id_under_1000(n: i128) -> String {
    if n < 12 {
        return ID_ONES[n as usize].to_string();
    }
    if n < 20 {
        return format!("{} belas", ID_ONES[(n - 10) as usize]);
    }
    if n < 100 {
        let (q, r) = ((n / 10) as usize, (n % 10) as usize);
        return if r == 0 {
            format!("{} puluh", ID_ONES[q])
        } else {
            format!("{} puluh {}", ID_ONES[q], ID_ONES[r])
        };
    }
    let (h, rem) = ((n / 100) as usize, n % 100);
    let head = if h == 1 {
        "seratus".to_string()
    } else {
        format!("{} ratus", ID_ONES[h])
    };
    if rem == 0 {
        head
    } else {
        format!("{head} {}", id_under_1000(rem))
    }
}

pub fn id_int_to_words(n: i128) -> String {
    if n == i128::MIN {
        return n.to_string();
    }
    if n < 0 {
        return format!("minus {}", id_int_to_words(-n));
    }
    if n < 1000 {
        return id_under_1000(n);
    }
    if n >= 1_000_000_000_000_000 {
        return digits_to_words(&n.to_string(), &ID_ONES[..10], " ");
    }
    let scales: &[(i128, &str, bool)] = &[
        (1_000_000_000_000, "triliun", true),
        (1_000_000_000, "miliar", true),
        (1_000_000, "juta", true),
        (1_000, "ribu", false),
    ];
    let mut parts: Vec<String> = Vec::new();
    let mut rem = n;
    for &(div, label, keep_one) in scales {
        if rem >= div {
            let q = rem / div;
            rem %= div;
            if q == 1 && !keep_one && parts.is_empty() {
                parts.push("seribu".to_string());
            } else {
                parts.push(format!("{} {label}", id_under_1000(q)));
            }
        }
    }
    if rem > 0 {
        parts.push(id_under_1000(rem));
    }
    parts.join(" ")
}

pub fn id_decimal_to_words(num_s: &str) -> String {
    format_euro_decimal(num_s, "nol", "minus", "koma", &ID_ONES[..10], id_int_to_words, false)
}

struct IdExtraRes {
    re_rp: Regex,
    re_currency_pre: Regex,
    re_unit: Regex,
}

fn id_extra_res() -> &'static IdExtraRes {
    static R: OnceLock<IdExtraRes> = OnceLock::new();
    R.get_or_init(|| {
        let ip = r"(?:\d{1,3}(?:\.\d{3})+|\d+)";
        IdExtraRes {
            re_rp: Regex::new(&format!(r"\bRp\.?\s*(-?{ip}(?:,\d+)?)")).unwrap(),
            re_currency_pre: Regex::new(&format!(r"(\$|€|£)\s*(-?{ip}(?:[,.]\d+)?)")).unwrap(),
            re_unit: Regex::new(&format!(
                r"(-?{ip}(?:[,.]\d+)?)\s*(km/h|km/jam|°C|℃|°F|°|m²|m³|km|kg|mg|ml|cm|mm|GB|MB)"
            ))
            .unwrap(),
        }
    })
}

pub fn normalize_id(text: &str) -> String {
    let r = euro_dot_num_res();
    let ex = id_extra_res();
    let s = normalize_unicode_minus(text);
    let s = normalize_hard_text_core(&s, id_hard_cfg());

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = id_decimal_to_words(base);
        if neg {
            format!("{b} pangkat minus {}", id_int_to_words(exp))
        } else {
            format!("{b} pangkat {}", id_int_to_words(exp))
        }
    });
    let s = replace_clock_times(&s, true, |hh, mm| {
        if mm == 0 {
            id_int_to_words(hh)
        } else {
            format!("{} {}", id_int_to_words(hh), id_int_to_words(mm))
        }
    });
    let s = ex
        .re_rp
        .replace_all(&s, |c: &Captures| format!("{} rupiah", id_decimal_to_words(&c[1])))
        .into_owned();
    let s = replace_prefix_currency(
        &s,
        &ex.re_currency_pre,
        true,
        id_decimal_to_words,
        " ",
        |sym| match sym {
            "$" => "dolar",
            "€" => "euro",
            _ => "pound",
        },
    );
    let s = replace_percent(&s, &r.re_pct, id_decimal_to_words, " ", "persen");
    let s = replace_units(&s, &ex.re_unit, true, id_decimal_to_words, " ", |u| match u {
        "km/h" | "km/jam" => "kilometer per jam",
        "°C" | "℃" => "derajat Celsius",
        "°F" => "derajat Fahrenheit",
        "°" => "derajat",
        "m²" => "meter persegi",
        "m³" => "meter kubik",
        "km" => "kilometer",
        "kg" => "kilogram",
        "mg" => "miligram",
        "ml" => "mililiter",
        "cm" => "sentimeter",
        "mm" => "milimeter",
        "GB" => "gigabita",
        "MB" => "megabita",
        other => other,
    });
    let s = replace_standalone_nums(&s, &r.re_num, true, id_decimal_to_words);
    collapse_ws(&s)
}
