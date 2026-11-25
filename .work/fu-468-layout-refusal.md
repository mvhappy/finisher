# fu-468-layout-refusal
Goal: refuse unreported multichannel AAC order at the decoder with the report in details (#468 leftover).
Status: implemented; toolbox_gapless_lengths flake fixed (AudioToolbox output varies by caller stack alignment; test compares within 1e-6).
Next step: review and merge into sp4c-edit-breadth.
Blockers/questions: owner: pin the converter call's stack alignment for bit-reproducible AAC decodes across builds? (not done)
Last verification: cargo test -p fin-codecs --lib toolbox 4/4; --test audio_toolbox 14/14 (x4); clippy -D warnings clean.
