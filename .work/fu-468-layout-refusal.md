# fu-468-layout-refusal
Goal: refuse unreported multichannel AAC order at the decoder with the report in details (#468 leftover).
Status: implemented; unit tests pass.
Next step: find why audio_toolbox toolbox_gapless_lengths fails deterministically with this change (passes on base; flips with unrelated code changes).
Blockers/questions: none.
Last verification: cargo test -p fin-codecs --lib toolbox 4/4; --test audio_toolbox 13/14.
