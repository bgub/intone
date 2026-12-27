import io
import json
import subprocess
import sys

import pytest

import intone
from intone import cli as intone_cli


def test_quick_functions():
    assert len(intone.SUPPORTED_LANGUAGES) == 25
    assert intone.is_supported_language("en")
    assert intone.is_supported_language("ja")
    assert not intone.is_supported_language("xx")
    assert intone.spoken_len("Hello world") == 11
    assert intone.spoken_len("今天天气真好") == 15

    assert (
        intone.normalize("Dr. Chen arrives at 3:45 PM with $12.50.", "en")
        == "Doctor Chen arrives at three forty-five P M with twelve dollars and fifty cents."
    )
    assert intone.detect_language("Guten Morgen, wie geht es dir?") == "de"
    assert intone.normalize("Guten Morgen, es kostet 12,50 €.", "auto") == (
        "Guten Morgen, es kostet zwölf Euro fünfzig."
    )
    assert intone.strip_markdown("Check **bold** and [docs](https://example.com)") == (
        "Check bold and docs"
    )
    assert (
        intone.strip_markdown("Say **Pokka** [Pokka](/pˈoʊkə/) from [guide](/docs/guide/)")
        == "Say Pokka [Pokka](/pˈoʊkə/) from guide"
    )


def test_functional_pipeline_tags_and_lexicon():
    opts = dict(
        lang="en",
        markdown="strip",
        tags={"bracketed": "preserve", "ssml": "preserve", "parenthesized": "strip"},
        lexicon={
            "kubectl": "kube control",
            "API": {"spoken": "A P I", "case_sensitive": True},
            "Pokka": {"ipa": "pˈoʊkə", "case_sensitive": True},
        },
        ipa_format="markdown",
    )

    assert (
        intone.normalize(
            'Run **KUBECTL** API with Pokka [laughs] <break time="500ms"/> for $5 (sighs)!',
            **opts,
        )
        == 'Run kube control A P I with [Pokka](/pˈoʊkə/) [laughs] <break time="500ms"/> for five dollars!'
    )

    # regional tag, preserve_patterns, known_en_words
    assert (
        intone.normalize(
            "HELLO {{USER_42}}, temperature is 10⁻¹².",
            "en-GB",
            preserve_patterns=[r"\{\{[^}]+\}\}"],
            known_en_words=["hello"],
        )
        == "HELLO {{USER_42}}, temperature is ten to the minus twelve."
    )


def test_chunking_with_break_hints_quotes_conjunctions_and_cjk():
    chunks = intone.chunk("Dr. Chen arrived at $5.\n\nNext paragraph.", max_chars=40, lang="en")
    assert len(chunks) == 2
    assert chunks[0] == {"text": "Doctor Chen arrived at five dollars.", "break_after": "paragraph"}
    assert chunks[1] == {"text": "Next paragraph.", "break_after": "none"}

    # Dialogue attribution stays attached
    dialogue = intone.chunk('"Wait!" she shouted. "Come in."', max_chars=100, lang="en")
    assert [c["text"] for c in dialogue] == ['"Wait!" she shouted.', '"Come in."']

    # Conjunction split before "and"
    conj = intone.chunk(
        "The engineering team built a brand new system and shipped it to every customer.",
        max_chars=55,
        lang="en",
    )
    assert [c["text"] for c in conj] == [
        "The engineering team built a brand new system",
        "and shipped it to every customer.",
    ]

    # min_chars merges short interjections with the following sentence
    merged = intone.chunk("Hi. How are you doing today?", max_chars=60, min_chars=15, lang="en")
    assert len(merged) == 1
    assert merged[0]["text"] == "Hi. How are you doing today?"

    # CJK syllables count as 2.5 characters
    zh_chunks = intone.chunk("今天天气真好，我们去公园散步吧。明天也要早起去工作。", max_chars=45, lang="zh")
    assert len(zh_chunks) == 2

    # Custom domain abbreviations prevent unwanted splits
    legal = intone.chunk(
        "See Art. 5 and take q.d. Before noon. Done.",
        max_chars=100,
        abbreviations=["Art.", "q.d."],
        lang="en",
    )
    assert [c["text"] for c in legal] == ["See Art. five and take q.d. Before noon.", "Done."]


def test_stream_chunker():
    stream = intone.StreamChunker("en", markdown="strip", min_chars=[15, 45, 90], max_chars=180)
    emitted = []
    for delta in [
        "Hello **Dr.",
        " Chen**, ",
        "your order is $12.50. ",
        "It arrives at 3:45 PM. ",
        '"Wait!" ',
        "she said. ",
        "See you soon!",
    ]:
        emitted.extend(stream.push(delta))
    emitted.extend(stream.flush())

    assert emitted[0] == {"text": "Hello Doctor Chen,", "break_after": "clause"}
    assert len(emitted[1]["text"]) >= 45
    joined = " ".join(c["text"] for c in emitted)
    assert "twelve dollars and fifty cents" in joined
    assert '"Wait!" she said.' in joined

    # reset() clears state and custom abbreviations carry through streaming
    stream = intone.StreamChunker("auto", min_chars=[5, 60], abbreviations=["Art."])
    de = stream.push("Guten Morgen, es kostet 12,50 €. ") + stream.flush()
    assert "zwölf Euro fünfzig" in " ".join(c["text"] for c in de)

    stream.reset()
    en = stream.push("See Art. 5 for details. Next sentence.") + stream.flush()
    assert [c["text"] for c in en] == ["See Art. five for details.", "Next sentence."]


def test_pos_tagging():
    tagged = intone.pos_tag("She read the book yesterday.")
    assert tagged[1] == ("read", "VBD")

    tagged_present = intone.pos_tag("I like to read books.")
    assert tagged_present[3] == ("read", "VB")

    tagger = intone.EnPosTagger.embedded()
    tokens = intone.tokenize_en("Don't read the wind.")
    assert tokens == ["Don't", "read", "the", "wind", "."]
    assert len(tagger.tag(tokens)) == len(tokens)


def test_invalid_options_raise_value_error():
    with pytest.raises(ValueError):
        intone.normalize("hi", markdown="bogus")
    with pytest.raises(ValueError):
        intone.normalize("hi", tags={"unknown": "strip"})
    with pytest.raises(ValueError):
        intone.normalize("hi", tags={"bracketed": "parse"})
    with pytest.raises(ValueError):
        intone.normalize("hi", ipa_format="invalid")
    with pytest.raises(ValueError):
        intone.normalize("hi", lexicon={"foo": {"bad": "key"}})
    with pytest.raises(ValueError):
        intone.normalize("hi", lexicon={"foo": {"spoken": "a", "ipa": "b"}})
    with pytest.raises(ValueError):
        intone.normalize("hi", preserve_patterns=["[unclosed"])
    with pytest.raises(ValueError):
        intone.EnPosTagger.from_bytes(b"not-a-valid-ppos")


def test_languages_tags_and_dates():
    assert intone.normalize("Custa R$ 5", "pt-BR") == intone.normalize("Custa R$ 5", "pt")
    assert intone.normalize("04/05/2026", "en-US") == "April fifth, twenty twenty-six"
    assert intone.normalize("04/05/2026", "en-GB") == "May fourth, twenty twenty-six"
    for call in (
        lambda: intone.normalize("$5", "english"),
        lambda: intone.chunk("$5", lang="fi"),
        lambda: intone.clean_text("$5", "fi"),
        lambda: intone.StreamChunker("fi"),
    ):
        with pytest.raises(ValueError, match="Unsupported language"):
            call()

    # SSML and bracketed tags survive by default; setting one kind keeps the other defaults
    text = '<break time="500ms"/> [pause=400ms] $5 (sighs)'
    assert intone.normalize(text) == '<break time="500ms"/> [pause=400ms] five dollars (sighs)'
    assert (
        intone.normalize(text, tags={"parenthesized": "strip", "bracketed": "text"})
        == '<break time="500ms"/> [pause=four hundred milliseconds] five dollars'
    )


def test_min_chars_accepts_number_or_ramp():
    text = "One. Two. Three. Four. Five. Six."
    texts = lambda n: [c["text"] for c in intone.chunk(text, 18, min_chars=n)]
    assert len(texts(None)) == 6
    assert texts(18) == ["One. Two. Three.", "Four. Five. Six."]
    assert texts([1, 10]) == ["One.", "Two. Three.", "Four. Five.", "Six."]


def test_python_cli_modes_and_errors(capsys, monkeypatch):
    rc = intone_cli.main(
        [
            "-m",
            "-t",
            "bracketed:preserve",
            "--ipa",
            "Pokka=pˈoʊkə",
            "Run **Pokka** [laughs] for $5.",
        ]
    )
    assert rc == 0
    assert capsys.readouterr().out.strip() == "Run [Pokka](/pˈoʊkə/) [laughs] for five dollars."

    monkeypatch.setattr(sys, "stdin", io.StringIO("See Art. 5. Next sentence.\n"))
    rc = intone_cli.main(["--chunk", "--abbrev", "Art.", "--json"])
    assert rc == 0
    assert json.loads(capsys.readouterr().out) == [
        {"text": "See Art. five.", "break_after": "sentence"},
        {"text": "Next sentence.", "break_after": "none"},
    ]

    monkeypatch.setattr(
        sys,
        "stdin",
        io.StringIO("Hello **Dr. Chen**, your order is $12.50.\nNext line here!\n"),
    )
    rc = intone_cli.main(["-m", "--stream", "--min-chars", "15,60", "--json"])
    assert rc == 0
    lines = [json.loads(line) for line in capsys.readouterr().out.splitlines()]
    assert lines[0] == {"text": "Hello Doctor Chen,", "break_after": "clause"}
    assert "twelve dollars and fifty cents" in lines[1]["text"]

    rc = intone_cli.main(["--pos", "--json", "She read the book yesterday."])
    assert rc == 0
    pos = json.loads(capsys.readouterr().out)
    assert pos[1] == {"token": "read", "tag": "VBD"}

    rc = intone_cli.main(["--detect", "--json", "Guten Morgen, wie geht es dir?"])
    assert rc == 0
    assert json.loads(capsys.readouterr().out) == {"lang": "de"}

    # Invalid argument values return exit code 2
    assert intone_cli.main(["--tags", "missing-colon", "hi"]) == 2
    assert intone_cli.main(["--ipa-format", "bogus", "hi"]) == 2
    assert intone_cli.main(["--lang", "english", "hi"]) == 2
    assert intone_cli.main(["--chunk", "--min-chars", "1,x", "hi"]) == 2

    # Subprocess smoke via `python -m intone.cli`
    proc = subprocess.run(
        [sys.executable, "-m", "intone.cli", "-l", "en-GB", "10⁻¹²"],
        capture_output=True,
        text=True,
        check=True,
    )
    assert proc.stdout.strip() == "ten to the minus twelve"
