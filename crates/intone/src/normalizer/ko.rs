//! Korean (ko) text normalizer.
//! Covers Sino-Korean cardinals/decimals/dates/currencies/units, Native Korean
//! hours and counters, irregular month names (유월/시월), and superscript powers.

use super::common::{
    collapse_ws, digits_to_words, format_dot_decimal, normalize_superscript_powers,
    normalize_unicode_minus, prev_char, replace_bounded, replace_clock_times, replace_percent,
    replace_prefix_currency, replace_standalone_nums, replace_units, western_num_res,
};
use super::hard_text::{normalize_hard_text_core, HardTextLang};
use regex::{Captures, Regex};
use std::sync::OnceLock;

fn ko_format_date(day: u32, month: u32, year: Option<i128>, _prefix: &str) -> String {
    let mw = match month {
        6 => "유월".to_string(),
        10 => "시월".to_string(),
        m => format!("{}월", ko_int_to_words(m as i128)),
    };
    let dw = format!("{}일", ko_int_to_words(day as i128));
    match year {
        Some(y) => format!("{}년 {mw} {dw}", ko_int_to_words(y)),
        None => format!("{mw} {dw}"),
    }
}

const KO_HARD_TEXT: HardTextLang = HardTextLang {
    dot: "점",
    version_dot: "점",
    slash: "슬래시",
    at: "골뱅이",
    dash: "하이픈",
    underscore: "언더스코어",
    colon: "콜론",
    plus: "플러스",
    number_word: "번호",
    digits: KO_SINO,
    letters: None,
    date_preps: &[],
    phone_preps: &["전화", "번호"],
    int_to_words: ko_int_to_words,
    format_date: ko_format_date,
};

const KO_SINO: [&str; 10] = ["영", "일", "이", "삼", "사", "오", "육", "칠", "팔", "구"];
const KO_NATIVE_DET: [&str; 10] = [
    "", "한", "두", "세", "네", "다섯", "여섯", "일곱", "여덟", "아홉",
];
const KO_NATIVE_TENS: [&str; 10] = [
    "", "열", "스물", "서른", "마흔", "쉰", "예순", "일흔", "여든", "아흔",
];

fn ko_sino_under_10000(n: i128) -> String {
    let mut out = String::new();
    let places: &[(i128, &str)] = &[(1000, "천"), (100, "백"), (10, "십")];
    let mut rem = n;
    for &(div, unit) in places {
        let d = rem / div;
        rem %= div;
        if d > 0 {
            if d > 1 {
                out.push_str(KO_SINO[d as usize]);
            }
            out.push_str(unit);
        }
    }
    if rem > 0 {
        out.push_str(KO_SINO[rem as usize]);
    }
    out
}

pub fn ko_int_to_words(n: i128) -> String {
    if n == i128::MIN {
        return n.to_string();
    }
    if n < 0 {
        return format!("마이너스 {}", ko_int_to_words(-n));
    }
    if n == 0 {
        return "영".to_string();
    }
    if n >= 10_000_000_000_000_000 {
        return digits_to_words(&n.to_string(), &KO_SINO, "");
    }
    let scales: &[(i128, &str, bool)] = &[
        (1_000_000_000_000, "조", true),
        (100_000_000, "억", true),
        (10_000, "만", false),
    ];
    let mut out = String::new();
    let mut rem = n;
    for &(div, unit, keep_one) in scales {
        if rem >= div {
            let q = rem / div;
            rem %= div;
            if q > 1 || keep_one || !out.is_empty() {
                out.push_str(&ko_sino_under_10000(q));
            }
            out.push_str(unit);
        }
    }
    if rem > 0 {
        out.push_str(&ko_sino_under_10000(rem));
    }
    out
}

fn ko_native_det(n: i128) -> String {
    if !(1..=99).contains(&n) {
        return ko_int_to_words(n);
    }
    if n == 20 {
        return "스무".to_string();
    }
    let (t, u) = ((n / 10) as usize, (n % 10) as usize);
    if t == 0 {
        KO_NATIVE_DET[u].to_string()
    } else if u == 0 {
        KO_NATIVE_TENS[t].to_string()
    } else {
        format!("{}{}", KO_NATIVE_TENS[t], KO_NATIVE_DET[u])
    }
}

pub fn ko_decimal_to_words(raw: &str) -> String {
    format_dot_decimal(raw, "마이너스 ", " 점 ", &KO_SINO, "", ko_int_to_words, false)
}

struct KoExtraRes {
    re_times: Regex,
    re_month: Regex,
    re_currency_pre: Regex,
    re_won_post: Regex,
    re_native_clf: Regex,
}

fn ko_extra_res() -> &'static KoExtraRes {
    static R: OnceLock<KoExtraRes> = OnceLock::new();
    R.get_or_init(|| {
        let ip = r"(?:\d{1,3}(?:,\d{3})+|\d+)";
        let num = format!(r"-?{ip}(?:\.\d+)?");
        KoExtraRes {
            re_times: Regex::new(r"(-?\d+(?:\.\d+)?)\s*×\s*").unwrap(),
            re_month: Regex::new(r"(\d{1,2})월").unwrap(),
            re_currency_pre: Regex::new(&format!(r"(₩|\$|€|£|¥)\s*({num})")).unwrap(),
            re_won_post: Regex::new(&format!(r"({ip})\s*원")).unwrap(),
            re_native_clf: Regex::new(r"(\d{1,2})\s*(개|명|번|살|시간|마리|권|병|잔|대|벌)").unwrap(),
        }
    })
}

pub fn normalize_ko(text: &str) -> String {
    let r = western_num_res();
    let ex = ko_extra_res();
    let s = normalize_unicode_minus(text);
    let s = normalize_hard_text_core(&s, &KO_HARD_TEXT);

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = ko_decimal_to_words(base);
        if neg {
            format!("{b}의 마이너스 {}제곱", ko_int_to_words(exp))
        } else {
            format!("{b}의 {}제곱", ko_int_to_words(exp))
        }
    });
    let s = ex
        .re_times
        .replace_all(&s, |c: &Captures| format!("{} 곱하기 ", ko_decimal_to_words(&c[1])))
        .into_owned();
    let s = replace_bounded(
        &ex.re_month,
        &s,
        |src, start, _| !prev_char(src, start).is_some_and(|c| c.is_ascii_alphanumeric()),
        |c| {
            let m: i128 = c[1].parse().unwrap_or(0);
            match m {
                6 => "유월".to_string(),
                10 => "시월".to_string(),
                1..=12 => format!("{}월", ko_int_to_words(m)),
                _ => c[0].to_string(),
            }
        },
    );
    let s = replace_clock_times(&s, false, |hh, mm| {
        let hw = if hh == 0 {
            "영".to_string()
        } else {
            ko_native_det(hh)
        };
        if mm == 0 {
            format!("{hw} 시")
        } else {
            format!("{hw} 시 {} 분", ko_int_to_words(mm))
        }
    });
    // Temperatures (-5°C -> 영하 오 도, 25°C -> 이십오 도)
    let s = r
        .re_temp
        .replace_all(&s, |c: &Captures| {
            let raw = &c[1];
            let scale = if matches!(&c[2], "°F" | "℉") { "화씨 " } else { "" };
            if let Some(pos) = raw.strip_prefix('-') {
                format!("{scale}영하 {} 도", ko_decimal_to_words(pos))
            } else {
                format!("{scale}{} 도", ko_decimal_to_words(raw))
            }
        })
        .into_owned();
    let s = replace_prefix_currency(
        &s,
        &ex.re_currency_pre,
        false,
        ko_decimal_to_words,
        " ",
        |sym| match sym {
            "₩" => "원",
            "$" => "달러",
            "€" => "유로",
            "£" => "파운드",
            _ => "엔",
        },
    );
    let s = replace_bounded(
        &ex.re_won_post,
        &s,
        |src, start, _| !prev_char(src, start).is_some_and(|c| c.is_ascii_alphanumeric()),
        |c| format!("{} 원", ko_int_to_words(c[1].replace(',', "").parse().unwrap_or(0))),
    );
    let s = replace_percent(&s, &r.re_pct, ko_decimal_to_words, " ", "퍼센트");
    let s = replace_units(&s, &r.re_unit, false, ko_decimal_to_words, " ", |u| match u {
        "km/h" => "킬로미터 매시",
        "m²" => "제곱미터",
        "m³" => "세제곱미터",
        "km" => "킬로미터",
        "kg" => "킬로그램",
        "mg" => "밀리그램",
        "ml" => "밀리리터",
        "cm" => "센티미터",
        "mm" => "밀리미터",
        other => other,
    });
    let s = replace_bounded(
        &ex.re_native_clf,
        &s,
        |src, start, _| {
            !prev_char(src, start).is_some_and(|c| c.is_ascii_alphanumeric() || c == '.')
        },
        |c| {
            let n: i128 = c[1].parse().unwrap_or(0);
            let nw = if (1..=99).contains(&n) {
                ko_native_det(n)
            } else {
                ko_int_to_words(n)
            };
            format!("{nw} {}", &c[2])
        },
    );
    let s = replace_standalone_nums(&s, &r.re_num, false, ko_decimal_to_words);
    collapse_ws(&s)
}
