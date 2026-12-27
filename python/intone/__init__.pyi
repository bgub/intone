from typing import Literal, Optional, Sequence, TypedDict, Union

__version__: str
NORMALIZER_VERSION: str
SUPPORTED_LANGUAGES: list[str]

MarkdownMode = Literal["keep", "strip"]
TagPreset = Literal["ssml", "bracketed", "angle_tags", "parenthesized"]
TagMode = Literal["preserve", "strip"]
BreakKind = Literal["none", "clause", "sentence", "paragraph"]

class SpokenEntry(TypedDict, total=False):
    spoken: str
    case_sensitive: bool

class IpaEntry(TypedDict, total=False):
    ipa: str
    case_sensitive: bool

LexiconEntry = Union[str, SpokenEntry, IpaEntry]

class Chunk(TypedDict):
    text: str
    break_after: BreakKind

def normalize(
    text: str,
    lang: str = "en",
    *,
    variety: Optional[str] = None,
    markdown: MarkdownMode = "keep",
    tags: Optional[dict[TagPreset, TagMode]] = None,
    preserve_patterns: Optional[Sequence[str]] = None,
    lexicon: Optional[dict[str, LexiconEntry]] = None,
    ipa_format: str = "markdown",
    known_en_words: Optional[Sequence[str]] = None,
) -> str: ...

def chunk(
    text: str,
    max_chars: int = 280,
    *,
    min_chars: int = 0,
    by_sentence: bool = True,
    weighted: bool = False,
    abbreviations: Optional[Sequence[str]] = None,
    lang: str = "en",
    variety: Optional[str] = None,
    markdown: MarkdownMode = "keep",
    tags: Optional[dict[TagPreset, TagMode]] = None,
    preserve_patterns: Optional[Sequence[str]] = None,
    lexicon: Optional[dict[str, LexiconEntry]] = None,
    ipa_format: str = "markdown",
    known_en_words: Optional[Sequence[str]] = None,
) -> list[Chunk]: ...

class StreamChunker:
    def __init__(
        self,
        lang: str = "en",
        *,
        max_chars: int = 280,
        schedule: Optional[Sequence[int]] = None,
        weighted: bool = False,
        abbreviations: Optional[Sequence[str]] = None,
        variety: Optional[str] = None,
        markdown: MarkdownMode = "keep",
        tags: Optional[dict[TagPreset, TagMode]] = None,
        preserve_patterns: Optional[Sequence[str]] = None,
        lexicon: Optional[dict[str, LexiconEntry]] = None,
        ipa_format: str = "markdown",
        known_en_words: Optional[Sequence[str]] = None,
    ) -> None: ...
    def push(self, delta: str) -> list[Chunk]: ...
    def flush(self) -> list[Chunk]: ...
    def reset(self) -> None: ...

def pos_tag(text: str) -> list[tuple[str, str]]: ...

class EnPosTagger:
    @staticmethod
    def embedded() -> EnPosTagger: ...
    @staticmethod
    def from_file(path: str) -> EnPosTagger: ...
    @staticmethod
    def from_bytes(data: bytes) -> EnPosTagger: ...
    def tag(self, tokens: Sequence[str]) -> list[str]: ...
    def tag_text(self, text: str) -> list[tuple[str, str]]: ...

def detect_language(text: str) -> Optional[str]: ...
def spoken_len(text: str) -> int: ...
def clean_text(text: str, lang: str = "en") -> str: ...
def strip_markdown(text: str) -> str: ...
def split_by_chars(
    text: str,
    max_chars: int = 280,
    *,
    by_sentence: bool = True,
    min_chars: int = 0,
) -> list[tuple[str, bool]]: ...
def tokenize_en(text: str) -> list[str]: ...
def is_supported_language(lang: str) -> bool: ...
