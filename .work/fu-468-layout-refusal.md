# fu-468-layout-refusal
Goal: refuse unreported multichannel AAC order at the decoder with the report in details (#468 leftover).
Status: implemented and documented (spec 6 §27 as built); decode stack-alignment variance recorded, not pinned.
Next step: review and merge into sp4c-edit-breadth.
Blockers/questions: none.
Last verification: cargo test -p fin-codecs --lib toolbox 4/4; --test audio_toolbox 14/14 (x3); clippy clean.
