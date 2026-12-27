"""Zero-dependency CLI entrypoint for intone (`intone [OPTIONS] [TEXT...]`)."""

from __future__ import annotations

import argparse
import json
import sys
from typing import Any, Optional, Sequence

import intone


def _parse_kv(spec: str, sep: str, label: str) -> tuple[str, str]:
    if sep not in spec:
        raise ValueError(f"Expected {label} separated by {sep!r}, got {spec!r}")
    left, right = spec.split(sep, 1)
    return left, right


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        prog="intone",
        description="Fast multilingual TTS text normalizer, chunker, and English POS tagger.",
    )
    p.add_argument("text", nargs="*", help="Input text (reads stdin if omitted)")
    p.add_argument("-l", "--lang", default="en", help="Target ISO-639 language code or 'auto' (default: en)")
    p.add_argument("--variety", default=None, help="Regional variety (e.g. en-US, en-GB, en-AU)")
    p.add_argument("-m", "--markdown", action="store_true", help="Strip Markdown formatting")
    p.add_argument(
        "-t",
        "--tags",
        action="append",
        default=[],
        metavar="PRESET:MODE",
        help="Tag rule preset:mode (repeatable; e.g. bracketed:preserve, ssml:strip)",
    )
    p.add_argument(
        "-r",
        "--replace",
        action="append",
        default=[],
        metavar="TERM=SPOKEN",
        help="Case-insensitive spoken respelling override (repeatable)",
    )
    p.add_argument(
        "--ipa",
        action="append",
        default=[],
        metavar="TERM=IPA",
        help="Case-sensitive IPA pronunciation override (repeatable)",
    )
    p.add_argument(
        "--ipa-format",
        default="markdown",
        help="IPA format: markdown|ssml|slashes|raw|template (default: markdown)",
    )
    p.add_argument("-c", "--chunk", action="store_true", help="Split into TTS chunks")
    p.add_argument("--max-chars", type=int, default=280, help="Maximum length per chunk (default: 280)")
    p.add_argument("--min-chars", type=int, default=0, help="Minimum length before flushing (default: 0)")
    p.add_argument("--pack", action="store_true", help="Pack multiple sentences up to --max-chars")
    p.add_argument("--weighted", action="store_true", help="Weight CJK/Hangul syllables at 2.5x Latin chars")
    p.add_argument(
        "--abbrev",
        action="append",
        default=[],
        metavar="WORD",
        help="Custom non-splitting abbreviation (repeatable; e.g. Art., q.d.)",
    )
    p.add_argument("--stream", action="store_true", help="Stream-chunk line-by-line from stdin (or text)")
    p.add_argument("--schedule", default=None, help="Comma-separated streaming ramp (default: 20,60,120)")
    p.add_argument("--detect", action="store_true", help="Detect language of input")
    p.add_argument("--pos", action="store_true", help="Run embedded English POS tagger")
    p.add_argument("--json", action="store_true", help="Emit JSON output")
    p.add_argument("-V", "--version", action="version", version=f"intone {intone.__version__}")
    return p


def _emit_stream_chunks(chunks: Sequence[dict[str, Any]], as_json: bool) -> None:
    for c in chunks:
        if as_json:
            print(json.dumps(c, ensure_ascii=False), flush=True)
        else:
            print(c["text"], flush=True)


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    try:
        tags: Optional[dict[str, str]] = None
        if args.tags:
            tags = {}
            for spec in args.tags:
                preset, mode = _parse_kv(spec, ":", "PRESET:MODE")
                tags[preset] = mode

        lexicon: Optional[dict[str, Any]] = None
        if args.replace or args.ipa:
            lexicon = {}
            for spec in args.replace:
                term, spoken = _parse_kv(spec, "=", "TERM=SPOKEN")
                lexicon[term] = spoken
            for spec in args.ipa:
                term, ipa = _parse_kv(spec, "=", "TERM=IPA")
                lexicon[term] = {"ipa": ipa, "case_sensitive": True}

        schedule: Optional[list[int]] = None
        if args.schedule is not None:
            schedule = [int(x.strip()) for x in args.schedule.split(",") if x.strip()]

        common_kwargs: dict[str, Any] = dict(
            lang=args.lang,
            variety=args.variety,
            markdown="strip" if args.markdown else "keep",
            tags=tags,
            lexicon=lexicon,
            ipa_format=args.ipa_format,
        )

        if args.stream:
            stream = intone.StreamChunker(
                max_chars=args.max_chars,
                schedule=schedule,
                weighted=args.weighted,
                abbreviations=args.abbrev or None,
                **common_kwargs,
            )
            if args.text:
                _emit_stream_chunks(stream.push(" ".join(args.text)), args.json)
            else:
                for line in sys.stdin:
                    _emit_stream_chunks(stream.push(line), args.json)
            _emit_stream_chunks(stream.flush(), args.json)
            return 0

        text = " ".join(args.text) if args.text else sys.stdin.read()

        if args.detect:
            lang = intone.detect_language(text)
            if args.json:
                print(json.dumps({"lang": lang}, ensure_ascii=False))
            elif lang is not None:
                print(lang)
            return 0

        if args.pos:
            tagged = intone.pos_tag(text)
            if args.json:
                print(json.dumps([{"token": w, "tag": t} for w, t in tagged], ensure_ascii=False))
            else:
                print(" ".join(f"{w}/{t}" for w, t in tagged))
            return 0

        if args.chunk:
            chunks = intone.chunk(
                text,
                max_chars=args.max_chars,
                min_chars=args.min_chars,
                by_sentence=not args.pack,
                weighted=args.weighted,
                abbreviations=args.abbrev or None,
                **common_kwargs,
            )
            if args.json:
                print(json.dumps(chunks, ensure_ascii=False))
            else:
                for c in chunks:
                    print(c["text"])
            return 0

        out = intone.normalize(text, **common_kwargs)
        if args.json:
            print(json.dumps(out, ensure_ascii=False))
        else:
            print(out)
        return 0
    except ValueError as exc:
        print(f"intone: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
