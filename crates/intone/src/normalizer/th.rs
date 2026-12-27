//! Thai (th) text normalizer.
//! Expects Thai digits (`๐-๙`) to have been mapped to ASCII by `mod.rs`.

use super::common::{
    collapse_ws, format_dot_decimal, is_ascii_alnum_or_slash, next_char,
    normalize_superscript_powers, normalize_unicode_minus, prev_char, replace_bounded,
    replace_percent, replace_prefix_currency, replace_standalone_nums, replace_temp, replace_units,
    western_num_res,
};
use super::hard_text::{format_dmy_date, normalize_hard_text_core, HardTextLang};
use regex::Regex;
use std::sync::OnceLock;

const TH_MONTHS: [&str; 13] = [
    "", "มกราคม", "กุมภาพันธ์", "มีนาคม", "เมษายน", "พฤษภาคม", "มิถุนายน",
    "กรกฎาคม", "สิงหาคม", "กันยายน", "ตุลาคม", "พฤศจิกายน", "ธันวาคม",
];

fn th_format_date(day: u32, month: u32, year: Option<i128>, prefix: &str) -> String {
    format_dmy_date(day, month, year, prefix, &TH_MONTHS, th_int_to_words)
}

const TH_HARD_TEXT: HardTextLang = HardTextLang {
    dot: "จุด",
    version_dot: "จุด",
    slash: "ทับ",
    at: "แอด",
    dash: "ขีด",
    underscore: "อันเดอร์สกอร์",
    colon: "โคลอน",
    plus: "บวก",
    number_word: "หมายเลข",
    digits: TH_DIGITS,
    letters: None,
    date_preps: &["วันที่"],
    phone_preps: &["โทร", "เบอร์", "หมายเลข"],
    int_to_words: th_int_to_words,
    format_date: th_format_date,
};

const TH_DIGITS: [&str; 10] = [
    "ศูนย์", "หนึ่ง", "สอง", "สาม", "สี่", "ห้า", "หก", "เจ็ด", "แปด", "เก้า",
];

fn th_under_million(n: i128, has_higher: bool) -> String {
    if n == 0 {
        return String::new();
    }
    let places: &[(i128, &str)] = &[
        (100_000, "แสน"),
        (10_000, "หมื่น"),
        (1_000, "พัน"),
        (100, "ร้อย"),
        (10, "สิบ"),
        (1, ""),
    ];
    let mut out = String::new();
    let mut rem = n;
    let mut emitted_higher = has_higher;
    for &(div, place) in places {
        let d = (rem / div) as usize;
        rem %= div;
        if d == 0 {
            continue;
        }
        if div == 10 {
            match d {
                1 => out.push_str("สิบ"),
                2 => out.push_str("ยี่สิบ"),
                _ => {
                    out.push_str(TH_DIGITS[d]);
                    out.push_str("สิบ");
                }
            }
        } else if div == 1 {
            if d == 1 && emitted_higher {
                out.push_str("เอ็ด");
            } else {
                out.push_str(TH_DIGITS[d]);
            }
        } else {
            out.push_str(TH_DIGITS[d]);
            out.push_str(place);
        }
        emitted_higher = true;
    }
    out
}

pub fn th_int_to_words(n: i128) -> String {
    if n == i128::MIN {
        return n.to_string();
    }
    if n < 0 {
        return format!("ลบ{}", th_int_to_words(-n));
    }
    if n == 0 {
        return "ศูนย์".to_string();
    }
    if n < 1_000_000 {
        return th_under_million(n, false);
    }
    let (q, r) = (n / 1_000_000, n % 1_000_000);
    let head = format!("{}ล้าน", th_int_to_words(q));
    if r == 0 {
        head
    } else {
        format!("{head}{}", th_under_million(r, true))
    }
}

pub fn th_decimal_to_words(raw: &str) -> String {
    format_dot_decimal(raw, "ลบ", "จุด", &TH_DIGITS, "", th_int_to_words, false)
}

struct ThExtraRes {
    re_time: Regex,
    re_baht_pre: Regex,
    re_baht_post: Regex,
    re_currency_pre: Regex,
    re_range: Regex,
}

fn th_extra_res() -> &'static ThExtraRes {
    static R: OnceLock<ThExtraRes> = OnceLock::new();
    R.get_or_init(|| {
        let ip = r"(?:\d{1,3}(?:,\d{3})+|\d+)";
        let num = format!(r"-?{ip}(?:\.\d+)?");
        ThExtraRes {
            re_time: Regex::new(r"(\d{1,2}):(\d{2})(?:\s*น\.)?").unwrap(),
            re_baht_pre: Regex::new(&format!(r"฿\s*({ip})(?:\.(\d{{2}}))?")).unwrap(),
            re_baht_post: Regex::new(&format!(r"({ip})(?:\.(\d{{2}}))?\s*บาท")).unwrap(),
            re_currency_pre: Regex::new(&format!(r"(\$|€|£|¥)\s*({num})")).unwrap(),
            re_range: Regex::new(&format!(r"({ip}(?:\.\d+)?)\s*[-–—~]\s*({ip}(?:\.\d+)?)")).unwrap(),
        }
    })
}

fn th_baht(int_raw: &str, satang_opt: Option<&str>) -> String {
    let n: i128 = int_raw.replace(',', "").parse().unwrap_or(0);
    if let Some(st_s) = satang_opt {
        let st: i128 = st_s.parse().unwrap_or(0);
        if st > 0 {
            if n == 0 {
                return format!("{}สตางค์", th_int_to_words(st));
            }
            return format!("{}บาท{}สตางค์", th_int_to_words(n), th_int_to_words(st));
        }
    }
    format!("{}บาท", th_int_to_words(n))
}

pub fn normalize_th(text: &str) -> String {
    let r = western_num_res();
    let ex = th_extra_res();
    let s = normalize_unicode_minus(text);
    let s = normalize_hard_text_core(&s, &TH_HARD_TEXT);

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = th_decimal_to_words(base);
        if neg {
            format!("{b}ยกกำลังลบ{}", th_int_to_words(exp))
        } else {
            format!("{b}ยกกำลัง{}", th_int_to_words(exp))
        }
    });
    // Times (14:30 น. / 14:30)
    let s = replace_bounded(
        &ex.re_time,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(|c| c.is_ascii_alphanumeric() || c == ':')
                && !next_char(src, end).is_some_and(|c| c.is_ascii_alphanumeric() || c == ':')
        },
        |c| {
            let hh: i128 = c[1].parse().unwrap_or(99);
            let mm: i128 = c[2].parse().unwrap_or(99);
            if (0..=23).contains(&hh) && (0..=59).contains(&mm) {
                if mm == 0 {
                    format!("{}นาฬิกา", th_int_to_words(hh))
                } else {
                    format!("{}นาฬิกา{}นาที", th_int_to_words(hh), th_int_to_words(mm))
                }
            } else {
                c[0].to_string()
            }
        },
    );
    let s = replace_temp(
        &s,
        &r.re_temp,
        th_decimal_to_words,
        "",
        "องศาเซลเซียส",
        "องศาฟาเรนไฮต์",
    );
    let s = replace_bounded(
        &ex.re_baht_pre,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(is_ascii_alnum_or_slash)
                && !next_char(src, end).is_some_and(is_ascii_alnum_or_slash)
        },
        |c| th_baht(&c[1], c.get(2).map(|m| m.as_str())),
    );
    let s = replace_bounded(
        &ex.re_baht_post,
        &s,
        |src, start, _| {
            !prev_char(src, start).is_some_and(|c| c.is_ascii_alphanumeric() || c == '.')
        },
        |c| th_baht(&c[1], c.get(2).map(|m| m.as_str())),
    );
    let s = replace_prefix_currency(
        &s,
        &ex.re_currency_pre,
        false,
        th_decimal_to_words,
        "",
        |sym| match sym {
            "$" => "ดอลลาร์",
            "€" => "ยูโร",
            "£" => "ปอนด์",
            _ => "เยน",
        },
    );
    let s = replace_percent(&s, &r.re_pct, th_decimal_to_words, "", "เปอร์เซ็นต์");
    let s = replace_units(&s, &r.re_unit, false, th_decimal_to_words, "", |u| match u {
        "km/h" => "กิโลเมตรต่อชั่วโมง",
        "m²" => "ตารางเมตร",
        "m³" => "ลูกบาศก์เมตร",
        "km" => "กิโลเมตร",
        "kg" => "กิโลกรัม",
        "mg" => "มิลลิกรัม",
        "ml" => "มิลลิลิตร",
        "cm" => "เซนติเมตร",
        "mm" => "มิลลิเมตร",
        other => other,
    });
    let s = replace_bounded(
        &ex.re_range,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(|c| is_ascii_alnum_or_slash(c) || c == '-')
                && !next_char(src, end).is_some_and(|c| is_ascii_alnum_or_slash(c) || c == '-')
        },
        |c| format!("{}ถึง{}", th_decimal_to_words(&c[1]), th_decimal_to_words(&c[2])),
    );
    let s = replace_standalone_nums(&s, &r.re_num, false, th_decimal_to_words);
    collapse_ws(&s)
}
