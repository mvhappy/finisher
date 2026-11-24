# fu-468-toolbox-coverage

Goal: #468 — AudioToolbox decode coverage for HE-AAC v2 and multichannel order; output layout
from the converter's own report, never the compressed format's tag.

Status: implemented on top of sp4c-edit-breadth; not merged (the integrator merges).

Next step: review, then merge into sp4c-edit-breadth; close #468 citing the merge commit.

Blockers/questions: none.

Last verification (macOS): `cargo test -p fin-codecs --test audio_toolbox` 14 passed;
`cargo test -p fin-codecs --lib toolbox` 3 passed; clippy -p fin-codecs --all-targets
-D warnings clean; cargo fmt --check clean; scripts/check-file-size.mjs clean.
