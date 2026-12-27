#!/usr/bin/env python3
"""Build crates/intone/assets/lang_profiles.txt, the frequency tables behind detect_language.

Counts letter trigrams and whole words in Tatoeba sentences (https://tatoeba.org, CC BY 2.0) and
keeps the most frequent ones per language, scored by log-frequency. Every tenth sentence (by hash)
is left out; `--held-out FILE` writes those as `lang<TAB>text` for measuring accuracy.

    python3 tools/build_lang_profiles.py --cache /tmp/tatoeba [--held-out held_out.tsv]
"""

import argparse
import bz2
import math
import random
import re
import urllib.request
import zlib
from collections import Counter
from pathlib import Path

URL = "https://downloads.tatoeba.org/exports/per_language/{0}/{0}_sentences.tsv.bz2"
OUT = Path(__file__).parent.parent / "crates/intone/assets/lang_profiles.txt"

# Languages compete only within a script. Unsupported ones are there so that Danish comes back as
# "unknown" instead of Swedish.
GROUPS = {
    "latin": {
        "en": "eng", "fr": "fra", "es": "spa", "pt": "por", "de": "deu", "cs": "ces",
        "it": "ita", "pl": "pol", "nl": "nld", "sv": "swe", "tr": "tur", "vi": "vie", "id": "ind",
        "da": "dan", "no": "nob", "fi": "fin", "ro": "ron", "hu": "hun", "ca": "cat", "sk": "slk",
        "hr": "hrv", "tl": "tgl", "lt": "lit", "et": "est", "is": "isl", "sw": "swh",
    },
    "cyrillic": {
        "ru": "rus", "uk": "ukr", "bg": "bul", "be": "bel", "sr": "srp", "mk": "mkd",
    },
    "arabic": {"ar": "ara", "fa": "pes", "ur": "urd"},
}  # fmt: skip
SUPPORTED = set("en fr es pt de cs it pl nl sv tr vi id ru uk ar fa ur".split())
UNSCORED = {"hi": "hin", "bn": "ben", "th": "tha", "zh": "cmn", "yue": "yue", "ja": "jpn", "ko": "kor"}

# Features kept for languages intone supports, and for those it only needs to rule out.
SUPPORTED_SIZE = {"trigrams": 400, "words": 100}
OTHER_SIZE = {"trigrams": 300, "words": 50}
SENTENCES = 80_000
FLOOR = -9.0  # log-frequency worth 0 points
SCALE = 2  # points per nat

# Common one-word messages that are too rare in full sentences to make the tables.
GREETINGS = {
    "en": "hello hi hey thanks thank welcome goodbye bye yeah yes okay please sorry",
    "fr": "bonjour bonsoir salut merci oui voilà désolé bienvenue",
    "es": "hola gracias buenos buenas adiós sí vale",
    "pt": "olá obrigado obrigada tchau sim desculpe",
    "de": "hallo danke bitte nein tschüss willkommen entschuldigung genau",
    "cs": "ahoj děkuji ano prosím čau dobrý",
    "it": "ciao grazie buongiorno buonasera prego arrivederci certo",
    "pl": "cześć dziękuję tak dzień proszę witaj",
    "nl": "hoi dank bedankt goedemorgen alsjeblieft nee welkom",
    "sv": "hej tack hallå nej välkommen",
    "tr": "merhaba teşekkürler evet hayır günaydın selam",
    "vi": "chào vâng cảm ơn",
    "id": "halo selamat terima kasih tidak iya",
}
GREETING_POINTS = 18  # enough to decide a one-word message

# Tatoeba's stock characters and places.
NAMES = set(
    "tom tomás toma toms tomas tomasz mary maria maria's marie marii marias mária john boston sami "
    "layla ziri fadil yanni skura australia том тома тому томом мэри мері марія мария "
    "توم مريم سامي تام مری ماری ٹام".split()
)


def words(text):
    text = text.lower().replace("’", "'")
    return re.findall(r"[^\W\d_]+(?:['̀-ًͯ-ٰ‌]+[^\W\d_]+)*", text)


def features(word):
    padded = f"_{word}_"
    yield from (padded[i : i + 3] for i in range(len(padded) - 2))
    if len(word) > 1:
        yield padded


def sentences(code, cache):
    path = cache / f"{code}.tsv.bz2"
    if not path.exists():
        urllib.request.urlretrieve(URL.format(code), path)
    rows = bz2.open(path, "rt", encoding="utf-8").read().split("\n")
    found = {row.split("\t")[2].strip() for row in rows if row.count("\t") >= 2}
    if code == "srp":  # Serbian is written in both scripts.
        found = {s for s in found if re.search("[а-я]", s)}
    return sorted(found)


def is_held_out(sentence):
    return zlib.crc32(sentence.encode()) % 10 == 0


def profile(lang, train):
    size = SUPPORTED_SIZE if lang in SUPPORTED else OTHER_SIZE
    counts = Counter()
    for sentence in train:
        for word in words(sentence):
            if word not in NAMES:
                counts.update(features(word))
    total = sum(n for f, n in counts.items() if len(f) == 3)
    points = {}
    for keep, top in ((lambda f: len(f) == 3, size["trigrams"]), (lambda f: len(f) > 3, size["words"])):
        ranked = sorted((f for f in counts if keep(f)), key=lambda f: (-counts[f], f))
        for f in ranked[:top]:
            points[f] = round(SCALE * (math.log(counts[f] / total) - FLOOR))
    for word in GREETINGS.get(lang, "").split():
        points[f"_{word}_"] = max(points.get(f"_{word}_", 0), GREETING_POINTS)
    by_points = {}
    for f, p in points.items():
        if p > 0:
            by_points.setdefault(p, []).append(f)
    return " ".join(f"{p}:{','.join(sorted(fs))}" for p, fs in sorted(by_points.items(), reverse=True))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cache", type=Path, required=True)
    parser.add_argument("--held-out", type=Path)
    args = parser.parse_args()
    args.cache.mkdir(parents=True, exist_ok=True)

    held_out = []
    lines = [
        "# Generated by tools/build_lang_profiles.py from Tatoeba sentences (tatoeba.org, CC BY 2.0).",
        "# One language per line: points, then the trigrams and words worth that many. `_` ends a word.",
    ]
    for group, langs in {**GROUPS, "": UNSCORED}.items():
        if group:
            lines.append(f"[{group}]")
        for lang, code in langs.items():
            every = sentences(code, args.cache)
            held_out += [f"{lang}\t{s}" for s in every if is_held_out(s)]
            if group:
                train = [s for s in every if not is_held_out(s)]
                random.Random(0).shuffle(train)
                lines.append(f"{lang} {profile(lang, train[:SENTENCES])}")
    OUT.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"{OUT}: {OUT.stat().st_size:,} bytes")
    if args.held_out:
        args.held_out.write_text("\n".join(held_out) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
