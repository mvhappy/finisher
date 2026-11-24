# fu-627-demux-arc
Goal: one VideoTrack per FrameReader: the demuxer holds an Arc the decoder session shares (#627).
Status: reviewed (no blockers); optional items 1, 3, 4 applied.
Next step: review, then land into sp4c-edit-breadth and close #627.
Blockers/questions: none.
Last verification: fin-container demux 12; fin-codecs lib 35 (testing), probe 13 (+3 ignored); clippy, fmt clean.
