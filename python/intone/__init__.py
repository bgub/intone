"""intone — Fast, zero-ML-dependency multilingual TTS text normalizer & English POS tagger."""

from intone._native import (
    SUPPORTED_LANGUAGES,
    EnPosTagger,
    StreamChunker,
    chunk,
    detect_language,
    is_supported_language,
    normalize,
    normalize_with_spans,
    pos_tag,
    spoken_len,
    strip_markdown,
    tokenize_en,
)

__version__ = "0.2.0"

__all__ = [
    "__version__",
    "SUPPORTED_LANGUAGES",
    "normalize",
    "normalize_with_spans",
    "chunk",
    "StreamChunker",
    "pos_tag",
    "EnPosTagger",
    "detect_language",
    "spoken_len",
    "strip_markdown",
    "tokenize_en",
    "is_supported_language",
]
