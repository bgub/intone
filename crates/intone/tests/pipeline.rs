use intone::{
    chunk, chunk_with, normalize, pos::EnPosTagger, strip_markdown, BreakKind, Chunk, ChunkConfig,
    Entry, IpaFormat, Lexicon, Markdown, Options, StreamChunker, TagMode, Tags, UnsupportedLanguage,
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
    let out = normalize(raw, &opts).unwrap();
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
        tags: Tags {
            bracketed: TagMode::Strip,
            ..Default::default()
        },
        lexicon: Lexicon::from([("Pokka", Entry::ipa("pˈoʊkə"))]),
        ..Options::new("en")
    };
    assert_eq!(
        normalize("Try [Pokka](/pˈoʊkə/) [laughs] at [site](https://example.com)!", &opts_ipa_and_tags).unwrap(),
        "Try [Pokka](/pˈoʊkə/) at site!"
    );
}

#[test]
fn lexicon_respellings_and_ipa_formats() {
    let opts_md = Options {
        lexicon: Lexicon::from([
            ("kubectl", Entry::respell("kube control")),
            ("C++", Entry::respell("C plus plus")),
            ("API", Entry::respell("A P I").case_sensitive()),
            ("Pokka", Entry::ipa("pˈoʊkə")),
        ]),
        ipa_format: IpaFormat::Markdown,
        ..Options::new("en")
    };

    assert_eq!(
        normalize("Run KUBECTL with C++ and API on Pokka at $5.", &opts_md).unwrap(),
        "Run kube control with C plus plus and A P I on [Pokka](/pˈoʊkə/) at five dollars."
    );

    // Word-boundary protection: "cat" must not match inside "category"
    let opts_bound = Options {
        lexicon: Lexicon::from([("cat", Entry::respell("feline"))]),
        ..Options::new("en")
    };
    assert_eq!(
        normalize("A cat in a category.", &opts_bound).unwrap(),
        "A feline in a category."
    );

    // SSML & custom template IPA formats
    let opts_ssml = Options {
        lexicon: Lexicon::from([("Pokka", Entry::ipa("pˈoʊkə"))]),
        ipa_format: IpaFormat::Ssml,
        ..Options::new("en")
    };
    assert_eq!(
        normalize("Try Pokka!", &opts_ssml).unwrap(),
        r#"Try <phoneme alphabet="ipa" ph="pˈoʊkə">Pokka</phoneme>!"#
    );

    let opts_tpl = Options {
        ipa_format: IpaFormat::Template("<en:{ipa}>".into()),
        ..opts_ssml.clone()
    };
    assert_eq!(normalize("Try Pokka!", &opts_tpl).unwrap(), "Try <en:pˈoʊkə>!");

    let opts_slashes = Options {
        ipa_format: IpaFormat::Slashes,
        ..opts_ssml.clone()
    };
    assert_eq!(normalize("Try Pokka!", &opts_slashes).unwrap(), "Try /pˈoʊkə/!");

    let opts_raw = Options {
        ipa_format: IpaFormat::Raw,
        ..opts_ssml
    };
    assert_eq!(normalize("Try Pokka!", &opts_raw).unwrap(), "Try pˈoʊkə!");
}

#[test]
fn audio_tags_preserve_and_strip() {
    let input = r#"Hello [laughs] <break time="500ms"/> Pokka costs $12.50 (sighs)!"#;

    // Strip all audio tags cleanly without stray punctuation spaces
    let opts_strip = Options {
        tags: Tags {
            bracketed: TagMode::Strip,
            ssml: TagMode::Strip,
            parenthesized: TagMode::Strip,
            ..Default::default()
        },
        ..Options::new("en")
    };
    assert_eq!(
        normalize(input, &opts_strip).unwrap(),
        "Hello Pokka costs twelve dollars and fifty cents!"
    );

    // Preserve tags verbatim (numbers inside 500ms must NOT be expanded!)
    let opts_preserve = Options {
        tags: Tags {
            bracketed: TagMode::Preserve,
            ssml: TagMode::Preserve,
            parenthesized: TagMode::Preserve,
            ..Default::default()
        },
        ..Options::new("en")
    };
    let preserved = normalize(input, &opts_preserve).unwrap();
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
        normalize("Guten Morgen, es kostet 12,50 €.", "auto").unwrap(),
        "Guten Morgen, es kostet zwölf Euro fünfzig."
    );

    // Blank-line paragraph break vs soft-wrapped single newline
    let chunks = chunk("First sentence.\n\nSecond paragraph.", 50, "en").unwrap();
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].break_after, BreakKind::Paragraph);
    assert_eq!(chunks[1].break_after, BreakKind::None);

    let soft = chunk("Soft wrapped\nline here.", 50, "en").unwrap();
    assert_eq!(soft.len(), 1);
    assert_eq!(soft[0].text, "Soft wrapped line here.");

    // min_chars merges short interjections like "Hi." with the next sentence
    let merged = chunk(
        "Hi. How are you doing today?",
        ChunkConfig {
            max_chars: 60,
            min_chars: Some(vec![15]),
            ..Default::default()
        },
        "en",
    ).unwrap();
    assert_eq!(merged.len(), 1, "{merged:?}");
    assert_eq!(merged[0].text, "Hi. How are you doing today?");

    // Budgets count CJK syllables as 2.5 characters
    let zh = "今天天气真好，我们去公园散步吧。明天也要早起去工作。";
    let weighted_chunks = chunk(
        zh,
        ChunkConfig {
            max_chars: 45,
            ..Default::default()
        },
        "zh",
    ).unwrap();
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
    ).unwrap();
    assert_eq!(legal_chunks.len(), 2, "{legal_chunks:?}");
    assert_eq!(legal_chunks[0].text, "See Art. five and take q.d. Before noon.");
    assert_eq!(legal_chunks[1].text, "Done.");

    let mut stream = StreamChunker::new(
        ChunkConfig {
            max_chars: 100,
            min_chars: Some(vec![5]),
            abbreviations: vec!["Art.".into(), "q.d.".into()],
        },
        "en",
    ).unwrap();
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
        let out = normalize(input, lang).unwrap();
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
        normalize("Встреча 15 апреля: без 2, из 5, около 20, к 3, между 4.", "ru").unwrap(),
        "Встреча пятнадцатого апреля: без двух, из пяти, около двадцати, к трём, между четырьмя."
    );
    assert!(normalize("от 2026-04-15", "ru").unwrap().contains("пятнадцатого апреля"));

    // Ukrainian: ordinal date days + Gen / Dat / Ins prepositions
    assert_eq!(
        normalize("Зустріч 15 квітня: без 2, від 5, до 20, завдяки 3, між 4.", "uk").unwrap(),
        "Зустріч п'ятнадцятого квітня: без двох, від п'яти, до двадцяти, завдяки трьом, між чотирма."
    );
    assert!(normalize("від 2026-04-15", "uk").unwrap().contains("п'ятнадцятого квітня"));

    // Polish: ordinal date days + Gen / Dat / Ins prepositions
    assert_eq!(
        normalize("Spotkanie 15 kwietnia: bez 2, od 5, do 20, dzięki 3, między 4.", "pl").unwrap(),
        "Spotkanie piętnastego kwietnia: bez dwóch, od pięciu, do dwudziestu, dzięki trzem, między czterema."
    );
    assert!(normalize("dnia 2026-04-15", "pl").unwrap().contains("piętnastego kwietnia"));
}

#[test]
fn preserve_patterns_known_words_variety_and_chunk_with() {
    // Custom preserve_patterns protect arbitrary tokens like {{USER_ID_42}} from normalization
    let opts = Options {
        preserve_patterns: vec![Regex::new(r"\{\{[^}]+\}\}").unwrap()],
        known_en_words: Some(HashSet::from(["hello".into()])),
        ..Options::new("en-GB")
    };
    assert_eq!(
        normalize("HELLO {{USER_42}}, temperature is 10⁻¹².", &opts).unwrap(),
        "HELLO {{USER_42}}, temperature is ten to the minus twelve."
    );

    // chunk_with splits by a custom token counter (e.g. whitespace word count) and propagates errors
    let words = |s: &str| Ok::<_, UnsupportedLanguage>(s.split_whitespace().count());
    let word_chunks = chunk_with("One two three four five six seven eight.", 4, "en", words).unwrap();
    assert_eq!(word_chunks.len(), 2, "{word_chunks:?}");
    assert!(word_chunks.iter().all(|c| c.text.split_whitespace().count() <= 4));

    // The whole config applies, including abbreviations
    let cfg = ChunkConfig {
        abbreviations: vec!["Art.".into()],
        ..ChunkConfig::from(50)
    };
    assert_eq!(chunk_with("See Art. 5 now.", cfg, "en", words).unwrap().len(), 1);

    #[derive(Debug, PartialEq)]
    enum CountError {
        Tokenizer,
        Language(UnsupportedLanguage),
    }
    impl From<UnsupportedLanguage> for CountError {
        fn from(e: UnsupportedLanguage) -> Self {
            Self::Language(e)
        }
    }
    let fail = |_: &str| Err(CountError::Tokenizer);
    assert_eq!(chunk_with("Hello world.", 1, "en", fail), Err(CountError::Tokenizer));
    assert!(matches!(chunk_with("Hi.", 1, "xx", fail), Err(CountError::Language(_))));
}

fn texts(chunks: &[Chunk]) -> Vec<&str> {
    chunks.iter().map(|c| c.text.as_str()).collect()
}

#[test]
fn tags_are_preserved_by_default() {
    let input = r#"Wait <break time="500ms"/> [pause=400ms] for $5 (sighs)."#;
    assert_eq!(
        normalize(input, "en").unwrap(),
        r#"Wait <break time="500ms"/> [pause=400ms] for five dollars (sighs)."#
    );

    // Opt out per kind, and SSML wins over the overlapping angle-tag pattern
    let opts = Options {
        tags: Tags {
            bracketed: TagMode::Text,
            angle_tags: TagMode::Strip,
            ..Default::default()
        },
        ..Options::new("en")
    };
    assert_eq!(
        normalize(r#"Hi <laugh> <break time="500ms"/> [see 3 pages]"#, &opts).unwrap(),
        r#"Hi <break time="500ms"/> [see three pages]"#
    );
}

/// Expanded text that overflows `max_chars` must not be normalized a second time.
#[test]
fn stream_overflow_keeps_tags_and_rendered_ipa() {
    let text = r#"It cost $1,482,777.55 <break time="500ms"/> for R2D2 in total. Done now."#;
    let opts = Options {
        lexicon: Lexicon::from([("R2D2", Entry::ipa("ˈɑɹtu"))]),
        ipa_format: IpaFormat::Template("<ph:{ipa}:12>".into()),
        ..Options::new("en")
    };
    let mut stream = StreamChunker::new(80, &opts).unwrap();
    let mut streamed = Vec::new();
    for c in text.chars() {
        streamed.extend(stream.push(&c.to_string()));
    }
    streamed.extend(stream.flush());

    let joined = texts(&streamed).join(" ");
    assert!(joined.contains(r#"<break time="500ms"/>"#), "{joined}");
    assert!(joined.contains("<ph:ˈɑɹtu:12>"), "{joined}");
    assert_eq!(joined, texts(&chunk(text, 80, &opts).unwrap()).join(" "));
    assert!(streamed.iter().all(|c| c.text.chars().count() <= 80), "{streamed:?}");
}

#[test]
fn min_chars_ramp_and_packing() {
    let text = "One. Two. Three. Four. Five. Six.";
    let split = |min_chars: Option<Vec<usize>>| {
        let cfg = ChunkConfig {
            max_chars: 18,
            min_chars,
            ..Default::default()
        };
        texts(&chunk(text, cfg, "en").unwrap())
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(split(None).len(), 6);
    assert_eq!(split(Some(vec![])).len(), 6);
    assert_eq!(split(Some(vec![1, 10])), ["One.", "Two. Three.", "Four. Five.", "Six."]);
    assert_eq!(split(Some(vec![18])), ["One. Two. Three.", "Four. Five. Six."]);
}

#[test]
fn stream_rejects_unknown_language_up_front() {
    assert!(StreamChunker::new(280, "english").is_err());
}

#[test]
fn stream_chunker_reset_and_auto_language_locking() {
    let mut stream = StreamChunker::new(
        ChunkConfig {
            max_chars: 120,
            min_chars: Some(vec![15, 60]),
            ..Default::default()
        },
        "auto",
    ).unwrap();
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

#[test]
fn a_time_at_the_end_of_a_sentence_still_splits_chunks() {
    let chunks = intone::chunk("The shop closes at 5 p.m. Bring your own bag.", 100, "en").unwrap();
    let texts: Vec<_> = chunks.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts, ["The shop closes at five P M.", "Bring your own bag."]);

    let config = intone::ChunkConfig {
        min_chars: Some(vec![0]),
        ..Default::default()
    };
    let mut stream = intone::StreamChunker::new(config, "en").unwrap();
    let mut texts = Vec::new();
    for word in "The shop closes at 5 p.m. on Friday. It opens at 9 a.m. Bring your bag.".split_inclusive(' ') {
        texts.extend(stream.push(word).into_iter().map(|c| c.text));
    }
    texts.extend(stream.flush().into_iter().map(|c| c.text));
    assert_eq!(
        texts,
        ["The shop closes at five P M on Friday.", "It opens at nine A M.", "Bring your bag."]
    );
}

#[test]
fn auto_stream_waits_for_a_clear_language() {
    let run = |deltas: &[&str]| {
        let config = intone::ChunkConfig {
            min_chars: Some(vec![0]),
            ..Default::default()
        };
        let mut stream = intone::StreamChunker::new(config, "auto").unwrap();
        let mut out: Vec<Vec<String>> = deltas
            .iter()
            .map(|d| stream.push(d).into_iter().map(|c| c.text).collect())
            .collect();
        out.push(stream.flush().into_iter().map(|c| c.text).collect());
        out
    };

    // "OK." could be anything, so it waits for the sentence that settles it.
    assert_eq!(
        run(&["OK. D", "as macht 12 Euro. Bis", " morgen!"]),
        [
            vec![],
            vec!["OK.".to_string(), "Das macht zwölf Euro.".into()],
            vec![],
            vec!["Bis morgen!".into()],
        ]
    );
    // Clear from the start: no delay.
    assert_eq!(run(&["Guten Morgen! E", "s ist 9 Uhr."])[0], ["Guten Morgen!"]);

    // Never clear: gives up after a while and reads it as English.
    let digits = run(&["1 2 3. "; 20]);
    let first = digits.iter().position(|chunks| !chunks.is_empty()).unwrap();
    assert!((5..20).contains(&first), "{first}");
    assert_eq!(digits[first][0], "one two three.");
}

#[test]
fn expand_false_skips_rule_expansion_but_keeps_pipeline() {
    let opts = Options {
        lang: "auto".into(),
        expand: false,
        markdown: Markdown::Strip,
        tags: Tags {
            ssml: TagMode::Strip,
            parenthesized: TagMode::Strip,
            ..Default::default()
        },
        lexicon: Lexicon::from([("kubectl", Entry::respell("kube control"))]),
        ..Default::default()
    };

    // Keeps numbers, dates, currencies, and abbreviations untouched while still cleaning emojis,
    // stripping Markdown & tags, and applying custom lexicon overrides.
    assert_eq!(
        normalize(
            r#"Run **kubectl** 👍 at 123 Oak Dr. on 04/05/2026 for $12.50 <break time="500ms"/> (sighs)!"#,
            &opts,
        )
        .unwrap(),
        "Run kube control at 123 Oak Dr. on 04/05/2026 for $12.50!"
    );

    // Chunking still protects abbreviations & paragraphs without rewriting numbers.
    let chunks = chunk(
        "Dr. Chen paid $12.50 on 04/05/2026.\n\nSee **kubectl** docs.",
        80,
        &opts,
    )
    .unwrap();
    assert_eq!(
        texts(&chunks),
        ["Dr. Chen paid $12.50 on 04/05/2026.", "See kube control docs."]
    );

    // Streaming with lang="auto" + expand=false does NOT wait 80 chars for language detection.
    let mut stream = StreamChunker::new(
        ChunkConfig {
            min_chars: Some(vec![0]),
            ..Default::default()
        },
        &opts,
    )
    .unwrap();
    let first = stream.push("OK. Next is $5.");
    assert_eq!(texts(&first), ["OK."]);
    let rest = stream.flush();
    assert_eq!(texts(&rest), ["Next is $5."]);
}
