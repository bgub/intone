"""intone — Fast, zero-ML-dependency multilingual TTS text normalizer & English POS tagger."""

from intone._native import (
    NORMALIZER_VERSION,
    SUPPORTED_LANGUAGES,
    EnPosTagger,
    StreamChunker,
    chunk,
    clean_text,
    detect_language,
    is_supported_language,
    normalize,
    pos_tag,
    split_by_chars,
    spoken_len,
    strip_markdown,
    tokenize_en,
)

__version__ = "0.1.0"

__all__ = [
    "__version__",
    "NORMALIZER_VERSION",
    "SUPPORTED_LANGUAGES",
    "normalize",
    "chunk",
    "StreamChunker",
    "pos_tag",
    "EnPosTagger",
    "detect_language",
    "spoken_len",
    "clean_text",
    "strip_markdown",
    "split_by_chars",
    "tokenize_en",
    "is_supported_language",
]
