//! Polish (pl) text normalizer.

use super::common::{
    collapse_ws, digits_to_words, euro_space_num_res, format_euro_decimal,
    format_slavic_ordinal_date, is_latin_alnum_or_slash, next_char, normalize_superscript_powers,
    normalize_unicode_minus, parse_cents, prev_char, replace_bounded, replace_clock_times,
    replace_percent, replace_prep_declined_nums, replace_slavic_day_month, replace_standalone_nums,
    split_euro_num, strip_dot_space_seps, SlavicCase, SlavicCaseTable, SlavicDeclension,
};
use super::hard_text::{normalize_hard_text_core, HardTextLang};
use regex::Regex;
use std::sync::OnceLock;

const PL_MONTHS: [&str; 13] = [
    "", "stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia",
    "września", "października", "listopada", "grudnia",
];

const PL_DAYS_GEN: [&str; 32] = [
    "", "pierwszego", "drugiego", "trzeciego", "czwartego", "piątego", "szóstego", "siódmego",
    "ósmego", "dziewiątego", "dziesiątego", "jedenastego", "dwunastego", "trzynastego",
    "czternastego", "piętnastego", "szesnastego", "siedemnastego", "osiemnastego",
    "dziewiętnastego", "dwudziestego", "dwudziestego pierwszego", "dwudziestego drugiego",
    "dwudziestego trzeciego", "dwudziestego czwartego", "dwudziestego piątego",
    "dwudziestego szóstego", "dwudziestego siódmego", "dwudziestego ósmego",
    "dwudziestego dziewiątego", "trzydziestego", "trzydziestego pierwszego",
];

const PL_GEN: SlavicCaseTable = SlavicCaseTable {
    ones: [
        "zera", "jednego", "dwóch", "trzech", "czterech", "pięciu", "sześciu", "siedmiu", "ośmiu",
        "dziewięciu", "dziesięciu", "jedenastu", "dwunastu", "trzynastu", "czternastu",
        "piętnastu", "szesnastu", "siedemnastu", "osiemnastu", "dziewiętnastu",
    ],
    tens: [
        "", "dziesięciu", "dwudziestu", "trzydziestu", "czterdziestu", "pięćdziesięciu",
        "sześćdziesięciu", "siedemdziesięciu", "osiemdziesięciu", "dziewięćdziesięciu",
    ],
    hundreds: [
        "", "stu", "dwustu", "trzystu", "czterystu", "pięciuset", "sześciuset", "siedmiuset",
        "ośmiuset", "dziewięciuset",
    ],
    thousand: ("tysiąca", "tysięcy"),
    million: ("miliona", "milionów"),
};

const PL_DAT: SlavicCaseTable = SlavicCaseTable {
    ones: [
        "zeru", "jednemu", "dwóm", "trzem", "czterem", "pięciu", "sześciu", "siedmiu", "ośmiu",
        "dziewięciu", "dziesięciu", "jedenastu", "dwunastu", "trzynastu", "czternastu",
        "piętnastu", "szesnastu", "siedemnastu", "osiemnastu", "dziewiętnastu",
    ],
    tens: PL_GEN.tens,
    hundreds: PL_GEN.hundreds,
    thousand: ("tysiącowi", "tysiącom"),
    million: ("milionowi", "milionom"),
};

const PL_INS: SlavicCaseTable = SlavicCaseTable {
    ones: [
        "zerem", "jednym", "dwoma", "trzema", "czterema", "pięcioma", "sześcioma", "siedmioma",
        "ośmioma", "dziewięcioma", "dziesięcioma", "jedenastoma", "dwunastoma", "trzynastoma",
        "czternastoma", "piętnastoma", "szesnastoma", "siedemnastoma", "osiemnastoma",
        "dziewiętnastoma",
    ],
    tens: [
        "", "dziesięcioma", "dwudziestoma", "trzydziestoma", "czterdziestoma", "pięćdziesięcioma",
        "sześćdziesięcioma", "siedemdziesięcioma", "osiemdziesięcioma", "dziewięćdziesięcioma",
    ],
    hundreds: [
        "", "stoma", "dwustoma", "trzystoma", "czterystoma", "pięciuset", "sześciuset",
        "siedmiuset", "ośmiuset", "dziewięciuset",
    ],
    thousand: ("tysiącem", "tysiącami"),
    million: ("milionem", "milionami"),
};

const PL_DECL: SlavicDeclension = SlavicDeclension {
    gen: PL_GEN,
    dat: PL_DAT,
    ins: PL_INS,
};

fn pl_format_date(day: u32, month: u32, year: Option<i128>, _prefix: &str) -> String {
    format_slavic_ordinal_date(day, month, year, &PL_DAYS_GEN, &PL_MONTHS, pl_int_to_words)
}

fn pl_hard_cfg() -> &'static HardTextLang {
    static CFG: OnceLock<HardTextLang> = OnceLock::new();
    CFG.get_or_init(|| HardTextLang {
        dot: "kropka",
        version_dot: "kropka",
        slash: "ukośnik",
        at: "małpa",
        dash: "myślnik",
        underscore: "podkreślenie",
        colon: "dwukropek",
        plus: "plus",
        number_word: "numer",
        digits: ["zero", "jeden", "dwa", "trzy", "cztery", "pięć", "sześć", "siedem", "osiem", "dziewięć"],
        letters: None,
        date_preps: &["dnia", "od", "do", "przed"],
        phone_preps: &["zadzwoń", "tel", "telefon", "numer"],
        int_to_words: pl_int_to_words,
        format_date: pl_format_date,
    })
}

const PL_ONES: [&str; 20] = [
    "zero", "jeden", "dwa", "trzy", "cztery", "pięć", "sześć", "siedem", "osiem", "dziewięć",
    "dziesięć", "jedenaście", "dwanaście", "trzynaście", "czternaście", "piętnaście", "szesnaście",
    "siedemnaście", "osiemnaście", "dziewiętnaście",
];
const PL_TENS: [&str; 10] = [
    "", "dziesięć", "dwadzieścia", "trzydzieści", "czterdzieści", "pięćdziesiąt", "sześćdziesiąt",
    "siedemdziesiąt", "osiemdziesiąt", "dziewięćdziesiąt",
];
const PL_HUNDREDS: [&str; 10] = [
    "", "sto", "dwieście", "trzysta", "czterysta", "pięćset", "sześćset", "siedemset", "osiemset",
    "dziewięćset",
];

fn pl_plural<'a>(n: i128, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let a = n.unsigned_abs();
    if a == 1 {
        return one;
    }
    let m100 = a % 100;
    if (12..=14).contains(&m100) {
        return many;
    }
    match a % 10 {
        2..=4 => few,
        _ => many,
    }
}

fn pl_under_1000(n: i128) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let h = (n / 100) as usize;
    let rem = n % 100;
    if h > 0 {
        parts.push(PL_HUNDREDS[h]);
    }
    if rem > 0 || parts.is_empty() {
        if rem < 20 {
            parts.push(PL_ONES[rem as usize]);
        } else {
            parts.push(PL_TENS[(rem / 10) as usize]);
            let u = (rem % 10) as usize;
            if u > 0 {
                parts.push(PL_ONES[u]);
            }
        }
    }
    parts.join(" ")
}

pub fn pl_int_to_words(n: i128) -> String {
    if n == i128::MIN {
        return n.to_string();
    }
    if n < 0 {
        return format!("minus {}", pl_int_to_words(-n));
    }
    if n < 1000 {
        return pl_under_1000(n);
    }
    if n >= 1_000_000_000_000 {
        return digits_to_words(&n.to_string(), &PL_ONES[..10], " ");
    }
    let scales: &[(i128, &str, &str, &str)] = &[
        (1_000_000_000, "miliard", "miliardy", "miliardów"),
        (1_000_000, "milion", "miliony", "milionów"),
        (1_000, "tysiąc", "tysiące", "tysięcy"),
    ];
    let mut parts: Vec<String> = Vec::new();
    let mut rem = n;
    for &(div, one, few, many) in scales {
        if rem >= div {
            let q = rem / div;
            rem %= div;
            if q == 1 {
                parts.push(one.to_string());
            } else {
                parts.push(format!("{} {}", pl_under_1000(q), pl_plural(q, one, few, many)));
            }
        }
    }
    if rem > 0 {
        parts.push(pl_under_1000(rem));
    }
    parts.join(" ")
}

pub fn pl_decimal_to_words(num_s: &str) -> String {
    format_euro_decimal(num_s, "zero", "minus", "przecinek", &PL_ONES[..10], pl_int_to_words, true)
}

fn pl_unit(sym: &str) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    Some(match sym {
        "km/h" => ("kilometr na godzinę", "kilometry na godzinę", "kilometrów na godzinę", "kilometra na godzinę"),
        "°C" | "℃" => ("stopień Celsjusza", "stopnie Celsjusza", "stopni Celsjusza", "stopnia Celsjusza"),
        "°F" => ("stopień Fahrenheita", "stopnie Fahrenheita", "stopni Fahrenheita", "stopnia Fahrenheita"),
        "°" => ("stopień", "stopnie", "stopni", "stopnia"),
        "m²" => ("metr kwadratowy", "metry kwadratowe", "metrów kwadratowych", "metra kwadratowego"),
        "m³" => ("metr sześcienny", "metry sześcienne", "metrów sześciennych", "metra sześciennego"),
        "km" => ("kilometr", "kilometry", "kilometrów", "kilometra"),
        "kg" => ("kilogram", "kilogramy", "kilogramów", "kilograma"),
        "mg" => ("miligram", "miligramy", "miligramów", "miligrama"),
        "ml" => ("mililitr", "mililitry", "mililitrów", "mililitra"),
        "cm" => ("centymetr", "centymetry", "centymetrów", "centymetra"),
        "mm" => ("milimetr", "milimetry", "milimetrów", "milimetra"),
        "GB" => ("gigabajt", "gigabajty", "gigabajtów", "gigabajta"),
        "MB" => ("megabajt", "megabajty", "megabajtów", "megabajta"),
        _ => return None,
    })
}

struct PlCurRes {
    re_currency_post: Regex,
    re_currency_pre: Regex,
    re_day_month: Regex,
    re_prep_num: Regex,
}

fn pl_cur_res() -> &'static PlCurRes {
    static R: OnceLock<PlCurRes> = OnceLock::new();
    R.get_or_init(|| {
        let ip = r"(?:\d{1,3}(?:[\u{00A0}\u{202F} ]\d{3})+|\d+)";
        PlCurRes {
            re_currency_post: Regex::new(&format!(r"(-?{ip})(?:,(\d{{1,2}}))?\s*(zł|PLN|€|\$|£)")).unwrap(),
            re_currency_pre: Regex::new(&format!(r"(€|\$|£)\s*(-?{ip})(?:[,.](\d{{1,2}}))?")).unwrap(),
            re_day_month: Regex::new(
                r"(?i)\b([1-9]|[12]\d|3[01])\s+(stycznia|lutego|marca|kwietnia|maja|czerwca|lipca|sierpnia|września|października|listopada|grudnia)\b",
            )
            .unwrap(),
            re_prep_num: Regex::new(
                r"(?i)(bez|od|do|około|oprócz|wśród|spod|sprzed|dzięki|przeciw|przeciwko|ku|między|pomiędzy)\s+(\d{1,9})\b",
            )
            .unwrap(),
        }
    })
}

fn pl_currency(sym: &str, neg: bool, int_raw: &str, frac_opt: Option<&str>) -> String {
    let n: i128 = strip_dot_space_seps(int_raw).parse().unwrap_or(0);
    let pref = if neg { "minus " } else { "" };
    let (main_w, sub) = match sym {
        "zł" | "PLN" => (
            pl_plural(n, "złoty", "złote", "złotych"),
            Some(("grosz", "grosze", "groszy")),
        ),
        "€" => ("euro", Some(("cent", "centy", "centów"))),
        "$" => (
            pl_plural(n, "dolar", "dolary", "dolarów"),
            Some(("cent", "centy", "centów")),
        ),
        _ => (pl_plural(n, "funt", "funty", "funtów"), None),
    };
    if let Some(fp) = frac_opt {
        let cents = parse_cents(fp);
        if cents > 0 {
            if let Some((s1, s2, s5)) = sub {
                let sw = pl_plural(cents, s1, s2, s5);
                if n == 0 {
                    return format!("{pref}{} {sw}", pl_int_to_words(cents));
                }
                return format!("{pref}{} {main_w} {} {sw}", pl_int_to_words(n), pl_int_to_words(cents));
            }
        }
    }
    format!("{pref}{} {main_w}", pl_int_to_words(n))
}

pub fn normalize_pl(text: &str) -> String {
    let r = euro_space_num_res();
    let cur = pl_cur_res();
    let s = normalize_unicode_minus(text);
    let s = normalize_hard_text_core(&s, pl_hard_cfg());

    let s = normalize_superscript_powers(&s, |base, neg, exp| {
        let b = pl_decimal_to_words(base);
        if neg {
            format!("{b} do potęgi minus {}", pl_int_to_words(exp))
        } else if exp == 2 {
            format!("{b} do kwadratu")
        } else if exp == 3 {
            format!("{b} do sześcianu")
        } else {
            format!("{b} do potęgi {}", pl_int_to_words(exp))
        }
    });
    let s = replace_clock_times(&s, true, |hh, mm| {
        if mm == 0 {
            pl_int_to_words(hh)
        } else {
            format!("{} {}", pl_int_to_words(hh), pl_int_to_words(mm))
        }
    });
    let s = replace_bounded(
        &cur.re_currency_post,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(is_latin_alnum_or_slash)
                && !next_char(src, end).is_some_and(|c| c.is_alphabetic())
        },
        |c| {
            let raw = &c[1];
            pl_currency(
                &c[3],
                raw.starts_with('-'),
                raw.trim_start_matches('-'),
                c.get(2).map(|m| m.as_str()),
            )
        },
    );
    let s = replace_bounded(
        &cur.re_currency_pre,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(is_latin_alnum_or_slash)
                && !next_char(src, end).is_some_and(|c| c.is_alphanumeric())
        },
        |c| {
            let raw = &c[2];
            pl_currency(
                &c[1],
                raw.starts_with('-'),
                raw.trim_start_matches('-'),
                c.get(3).map(|m| m.as_str()),
            )
        },
    );
    let s = replace_percent(&s, &r.re_pct, pl_decimal_to_words, " ", "procent");
    let s = replace_bounded(
        &r.re_unit,
        &s,
        |src, start, end| {
            !prev_char(src, start).is_some_and(is_latin_alnum_or_slash)
                && !next_char(src, end).is_some_and(|c| c.is_alphabetic())
        },
        |c| {
            let raw = &c[1];
            let Some((one, few, many, gen_sg)) = pl_unit(&c[2]) else {
                return format!("{} {}", pl_decimal_to_words(raw), &c[2]);
            };
            let (_, ip, fp) = split_euro_num(raw);
            let u = if fp.is_some() {
                gen_sg
            } else {
                pl_plural(ip.parse().unwrap_or(0), one, few, many)
            };
            format!("{} {u}", pl_decimal_to_words(raw))
        },
    );
    let s = replace_slavic_day_month(&s, &cur.re_day_month, &PL_DAYS_GEN);
    let s = replace_prep_declined_nums(
        &s,
        &cur.re_prep_num,
        |prep| match prep {
            "bez" | "od" | "do" | "około" | "oprócz" | "wśród" | "spod" | "sprzed" => {
                Some(SlavicCase::Gen)
            }
            "dzięki" | "przeciw" | "przeciwko" | "ku" => Some(SlavicCase::Dat),
            "między" | "pomiędzy" => Some(SlavicCase::Ins),
            _ => None,
        },
        |n, c| PL_DECL.decline_int(n, c, pl_int_to_words),
    );
    let s = replace_standalone_nums(&s, &r.re_num, true, pl_decimal_to_words);
    collapse_ws(&s)
}
