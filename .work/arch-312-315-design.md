# arch-312-315-design (#312 arch D46, #315 arch D48) — design only

Goal: record the plugin-protocol version and named-handle design (#312) and the public stage ABI (#315); implementation waits for parked branches (processes.ts, fin-plugin-api context; compositor) and 8H.

Status: plan Tasks 4 and 5 written; Fable review done (no owner escalation); specs updated (plugins §3.2, §3.4–§3.6, §10.4; media §5.1, §13.2; first-class §3.3, §3.14, §7.1).

Next step: Codex review of the docs, then land; comment on #312 and #315 and leave both open.

Blockers/questions: for the owner's awareness (not blocking): pack effects have no CPU reference twin, so the T1 cross-adapter check does not cover them (recommended: a software-adapter oracle, decided in 8H).

Last verification: docs only; gates before landing.
