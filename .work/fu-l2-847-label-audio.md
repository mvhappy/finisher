# fu-l2-847-label-audio

Goal: the labelling page (#847) plays sound on every browser, iPhone silent switch included.
Status: fix + unit tests done; Chromium browser check 11/11.
Next step: WebKit browser check (Mac), Opus review, regen/gates, land into sp4c-edit-breadth, deploy to owner-labels-847.
Blockers/questions: WebKit cannot run on Linux build host without sudo (missing gtk4/libevent/libavif).
Last verification: node --test scripts/speech-label.test.mjs scripts/speech-labels.test.mjs: 26 pass.
