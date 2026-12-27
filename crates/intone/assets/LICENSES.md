# `intone` Asset Licenses & Attribution

All bundled assets in this crate are derived exclusively from permissively licensed sources (zero GPL, zero CC-BY-SA):

1. `en_pos.bin.gz`
   - Description: Compact int8 Averaged Perceptron English POS tagger (`PPOS` v1) for heteronym disambiguation
   - Teacher model: `spaCy en_core_web_trf` 3.8.0 (Explosion AI, trained on commercially licensed OntoNotes 5)
     - License: MIT License (https://github.com/explosion/spacy-models/releases/tag/en_core_web_trf-3.8.0)
   - Unlabeled English distillation text: Public Domain works (pre-1928 Project Gutenberg English prose & science, U.S. Presidential State of the Union & Inaugural Addresses under 17 U.S.C. § 105) plus original CC0-1.0 modern conversational/technical contrast sentences
   - Asset License: Apache License 2.0 / MIT compatible (zero GPL, zero CC-BY-SA)

2. `lang_profiles.txt`
   - Description: Letter-trigram and word frequency scores per language, used by language detection
   - Source: Sentences from Tatoeba (https://tatoeba.org) by its contributors, reduced to frequency scores by `tools/build_lang_profiles.py`
     - License: CC BY 2.0 France (https://creativecommons.org/licenses/by/2.0/fr/)
