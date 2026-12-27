use intone::{
    chunk, chunk_with, normalize, strip_markdown, BreakKind, ChunkConfig, EnPosTagger, Entry,
    IpaFormat, Lexicon, Markdown, Options, StreamChunker, StreamConfig, TagMode, TagPreset,
};
use regex::Regex;
use std::collections::HashSet;

#[test]
fn markdown_stripping_preserves_snake_case_and_clean_prose() {
    let raw = "# Welcome\n\nCheck [the docs](https://example.com) for **fast** *speech* and `my_var_name`.\n```rust\nlet x = 1;\n```\n- Item 1\n- Item 2";
    let opts = Options {
        markdown: Markdown::Strip,
        ..Options::new("en")
    };
    let out = normalize(raw, &opts);
    assert!(out.contains("Welcome"), "{out}");
    assert!(out.contains("the docs"), "{out}");
    assert!(!out.contains("https"), "{out}");
    assert!(out.contains("fast speech"), "{out}");
    assert!(out.contains("my_var_name"), "{out}");
    assert!(!out.contains("let x"), "{out}");
    assert!(out.contains("Item one"), "{out}");

    assert_eq!(
        strip_markdown("use foo_bar_baz and _italic_"),
        "use foo_bar_baz and italic"
    );

    // Inline Kokoro/Misaki/Pokka IPA spans must survive Markdown stripping while real links are stripped
    assert_eq!(
        strip_markdown(
            "Try **Pokka** [Pokka](/pˈoʊkə/) and [New York](/nˈuː jˈɔːrk/) at [docs](https://example.com) or [guide](/docs/guide/)."
        ),
        "Try Pokka [Pokka](/pˈoʊkə/) and [New York](/nˈuː jˈɔːrk/) at docs or guide."
    );
    let opts_ipa_and_tags = Options {
        markdown: Markdown::Strip,
        tags: vec![(TagPreset::Bracketed, TagMode::Strip)],
        lexicon: Lexicon::from([("Pokka", Entry::ipa("pˈoʊkə"))]),
        ..Options::new("en")
    };
    assert_eq!(
        normalize("Try [Pokka](/pˈoʊkə/) [laughs] at [site](https://example.com)!", &opts_ipa_and_tags),
        "Try [Pokka](/pˈoʊkə/) at site!"
    );
}

#[test]
fn lexicon_respellings_and_ipa_formats() {
    let opts_md = Options {
        lexicon: Lexicon::from([
            ("kubectl", Entry::respell_ci("kube control")),
            ("C++", Entry::respell("C plus plus")),
            ("API", Entry::respell("A P I")),
            ("Pokka", Entry::ipa("pˈoʊkə")),
        ]),
        ipa_format: IpaFormat::Markdown,
        ..Options::new("en")
    };

    assert_eq!(
        normalize("Run KUBECTL with C++ and API on Pokka at $5.", &opts_md),
        "Run kube control with C plus plus and A P I on [Pokka](/pˈoʊkə/) at five dollars."
    );

    // Word-boundary protection: "cat" must not match inside "category"
    let opts_bound = Options {
        lexicon: Lexicon::from([("cat", Entry::respell_ci("feline"))]),
        ..Options::new("en")
    };
    assert_eq!(
        normalize("A cat in a category.", &opts_bound),
        "A feline in a category."
    );

    // SSML & custom template IPA formats
    let opts_ssml = Options {
        lexicon: Lexicon::from([("Pokka", Entry::ipa("pˈoʊkə"))]),
        ipa_format: IpaFormat::Ssml,
        ..Options::new("en")
    };
    assert_eq!(
        normalize("Try Pokka!", &opts_ssml),
        r#"Try <phoneme alphabet="ipa" ph="pˈoʊkə">Pokka</phoneme>!"#
    );

    let opts_tpl = Options {
        ipa_format: IpaFormat::Template("<en:{ipa}>".into()),
        ..opts_ssml.clone()
    };
    assert_eq!(normalize("Try Pokka!", &opts_tpl), "Try <en:pˈoʊkə>!");

    let opts_slashes = Options {
        ipa_format: IpaFormat::Slashes,
        ..opts_ssml.clone()
    };
    assert_eq!(normalize("Try Pokka!", &opts_slashes), "Try /pˈoʊkə/!");

    let opts_raw = Options {
        ipa_format: IpaFormat::Raw,
        ..opts_ssml
    };
    assert_eq!(normalize("Try Pokka!", &opts_raw), "Try pˈoʊkə!");
}

#[test]
fn audio_tags_preserve_and_strip() {
    let input = r#"Hello [laughs] <break time="500ms"/> Pokka costs $12.50 (sighs)!"#;

    // Strip all audio tags cleanly without stray punctuation spaces
    let opts_strip = Options {
        tags: vec![
            (TagPreset::Bracketed, TagMode::Strip),
            (TagPreset::Ssml, TagMode::Strip),
            (TagPreset::Parenthesized, TagMode::Strip),
        ],
        ..Options::new("en")
    };
    assert_eq!(
        normalize(input, &opts_strip),
        "Hello Pokka costs twelve dollars and fifty cents!"
    );

    // Preserve tags verbatim (numbers inside 500ms must NOT be expanded!)
    let opts_preserve = Options {
        tags: vec![
            (TagPreset::Bracketed, TagMode::Preserve),
            (TagPreset::Ssml, TagMode::Preserve),
            (TagPreset::Parenthesized, TagMode::Preserve),
        ],
        ..Options::new("en")
    };
    let preserved = normalize(input, &opts_preserve);
    assert!(preserved.contains("[laughs]"), "{preserved}");
    assert!(preserved.contains(r#"<break time="500ms"/>"#), "{preserved}");
    assert!(preserved.contains("(sighs)"), "{preserved}");
    assert!(
        preserved.contains("twelve dollars and fifty cents"),
        "{preserved}"
    );
}

#[test]
fn auto_language_and_chunking_options() {
    assert_eq!(
        normalize("Guten Morgen, es kostet 12,50 €.", "auto"),
        "Guten Morgen, es kostet zwölf Euro fünfzig."
    );

    // Blank-line paragraph break vs soft-wrapped single newline
    let chunks = chunk("First sentence.\n\nSecond paragraph.", 50, "en");
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].break_after, BreakKind::Paragraph);
    assert_eq!(chunks[1].break_after, BreakKind::None);

    let soft = chunk("Soft wrapped\nline here.", 50, "en");
    assert_eq!(soft.len(), 1);
    assert_eq!(soft[0].text, "Soft wrapped line here.");

    // min_chars merges short interjections like "Hi." with the next sentence
    let merged = chunk(
        "Hi. How are you doing today?",
        ChunkConfig {
            max_chars: 60,
            min_chars: 15,
            by_sentence: true,
            weighted: false,
            ..Default::default()
        },
        "en",
    );
    assert_eq!(merged.len(), 1, "{merged:?}");
    assert_eq!(merged[0].text, "Hi. How are you doing today?");

    // weighted: true budgets CJK syllables at 2.5x Latin chars
    let zh = "今天天气真好，我们去公园散步吧。明天也要早起去工作。";
    let weighted_chunks = chunk(
        zh,
        ChunkConfig {
            max_chars: 45,
            min_chars: 0,
            by_sentence: true,
            weighted: true,
            ..Default::default()
        },
        "zh",
    );
    assert_eq!(weighted_chunks.len(), 2, "{weighted_chunks:?}");

    // Custom domain abbreviations prevent unwanted splits in both batch and streaming chunkers
    let legal = "See Art. 5 and take q.d. Before noon. Done.";
    let legal_chunks = chunk(
        legal,
        ChunkConfig {
            max_chars: 100,
            abbreviations: vec!["Art.".into(), "q.d.".into()],
            ..Default::default()
        },
        "en",
    );
    assert_eq!(legal_chunks.len(), 2, "{legal_chunks:?}");
    assert_eq!(legal_chunks[0].text, "See Art. five and take q.d. Before noon.");
    assert_eq!(legal_chunks[1].text, "Done.");

    let mut stream = StreamChunker::with_config(
        StreamConfig {
            max_chars: 100,
            schedule: vec![5],
            abbreviations: vec!["Art.".into(), "q.d.".into()],
            ..Default::default()
        },
        "en",
    );
    let mut streamed = stream.push("See Art. 5 and take q.d. Before noon. Done.");
    streamed.extend(stream.flush());
    assert_eq!(streamed.len(), 2, "{streamed:?}");
    assert_eq!(streamed[0].text, "See Art. five and take q.d. Before noon.");
    assert_eq!(streamed[1].text, "Done.");
}

#[test]
fn expanded_hard_text_across_tier2_and_slavic_languages() {
    let cases = [
        ("nl", "Mail info@pokka.dev op 2026-04-15 (v2.1.0)", &["apenstaartje", "april", "punt"][..]),
        ("sv", "Besök https://example.se/docs den 2026-04-15", &["punkt", "snedstreck", "april"]),
        ("tr", "Sürüm v2.1.0 için info@site.tr adresine yazın", &["nokta", "et"]),
        ("id", "Kirim ke info@site.id tanggal 2026-04-15", &["et", "titik", "April"]),
        ("vi", "Truy cập example.vn ngày 2026-04-15", &["chấm", "tháng tư"]),
        ("pl", "Napisz na info@firma.pl dnia 2026-04-15", &["małpa", "kropka", "kwietnia"]),
        ("ru", "Версия v2.1.0 на сайте example.ru от 2026-04-15", &["точка", "апреля"]),
        ("uk", "Версія v2.1.0 на сайті example.ua від 2026-04-15", &["крапка", "квітня"]),
        ("ar", "راسل info@example.sa الإصدار v2.1.0 في 2026-04-15", &["آت", "نقطة", "أبريل"]),
        ("fa", "ایمیل info@example.ir نسخه v2.1.0 در 2026-04-15", &["ات", "نقطه", "آوریل"]),
        ("ur", "ای میل info@example.pk ورژن v2.1.0 تاریخ 2026-04-15", &["ایٹ", "ڈاٹ", "اپریل"]),
        ("hi", "ईमेल info@example.in वर्ज़न v2.1.0 दिनांक 2026-04-15", &["एट", "डॉट", "अप्रैल"]),
        ("bn", "ইমেইল info@example.bd ভার্সন v2.1.0 তারিখ 2026-04-15", &["অ্যাট", "ডট", "এপ্রিল"]),
        ("th", "ส่งเมล info@example.th เวอร์ชัน v2.1.0 วันที่ 2026-04-15", &["แอด", "จุด", "เมษายน"]),
        ("ko", "문의 info@example.kr 버전 v2.1.0 날짜 2026-04-15", &["골뱅이", "점", "사월", "십오일"]),
        ("ja", "連絡先 info@example.jp バージョン v2.1.0 日付 2026-04-15", &["アット", "ドット", "四月十五日"]),
        ("zh", "联系 info@example.cn 版本 v2.1.0 日期 2026-04-15", &["艾特", "点", "四月十五日"]),
        ("yue", "聯絡 info@example.hk 版本 v2.1.0 日期 2026-04-15", &["艾特", "點", "四月十五日"]),
    ];
    for (lang, input, expected_parts) in cases {
        let out = normalize(input, lang);
        for part in expected_parts {
            assert!(
                out.contains(part),
                "lang={lang} input={input:?} -> {out:?} missing {part:?}"
            );
        }
    }
}

#[test]
fn slavic_ordinal_dates_and_preposition_declension() {
    // Russian: ordinal date days + Gen / Dat / Ins prepositions
    assert_eq!(
        normalize("Встреча 15 апреля: без 2, из 5, около 20, к 3, между 4.", "ru"),
        "Встреча пятнадцатого апреля: без двух, из пяти, около двадцати, к трём, между четырьмя."
    );
    assert!(normalize("от 2026-04-15", "ru").contains("пятнадцатого апреля"));

    // Ukrainian: ordinal date days + Gen / Dat / Ins prepositions
    assert_eq!(
        normalize("Зустріч 15 квітня: без 2, від 5, до 20, завдяки 3, між 4.", "uk"),
        "Зустріч п'ятнадцятого квітня: без двох, від п'яти, до двадцяти, завдяки трьом, між чотирма."
    );
    assert!(normalize("від 2026-04-15", "uk").contains("п'ятнадцятого квітня"));

    // Polish: ordinal date days + Gen / Dat / Ins prepositions
    assert_eq!(
        normalize("Spotkanie 15 kwietnia: bez 2, od 5, do 20, dzięki 3, między 4.", "pl"),
        "Spotkanie piętnastego kwietnia: bez dwóch, od pięciu, do dwudziestu, dzięki trzem, między czterema."
    );
    assert!(normalize("dnia 2026-04-15", "pl").contains("piętnastego kwietnia"));
}

#[test]
fn preserve_patterns_known_words_variety_and_chunk_with() {
    // Custom preserve_patterns protect arbitrary tokens like {{USER_ID_42}} from normalization
    let opts = Options {
        variety: Some("en-GB".into()),
        preserve_patterns: vec![Regex::new(r"\{\{[^}]+\}\}").unwrap()],
        known_en_words: Some(HashSet::from(["hello".into()])),
        ..Options::new("en")
    };
    assert_eq!(
        normalize("HELLO {{USER_42}}, temperature is 10⁻¹².", &opts),
        "HELLO {{USER_42}}, temperature is ten to the minus twelve."
    );

    // chunk_with splits by a custom token counter (e.g. whitespace word count) and propagates errors
    let word_chunks = chunk_with(
        "One two three four five six seven eight.",
        4,
        true,
        0,
        "en",
        |s| Ok::<_, ()>(s.split_whitespace().count()),
    )
    .unwrap();
    assert_eq!(word_chunks.len(), 2, "{word_chunks:?}");
    assert!(word_chunks.iter().all(|c| c.text.split_whitespace().count() <= 4));

    let err = chunk_with("Hello world.", 1, true, 0, "en", |_| Err("tokenizer boom"));
    assert_eq!(err, Err("tokenizer boom"));
}

#[test]
fn stream_chunker_reset_and_auto_language_locking() {
    let mut stream = StreamChunker::with_config(
        StreamConfig {
            max_chars: 120,
            schedule: vec![15, 60],
            ..Default::default()
        },
        "auto",
    );
    let mut first = stream.push("Guten Morgen, ");
    first.extend(stream.push("es kostet 12,50 €. "));
    first.extend(stream.flush());
    let joined_de = first.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" ");
    assert!(joined_de.contains("zwölf Euro fünfzig"), "{joined_de}");

    // reset() clears buffered state and unlocked language so next stream can auto-detect English
    stream.reset();
    let mut second = stream.push("Good morning, ");
    second.extend(stream.push("it costs $12.50."));
    second.extend(stream.flush());
    let joined_en = second.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" ");
    assert!(
        joined_en.contains("twelve dollars and fifty cents"),
        "{joined_en}"
    );
}

#[test]
fn pos_tagger_rejects_invalid_bytes() {
    assert!(EnPosTagger::from_bytes(b"not-a-valid-ppos").is_err());
    assert!(EnPosTagger::from_bytes(&[]).is_err());
}
