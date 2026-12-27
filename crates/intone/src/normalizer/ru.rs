//! Russian (ru) text normalizer.
//! Produces unstressed Russian words so downstream lexical stress assignment runs cleanly.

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

const RU_MONTHS: [&str; 13] = [
    "", "января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября",
    "октября", "ноября", "декабря",
];

const RU_DAYS_GEN: [&str; 32] = [
    "", "первого", "второго", "третьего", "четвёртого", "пятого", "шестого", "седьмого",
    "восьмого", "девятого", "десятого", "одиннадцатого", "двенадцатого", "тринадцатого",
    "четырнадцатого", "пятнадцатого", "шестнадцатого", "семнадцатого", "восемнадцатого",
    "девятнадцатого", "двадцатого", "двадцать первого", "двадцать второго", "двадцать третьего",
    "двадцать четвёртого", "двадцать пятого", "двадцать шестого", "двадцать седьмого",
    "двадцать восьмого", "двадцать девятого", "тридцатого", "тридцать первого",
];

const RU_GEN: SlavicCaseTable = SlavicCaseTable {
    ones: [
        "нуля", "одного", "двух", "трёх", "четырёх", "пяти", "шести", "семи", "восьми", "девяти",
        "десяти", "одиннадцати", "двенадцати", "тринадцати", "четырнадцати", "пятнадцати",
        "шестнадцати", "семнадцати", "восемнадцати", "девятнадцати",
    ],
    tens: [
        "", "десяти", "двадцати", "тридцати", "сорока", "пятидесяти", "шестидесяти", "семидесяти",
        "восьмидесяти", "девяноста",
    ],
    hundreds: [
        "", "ста", "двухсот", "трёхсот", "четырёхсот", "пятисот", "шестисот", "семисот",
        "восьмисот", "девятисот",
    ],
    thousand: ("тысячи", "тысяч"),
    million: ("миллиона", "миллионов"),
};

const RU_DAT: SlavicCaseTable = SlavicCaseTable {
    ones: [
        "нулю", "одному", "двум", "трём", "четырём", "пяти", "шести", "семи", "восьми", "девяти",
        "десяти", "одиннадцати", "двенадцати", "тринадцати", "четырнадцати", "пятнадцати",
        "шестнадцати", "семнадцати", "восемнадцати", "девятнадцати",
    ],
    tens: RU_GEN.tens,
    hundreds: [
        "", "ста", "двумстам", "трёмстам", "четырёмстам", "пятистам", "шестистам", "семистам",
        "восьмистам", "девятистам",
    ],
    thousand: ("тысяче", "тысячам"),
    million: ("миллиону", "миллионам"),
};

const RU_INS: SlavicCaseTable = SlavicCaseTable {
    ones: [
        "нулём", "одним", "двумя", "тремя", "четырьмя", "пятью", "шестью", "семью", "восемью",
        "девятью", "десятью", "одиннадцатью", "двенадцатью", "тринадцатью", "четырнадцатью",
        "пятнадцатью", "шестнадцатью", "семнадцатью", "восемнадцатью", "девятнадцатью",
    ],
    tens: [
        "", "десятью", "двадцатью", "тридцатью", "сорока", "пятьюдесятью", "шестьюдесятью",
        "семьюдесятью", "восемьюдесятью", "девяноста",
    ],
    hundreds: [
        "", "ста", "двумястами", "тремястами", "четырьмястами", "пятьюстами", "шестьюстами",
        "семьюстами", "восемьюстами", "девятьюстами",
    ],
    thousand: ("тысячей", "тысячами"),
    million: ("миллионом", "миллионами"),
};

const RU_DECL: SlavicDeclension = SlavicDeclension {
    gen: RU_GEN,
    dat: RU_DAT,
    ins: RU_INS,
};

fn ru_format_date(day: u32, month: u32, year: Option<i128>, _prefix: &str) -> String {
    format_slavic_ordinal_date(day, month, year, &RU_DAYS_GEN, &RU_MONTHS, ru_int_to_words)
}

fn ru_hard_cfg() -> &'static HardTextLang {
    static CFG: OnceLock<HardTextLang> = OnceLock::new();
    CFG.get_or_init(|| HardTextLang {
        dot: "точка",
        version_dot: "точка",
        slash: "слэш",
        at: "собака",
        dash: "дефис",
        underscore: "подчёркивание",
        colon: "двоеточие",
        plus: "плюс",
        number_word: "номер",
        digits: ["ноль", "один", "два", "три", "четыре", "пять", "шесть", "семь", "восемь", "девять"],
        letters: None,
        date_preps: &["от", "до", "с", "по", "на"],
        phone_preps: &["звоните", "тел", "телефон", "номер"],
        int_to_words: ru_int_to_words,
        format_date: ru_format_date,
    })
}

const RU_NUM: EastSlavicNumbers = EastSlavicNumbers {
    ones_m: [
        "ноль", "один", "два", "три", "четыре", "пять", "шесть", "семь", "восемь", "девять",
        "десять", "одиннадцать", "двенадцать", "тринадцать", "четырнадцать", "пятнадцать",
        "шестнадцать", "семнадцать", "восемнадцать", "девятнадцать",
    ],
    fem_one: "одна",
    fem_two: "две",
    tens: [
        "", "десять", "двадцать", "тридцать", "сорок", "пятьдесят", "шестьдесят", "семьдесят",
        "восемьдесят", "девяносто",
    ],
    hundreds: [
        "", "сто", "двести", "триста", "четыреста", "пятьсот", "шестьсот", "семьсот", "восемьсот",
        "девятьсот",
    ],
    minus: "минус",
    scales: [
        (1_000_000_000, SlavicGender::Masc, "миллиард", "миллиарда", "миллиардов"),
        (1_000_000, SlavicGender::Masc, "миллион", "миллиона", "миллионов"),
        (1_000, SlavicGender::Fem, "тысяча", "тысячи", "тысяч"),
    ],
    whole_sg: "целая",
    whole_pl: "целых",
    tenth: ("десятая", "десятых"),
    hundredth: ("сотая", "сотых"),
    thousandth: ("тысячная", "тысячных"),
    comma_word: "запятая",
};

pub fn ru_int_to_words(n: i128) -> String {
    RU_NUM.int_gender(n, SlavicGender::Masc)
}

pub fn ru_decimal_to_words(num_s: &str) -> String {
    RU_NUM.decimal(num_s)
}

fn ru_unit(sym: &str) -> Option<(SlavicGender, &'static str, &'static str, &'static str, &'static str)> {
    use SlavicGender::{Fem, Masc};
    Some(match sym {
        "км/ч" | "km/h" => (Masc, "километр в час", "километра в час", "километров в час", "километра в час"),
        "м/с²" | "m/s²" => (Masc, "метр в секунду в квадрате", "метра в секунду в квадрате", "метров в секунду в квадрате", "метра в секунду в квадрате"),
        "м/с" => (Masc, "метр в секунду", "метра в секунду", "метров в секунду", "метра в секунду"),
        "°C" | "℃" => (Masc, "градус Цельсия", "градуса Цельсия", "градусов Цельсия", "градуса Цельсия"),
        "°F" => (Masc, "градус Фаренгейта", "градуса Фаренгейта", "градусов Фаренгейта", "градуса Фаренгейта"),
        "°" => (Masc, "градус", "градуса", "градусов", "градуса"),
        "м²" | "m²" => (Masc, "квадратный метр", "квадратных метра", "квадратных метров", "квадратного метра"),
        "м³" | "m³" => (Masc, "кубический метр", "кубических метра", "кубических метров", "кубического метра"),
        "км" | "km" => (Masc, "километр", "километра", "километров", "километра"),
        "см" | "cm" => (Masc, "сантиметр", "сантиметра", "сантиметров", "сантиметра"),
        "мм" | "mm" => (Masc, "миллиметр", "миллиметра", "миллиметров", "миллиметра"),
        "кг" | "kg" => (Masc, "килограмм", "килограмма", "килограммов", "килограмма"),
        "мг" | "mg" => (Masc, "миллиграмм", "миллиграмма", "миллиграммов", "миллиграмма"),
        "мл" | "ml" => (Masc, "миллилитр", "миллилитра", "миллилитров", "миллилитра"),
        "ГБ" | "GB" => (Masc, "гигабайт", "гигабайта", "гигабайт", "гигабайта"),
        "МБ" | "MB" => (Masc, "мегабайт", "мегабайта", "мегабайт", "мегабайта"),
        "кГц" | "kHz" => (Masc, "килогерц", "килогерца", "килогерц", "килогерца"),
        "МГц" | "MHz" => (Masc, "мегагерц", "мегагерца", "мегагерц", "мегагерца"),
        "ГГц" | "GHz" => (Masc, "гигагерц", "гигагерца", "гигагерц", "гигагерца"),
        "мс" | "ms" => (Fem, "миллисекунда", "миллисекунды", "миллисекунд", "миллисекунды"),
        "м" => (Masc, "метр", "метра", "метров", "метра"),
        "г" => (Masc, "грамм", "грамма", "граммов", "грамма"),
        "л" => (Masc, "литр", "литра", "литров", "литра"),
        _ => return None,
    })
}

struct RuExtraRes {
    re_currency_post: Regex,
    re_currency_pre: Regex,
    re_unit: Regex,
    re_frac: Regex,
    re_kmh_bare: Regex,
    re_day_month: Regex,
    re_prep_num: Regex,
}

fn ru_extra_res() -> &'static RuExtraRes {
    static R: OnceLock<RuExtraRes> = OnceLock::new();
    R.get_or_init(|| {
        let ip = r"(?:\d{1,3}(?:[\u{00A0}\u{202F} ]\d{3})+|\d+)";
        RuExtraRes {
            re_currency_post: Regex::new(&format!(r"(-?{ip})(?:[,.](\d{{1,2}}))?\s*(₽|руб\.?|€|\$|£)")).unwrap(),
            re_currency_pre: Regex::new(&format!(r"(\$|€|£|₽)\s*(-?{ip})(?:[,.](\d{{1,2}}))?")).unwrap(),
            re_unit: Regex::new(&format!(
                r"(-?{ip}(?:[,.]\d+)?)(?:\s*(км/ч|km/h|м/с²|m/s²|м/с|°C|℃|°F|°|м²|m²|м³|m³|км|km|см|cm|мм|mm|кг|kg|мг|mg|мл|ml|ГБ|GB|МБ|MB|кГц|kHz|МГц|MHz|ГГц|GHz|мс|ms)|\s+(м|г|л)\b)"
            ))
            .unwrap(),
            re_frac: Regex::new(r"(\d+)/(\d+)").unwrap(),
            re_kmh_bare: Regex::new(r"(?i)\b(?:km/h|км/ч)\b").unwrap(),
            re_day_month: Regex::new(
                r"(?i)\b([1-9]|[12]\d|3[01])\s+(января|февраля|марта|апреля|мая|июня|июля|августа|сентября|октября|ноября|декабря)\b",
            )
            .unwrap(),
            re_prep_num: Regex::new(
                r"(?i)(без|из|от|до|около|кроме|после|среди|вокруг|к|ко|между|перед|над)\s+(\d{1,9})\b",
            )
            .unwrap(),
        }
    })
}

fn ru_currency_words(sym: &str, neg: bool, int_raw: &str, frac_opt: Option<&str>) -> String {
    let n_int: i128 = strip_dot_space_seps(int_raw).parse().unwrap_or(0);
    let pref = if neg { "минус " } else { "" };
    let (main_w, sub) = match sym {
        "₽" | "руб." | "руб" => (
            east_slavic_plural(n_int, "рубль", "рубля", "рублей"),
            (SlavicGender::Fem, "копейка", "копейки", "копеек"),
        ),
        "$" => (
            east_slavic_plural(n_int, "доллар", "доллара", "долларов"),
            (SlavicGender::Masc, "цент", "цента", "центов"),
        ),
        "€" => ("евро", (SlavicGender::Masc, "цент", "цента", "центов")),
        _ => (
            east_slavic_plural(n_int, "фунт", "фунта", "фунтов"),
            (SlavicGender::Masc, "пенни", "пенса", "пенсов"),
        ),
    };
    if let Some(fp) = frac_opt {
        let cents = parse_cents(fp);
        if cents > 0 {
            let (sg, s1, s2, s5) = sub;
            let sw = east_slavic_plural(cents, s1, s2, s5);
            if n_int == 0 {
                return format!("{pref}{} {sw}", RU_NUM.int_gender(cents, sg));
            }
            return format!(
                "{pref}{} {main_w} {} {sw}",
                ru_int_to_words(n_int),
                RU_NUM.int_gender(cents, sg)
            );
        }
    }
    format!("{pref}{} {main_w}", ru_int_to_words(n_int))
}

pub fn normalize_ru(text: &str) -> String {
    let r = euro_space_num_res();
    let ex = ru_extra_res();
    let s = normalize_unicode_minus(text);
    let s = normalize_hard_text_core(&s, ru_hard_cfg());

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = ru_decimal_to_words(base);
        if neg {
            format!("{b} в степени минус {}", ru_int_to_words(exp))
        } else if exp == 2 {
            format!("{b} в квадрате")
        } else if exp == 3 {
            format!("{b} в кубе")
        } else {
            format!("{b} в степени {}", ru_int_to_words(exp))
        }
    });
    let s = s
        .replace('½', "одна вторая")
        .replace('¼', "одна четверть")
        .replace('¾', "три четверти")
        .replace('⅓', "одна третья")
        .replace('⅔', "две трети")
        .replace('±', "плюс минус ");
    let s = replace_clock_times(&s, true, |hh, mm| {
        let hw = ru_int_to_words(hh);
        let hu = east_slavic_plural(hh, "час", "часа", "часов");
        if mm == 0 {
            format!("{hw} {hu}")
        } else {
            let mw = RU_NUM.int_gender(mm, SlavicGender::Fem);
            let mu = east_slavic_plural(mm, "минута", "минуты", "минут");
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
            ru_currency_words(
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
            ru_currency_words(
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
                "процента"
            } else {
                east_slavic_plural(ip.parse().unwrap_or(0), "процент", "процента", "процентов")
            };
            format!("{} {pct_w}", ru_decimal_to_words(raw))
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
            let uk = c.get(2).or_else(|| c.get(3)).map_or("", |m| m.as_str());
            let Some((gender, one, few, many, gen_sg)) = ru_unit(uk) else {
                return format!("{} {uk}", ru_decimal_to_words(raw));
            };
            let (neg, ip, fp) = split_euro_num(raw);
            if fp.is_some() {
                format!("{} {gen_sg}", ru_decimal_to_words(raw))
            } else {
                let n: i128 = ip.parse().unwrap_or(0);
                let num_w = RU_NUM.int_gender(if neg { -n } else { n }, gender);
                format!("{num_w} {}", east_slavic_plural(n, one, few, many))
            }
        },
    );
    let s = ex.re_kmh_bare.replace_all(&s, "километров в час").into_owned();
    let s = replace_bounded(
        &ex.re_frac,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(|c| c.is_alphanumeric() || c == '/' || c == '.')
                && !next_char(src, end).is_some_and(|c| c.is_alphanumeric() || c == '/' || c == '.')
        },
        |c| match (&c[1], &c[2]) {
            ("1", "2") => "одна вторая".to_string(),
            ("1", "3") => "одна третья".to_string(),
            ("2", "3") => "две трети".to_string(),
            ("1", "4") => "одна четверть".to_string(),
            ("3", "4") => "три четверти".to_string(),
            _ => c[0].to_string(),
        },
    );
    let s = replace_slavic_day_month(&s, &ex.re_day_month, &RU_DAYS_GEN);
    let s = replace_prep_declined_nums(
        &s,
        &ex.re_prep_num,
        |prep| match prep {
            "без" | "из" | "от" | "до" | "около" | "кроме" | "после" | "среди" | "вокруг" => {
                Some(SlavicCase::Gen)
            }
            "к" | "ко" => Some(SlavicCase::Dat),
            "между" | "перед" | "над" => Some(SlavicCase::Ins),
            _ => None,
        },
        |n, c| RU_DECL.decline_int(n, c, ru_int_to_words),
    );
    let s = replace_standalone_nums(&s, &r.re_num, true, ru_decimal_to_words);
    collapse_ws(&s)
}
