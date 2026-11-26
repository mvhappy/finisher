# fu-133-look-hw-flag

Goal: `media.look` reports the `hw` of the decoder that opened, not the first candidate's (#133).
Status: fix and test committed; not merged.
Next step: review, then merge into sp4c-edit-breadth and close #133.
Blockers/questions: none.
Last verification: media_diag + media_look (test-hooks) pass; the new test fails on the old code (dav1d, hw true); vitest media-look + media-journal pass; pnpm gates (57) pass.
