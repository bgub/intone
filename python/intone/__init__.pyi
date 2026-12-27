from typing import Literal, Optional, Sequence, TypedDict, Union

__version__: str
NORMALIZER_VERSION: str
SUPPORTED_LANGUAGES: list[str]

MarkdownMode = Literal["keep", "strip"]
TagKind = Literal["ssml", "bracketed", "angle_tags", "parenthesized"]
TagMode = Literal["preserve", "strip", "text"]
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
    expand: bool = True,
    markdown: MarkdownMode = "keep",
    tags: Optional[dict[TagKind, TagMode]] = None,
    preserve_patterns: Optional[Sequence[str]] = None,
    lexicon: Optional[dict[str, LexiconEntry]] = None,
    ipa_format: str = "markdown",
    known_en_words: Optional[Sequence[str]] = None,
) -> str: ...

def chunk(
    text: str,
    max_chars: int = 280,
    *,
    min_chars: Union[int, Sequence[int], None] = None,
    abbreviations: Optional[Sequence[str]] = None,
    lang: str = "en",
    expand: bool = True,
    markdown: MarkdownMode = "keep",
    tags: Optional[dict[TagKind, TagMode]] = None,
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
        min_chars: Union[int, Sequence[int], None] = None,
        abbreviations: Optional[Sequence[str]] = None,
        expand: bool = True,
        markdown: MarkdownMode = "keep",
        tags: Optional[dict[TagKind, TagMode]] = None,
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

def detect_language(text: str) -> Optional[str]:
    """`None` if the text is too short or ambiguous to tell, or in an unsupported language."""
def spoken_len(text: str) -> int: ...
def clean_text(text: str, lang: str = "en") -> str: ...
def strip_markdown(text: str) -> str: ...
def tokenize_en(text: str) -> list[str]: ...
def is_supported_language(lang: str) -> bool: ...
