//! Ukrainian (uk) text normalizer.

use super::common::{
    collapse_ws, east_slavic_plural, euro_space_num_res, format_slavic_ordinal_date, next_char,
    normalize_superscript_powers, normalize_unicode_minus, parse_cents, prev_char,
    replace_bounded, replace_clock_times, replace_prep_declined_nums, replace_slavic_day_month,
    replace_standalone_nums, split_euro_num, strip_dot_space_seps, EastSlavicNumbers, SlavicCase,
    SlavicCaseTable, SlavicDeclension, SlavicGender,
};
use super::hard_text::{normalize_hard_text_core, HardTextLang};
use regex::{Captures, Regex};
use std::sync::OnceLock;

const UK_MONTHS: [&str; 13] = [
    "", "січня", "лютого", "березня", "квітня", "травня", "червня", "липня", "серпня", "вересня",
    "жовтня", "листопада", "грудня",
];

const UK_DAYS_GEN: [&str; 32] = [
    "", "першого", "другого", "третього", "четвертого", "п'ятого", "шостого", "сьомого",
    "восьмого", "дев'ятого", "десятого", "одинадцятого", "дванадцятого", "тринадцятого",
    "чотирнадцятого", "п'ятнадцятого", "шістнадцятого", "сімнадцятого", "вісімнадцятого",
    "дев'ятнадцятого", "двадцятого", "двадцять першого", "двадцять другого", "двадцять третього",
    "двадцять четвертого", "двадцять п'ятого", "двадцять шостого", "двадцять сьомого",
    "двадцять восьмого", "двадцять дев'ятого", "тридцятого", "тридцять першого",
];

const UK_GEN: SlavicCaseTable = SlavicCaseTable {
    ones: [
        "нуля", "одного", "двох", "трьох", "чотирьох", "п'яти", "шести", "семи", "восьми",
        "дев'яти", "десяти", "одинадцяти", "дванадцяти", "тринадцяти", "чотирнадцяти",
        "п'ятнадцяти", "шістнадцяти", "сімнадцяти", "вісімнадцяти", "дев'ятнадцяти",
    ],
    tens: [
        "", "десяти", "двадцяти", "тридцяти", "сорока", "п'ятдесяти", "шістдесяти", "сімдесяти",
        "вісімдесяти", "дев'яноста",
    ],
    hundreds: [
        "", "ста", "двохсот", "трьохсот", "чотирьохсот", "п'ятисот", "шестисот", "семисот",
        "восьмисот", "дев'ятисот",
    ],
    thousand: ("тисячі", "тисяч"),
    million: ("мільйона", "мільйонів"),
};

const UK_DAT: SlavicCaseTable = SlavicCaseTable {
    ones: [
        "нулю", "одному", "двом", "трьом", "чотирьом", "п'яти", "шести", "семи", "восьми",
        "дев'яти", "десяти", "одинадцяти", "дванадцяти", "тринадцяти", "чотирнадцяти",
        "п'ятнадцяти", "шістнадцяти", "сімнадцяти", "вісімнадцяти", "дев'ятнадцяти",
    ],
    tens: UK_GEN.tens,
    hundreds: [
        "", "ста", "двомстам", "трьомстам", "чотирьомстам", "п'ятистам", "шестистам", "семистам",
        "восьмистам", "дев'ятистам",
    ],
    thousand: ("тисячі", "тисячам"),
    million: ("мільйону", "мільйонам"),
};

const UK_INS: SlavicCaseTable = SlavicCaseTable {
    ones: [
        "нулем", "одним", "двома", "трьома", "чотирма", "п'ятьма", "шістьма", "сімома", "вісьмома",
        "дев'ятьма", "десятьма", "одинадцятьма", "дванадцятьма", "тринадцятьма", "чотирнадцятьма",
        "п'ятнадцятьма", "шістнадцятьма", "сімнадцятьма", "вісімнадцятьма", "дев'ятнадцятьма",
    ],
    tens: [
        "", "десятьма", "двадцятьма", "тридцятьма", "сорока", "п'ятдесятьма", "шістдесятьма",
        "сімдесятьма", "вісімдесятьма", "дев'яноста",
    ],
    hundreds: [
        "", "ста", "двомастами", "трьомастами", "чотирмастами", "п'ятьмастами", "шістьмастами",
        "сімомастами", "вісьмомастами", "дев'ятьмастами",
    ],
    thousand: ("тисячею", "тисячами"),
    million: ("мільйоном", "мільйонами"),
};

const UK_DECL: SlavicDeclension = SlavicDeclension {
    gen: UK_GEN,
    dat: UK_DAT,
    ins: UK_INS,
};

fn uk_format_date(day: u32, month: u32, year: Option<i128>, _prefix: &str) -> String {
    format_slavic_ordinal_date(day, month, year, &UK_DAYS_GEN, &UK_MONTHS, uk_int_to_words)
}

fn uk_hard_cfg() -> &'static HardTextLang {
    static CFG: OnceLock<HardTextLang> = OnceLock::new();
    CFG.get_or_init(|| HardTextLang {
        dot: "крапка",
        version_dot: "крапка",
        slash: "слеш",
        at: "равлик",
        dash: "дефіс",
        underscore: "підкреслення",
        colon: "двокрапка",
        plus: "плюс",
        number_word: "номер",
        digits: ["нуль", "один", "два", "три", "чотири", "п'ять", "шість", "сім", "вісім", "дев'ять"],
        letters: None,
        date_preps: &["від", "до", "з", "по", "на"],
        phone_preps: &["дзвоніть", "тел", "телефон", "номер"],
        int_to_words: uk_int_to_words,
        format_date: uk_format_date,
    })
}

const UK_NUM: EastSlavicNumbers = EastSlavicNumbers {
    ones_m: [
        "нуль", "один", "два", "три", "чотири", "п'ять", "шість", "сім", "вісім", "дев'ять",
        "десять", "одинадцять", "дванадцять", "тринадцять", "чотирнадцять", "п'ятнадцять",
        "шістнадцять", "сімнадцять", "вісімнадцять", "дев'ятнадцять",
    ],
    fem_one: "одна",
    fem_two: "дві",
    tens: [
        "", "десять", "двадцять", "тридцять", "сорок", "п'ятдесят", "шістдесят", "сімдесят",
        "вісімдесят", "дев'яносто",
    ],
    hundreds: [
        "", "сто", "двісті", "триста", "чотириста", "п'ятсот", "шістсот", "сімсот", "вісімсот",
        "дев'ятсот",
    ],
    minus: "мінус",
    scales: [
        (1_000_000_000, SlavicGender::Masc, "мільярд", "мільярди", "мільярдів"),
        (1_000_000, SlavicGender::Masc, "мільйон", "мільйони", "мільйонів"),
        (1_000, SlavicGender::Fem, "тисяча", "тисячі", "тисяч"),
    ],
    whole_sg: "ціла",
    whole_pl: "цілих",
    tenth: ("десята", "десятих"),
    hundredth: ("сота", "сотих"),
    thousandth: ("тисячна", "тисячних"),
    comma_word: "кома",
};

pub fn uk_int_to_words(n: i128) -> String {
    UK_NUM.int_gender(n, SlavicGender::Masc)
}

pub fn uk_decimal_to_words(num_s: &str) -> String {
    UK_NUM.decimal(num_s)
}

fn uk_unit(sym: &str) -> Option<(SlavicGender, &'static str, &'static str, &'static str, &'static str)> {
    use SlavicGender::Masc;
    Some(match sym {
        "км/год" | "km/h" => (Masc, "кілометр на годину", "кілометри на годину", "кілометрів на годину", "кілометра на годину"),
        "°C" | "℃" => (Masc, "градус Цельсія", "градуси Цельсія", "градусів Цельсія", "градуса Цельсія"),
        "°F" => (Masc, "градус Фаренгейта", "градуси Фаренгейта", "градусів Фаренгейта", "градуса Фаренгейта"),
        "м²" | "m²" => (Masc, "квадратний метр", "квадратних метри", "квадратних метрів", "квадратного метра"),
        "м³" | "m³" => (Masc, "кубічний метр", "кубічних метри", "кубічних метрів", "кубічного метра"),
        "км" | "km" => (Masc, "кілометр", "кілометри", "кілометрів", "кілометра"),
        "кг" | "kg" => (Masc, "кілограм", "кілограми", "кілограмів", "кілограма"),
        "см" => (Masc, "сантиметр", "сантиметри", "сантиметрів", "сантиметра"),
        "мм" => (Masc, "міліметр", "міліметри", "міліметрів", "міліметра"),
        "ГБ" | "GB" => (Masc, "гігабайт", "гігабайти", "гігабайтів", "гігабайта"),
        "МБ" | "MB" => (Masc, "мегабайт", "мегабайти", "мегабайтів", "мегабайта"),
        _ => return None,
    })
}

struct UkExtraRes {
    re_currency_post: Regex,
    re_currency_pre: Regex,
    re_unit: Regex,
    re_day_month: Regex,
    re_prep_num: Regex,
}

fn uk_extra_res() -> &'static UkExtraRes {
    static R: OnceLock<UkExtraRes> = OnceLock::new();
    R.get_or_init(|| {
        let ip = r"(?:\d{1,3}(?:[\u{00A0}\u{202F} ]\d{3})+|\d+)";
        UkExtraRes {
            re_currency_post: Regex::new(&format!(r"(-?{ip})(?:[,.](\d{{1,2}}))?\s*(₴|грн\.?|€|\$|£)")).unwrap(),
            re_currency_pre: Regex::new(&format!(r"(₴|\$|€|£)\s*(-?{ip})(?:[,.](\d{{1,2}}))?")).unwrap(),
            re_unit: Regex::new(&format!(
                r"(-?{ip}(?:[,.]\d+)?)\s*(км/год|km/h|°C|℃|°F|м²|m²|м³|m³|км|km|кг|kg|см|мм|ГБ|GB|МБ|MB)"
            ))
            .unwrap(),
            re_day_month: Regex::new(
                r"(?i)\b([1-9]|[12]\d|3[01])\s+(січня|лютого|березня|квітня|травня|червня|липня|серпня|вересня|жовтня|листопада|грудня)\b",
            )
            .unwrap(),
            re_prep_num: Regex::new(
                r"(?i)(без|від|до|біля|крім|після|серед|навколо|із|завдяки|всупереч|наперекір|між|перед|над)\s+(\d{1,9})\b",
            )
            .unwrap(),
        }
    })
}

fn uk_currency_words(sym: &str, neg: bool, int_raw: &str, frac_opt: Option<&str>) -> String {
    let n_int: i128 = strip_dot_space_seps(int_raw).parse().unwrap_or(0);
    let pref = if neg { "мінус " } else { "" };
    let (g, main_w, sub) = match sym {
        "₴" | "грн." | "грн" => (
            SlavicGender::Fem,
            east_slavic_plural(n_int, "гривня", "гривні", "гривень"),
            Some((SlavicGender::Fem, "копійка", "копійки", "копійок")),
        ),
        "$" => (
            SlavicGender::Masc,
            east_slavic_plural(n_int, "долар", "долари", "доларів"),
            Some((SlavicGender::Masc, "цент", "центи", "центів")),
        ),
        "€" => (
            SlavicGender::Masc,
            "євро",
            Some((SlavicGender::Masc, "цент", "центи", "центів")),
        ),
        _ => (
            SlavicGender::Masc,
            east_slavic_plural(n_int, "фунт", "фунти", "фунтів"),
            None,
        ),
    };
    if let Some(fp) = frac_opt {
        let cents = parse_cents(fp);
        if cents > 0 {
            if let Some((sg, s1, s2, s5)) = sub {
                let sw = east_slavic_plural(cents, s1, s2, s5);
                if n_int == 0 {
                    return format!("{pref}{} {sw}", UK_NUM.int_gender(cents, sg));
                }
                return format!(
                    "{pref}{} {main_w} {} {sw}",
                    UK_NUM.int_gender(n_int, g),
                    UK_NUM.int_gender(cents, sg)
                );
            }
        }
    }
    format!("{pref}{} {main_w}", UK_NUM.int_gender(n_int, g))
}

pub fn normalize_uk(text: &str) -> String {
    let r = euro_space_num_res();
    let ex = uk_extra_res();
    let s = normalize_unicode_minus(text);
    let s = normalize_hard_text_core(&s, uk_hard_cfg());

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = uk_decimal_to_words(base);
        if neg {
            format!("{b} у степені мінус {}", uk_int_to_words(exp))
        } else if exp == 2 {
            format!("{b} у квадраті")
        } else if exp == 3 {
            format!("{b} у кубі")
        } else {
            format!("{b} у степені {}", uk_int_to_words(exp))
        }
    });
    let s = replace_clock_times(&s, true, |hh, mm| {
        let hw = UK_NUM.int_gender(hh, SlavicGender::Fem);
        let hu = east_slavic_plural(hh, "година", "години", "годин");
        if mm == 0 {
            format!("{hw} {hu}")
        } else {
            let mw = UK_NUM.int_gender(mm, SlavicGender::Fem);
            let mu = east_slavic_plural(mm, "хвилина", "хвилини", "хвилин");
            format!("{hw} {hu} {mw} {mu}")
        }
    });
    let s = replace_bounded(
        &ex.re_currency_post,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(|c| c.is_alphanumeric() || c == '/')
                && !next_char(src, end).is_some_and(|c| c.is_alphabetic())
        },
        |c| {
            let raw = &c[1];
            uk_currency_words(
                &c[3],
                raw.starts_with('-'),
                raw.trim_start_matches('-'),
                c.get(2).map(|m| m.as_str()),
            )
        },
    );
    let s = replace_bounded(
        &ex.re_currency_pre,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(|c| c.is_alphanumeric() || c == '/')
                && !next_char(src, end).is_some_and(|c| c.is_alphanumeric())
        },
        |c| {
            let raw = &c[2];
            uk_currency_words(
                &c[1],
                raw.starts_with('-'),
                raw.trim_start_matches('-'),
                c.get(3).map(|m| m.as_str()),
            )
        },
    );
    let s = r
        .re_pct
        .replace_all(&s, |c: &Captures| {
            let raw = &c[1];
            let (_, ip, fp) = split_euro_num(raw);
            let pct_w = if fp.is_some() {
                "відсотка"
            } else {
                east_slavic_plural(ip.parse().unwrap_or(0), "відсоток", "відсотки", "відсотків")
            };
            format!("{} {pct_w}", uk_decimal_to_words(raw))
        })
        .into_owned();
    let s = replace_bounded(
        &ex.re_unit,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(|c| c.is_alphanumeric() || c == '/')
                && !next_char(src, end).is_some_and(|c| c.is_alphabetic())
        },
        |c| {
            let raw = &c[1];
            let Some((gender, one, few, many, gen_sg)) = uk_unit(&c[2]) else {
                return format!("{} {}", uk_decimal_to_words(raw), &c[2]);
            };
            let (neg, ip, fp) = split_euro_num(raw);
            if fp.is_some() {
                format!("{} {gen_sg}", uk_decimal_to_words(raw))
            } else {
                let n: i128 = ip.parse().unwrap_or(0);
                let nw = UK_NUM.int_gender(if neg { -n } else { n }, gender);
                format!("{nw} {}", east_slavic_plural(n, one, few, many))
            }
        },
    );
    let s = replace_slavic_day_month(&s, &ex.re_day_month, &UK_DAYS_GEN);
    let s = replace_prep_declined_nums(
        &s,
        &ex.re_prep_num,
        |prep| match prep {
            "без" | "від" | "до" | "біля" | "крім" | "після" | "серед" | "навколо" | "із" => {
                Some(SlavicCase::Gen)
            }
            "завдяки" | "всупереч" | "наперекір" => Some(SlavicCase::Dat),
            "між" | "перед" | "над" => Some(SlavicCase::Ins),
            _ => None,
        },
        |n, c| UK_DECL.decline_int(n, c, uk_int_to_words),
    );
    let s = replace_standalone_nums(&s, &r.re_num, true, uk_decimal_to_words);
    collapse_ws(&s)
}
