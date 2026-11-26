# fu-133-look-hw-flag

Goal: `media.look` and `media.previewFrames` report the `hw` of the decoder that opened, not the first candidate's (#133).
Status: fixes and tests committed; `diag::decodes_in_hardware` removed (no caller left); not merged.
Next step: review, then merge into sp4c-edit-breadth and close #133.
Blockers/questions: none.
Last verification: media_diag + media_look + media_preview_frames (test-hooks) pass; both new tests fail on the old code (dav1d, hw true); vitest media-look + preview-frames pass; pnpm gates pass.
