# arch-312-315-design (#312 arch D46, #315 arch D48) — design only

Goal: record the plugin-protocol version and named-handle design (#312) and the public stage ABI (#315); implementation waits for parked branches (processes.ts, fin-plugin-api context; compositor) and 8H.

Status: designs recorded after Fable and one Codex review; two points open for the owner.

Next step: Codex review of the docs, then land; comment on #312 and #315 and leave both open.

Blockers/questions: two owner questions (plan, end of Task 5): (1, #312) how a process learns its handle roots without paths on the wire (recommended: spawn environment FIN_PLUGIN_ROOT_<SCHEME>); (2, #315) the oracle for pack effects under T1/T5 (recommended: a software-adapter GPU render).

Last verification: docs only; gates before landing.
