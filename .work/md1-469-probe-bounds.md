# md1-469-probe-bounds
Goal: #469, every probe parser reads only the bytes FileMeta.size captured (includes the audio EOF fix of sp6c-probe-eof).
Status: implemented; fin-probe tests and clippy pass.
Next step: Codex review, then land into sp4c-edit-breadth and delete sp6c-probe-eof.
Blockers/questions: none.
Last verification: cargo test -p fin-probe (103 pass); clippy -p fin-probe --all-targets clean.
