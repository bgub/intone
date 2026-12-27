# `intone` Asset Licenses & Attribution

All bundled assets in this crate are derived exclusively from permissively licensed open-source projects (zero GPL, zero CC-BY-SA):

1. `en_pos.bin.gz`
   - Description: Compact int8 Averaged Perceptron English POS tagger (`PPOS` v1) for heteronym disambiguation
   - Teacher model: `spaCy en_core_web_trf` 3.8.0 (Explosion AI, trained on commercially licensed OntoNotes 5)
     - License: MIT License (https://github.com/explosion/spacy-models/releases/tag/en_core_web_trf-3.8.0)
   - Unlabeled English distillation text: Public Domain works (pre-1928 Project Gutenberg English prose & science, U.S. Presidential State of the Union & Inaugural Addresses under 17 U.S.C. § 105) plus original CC0-1.0 modern conversational/technical contrast sentences
   - Asset License: Apache License 2.0 / MIT compatible (zero GPL, zero CC-BY-SA)
