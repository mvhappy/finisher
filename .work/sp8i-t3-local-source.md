# sp8i-t3-local-source (#893, 8I Task 3)

Goal: `local` source class; bundled packs may not use `@local` (plan 8I Task 3).

Status: implemented (f29aadd7c, a72c208e4); integration merged, `local` folded into
`fin-plugin-api::provenance` (scope_refusal, content_only, name/parse), private-door allow-list updated.

Next step: targeted tests (fin-plugin-api validate + provenance, fin-node registry vitest), clippy,
Codex review, `land submit --lane a --task 893`.

Blockers/questions: none.

Last verification: check-private-door passes (local); nothing compiled since the merge yet.
