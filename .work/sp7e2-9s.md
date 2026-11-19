# sp7e2-9s — 7E Task 9S (Codex's own shell, the guardian, modes)

Goal: plan 2026-11-18 auto-modes §3.3 (Task 9S) with §3.2, §3.5, §3.6–3.8, AM-1…AM-18, Q-W.

Status: built and committed (launch/probe/proof/protocol/notices/known-safe/fake/plan 7E);
#259 decided (no filter variant) and commented; 22 TS mutants killed.

Next step: full Linux set at head; then delete this file, open the Gitea issues below.

Blockers/questions (to become Gitea issues at the end):
- Codex 0.167.0 has no built-in known-safe list (exec_policy.rs): known-safe.ts is empty; Q4(a)
  recording is vacuous on the pin. A user's exec-policy allow rule runs a command unasked and
  unsandboxed in either mode (Task 10's backstop sees it as stray in manual mode).
- No bwrap on a host → Codex's sandbox unavailable even `direct` (Finisher never ships the LGPL
  bwrap): every session there takes AM-8's fallback. README/spec trade-off (AM-0/Task 19 text).
- Probe host sandbox has no `fin` endpoint under the launcher (sandbox.ts): (c) may be refused by
  Finisher's profile, not Codex's; harmless today (fallback anyway), revisit with READY.
- cli/shell-words.ts has no general word splitter: bash -lc parsing deferred to a pin with a list.
- Left to Task 10: session answering manual-mode requests; fileChange → apply_patch {changes}.

Last verification: Codex TS suites, fake-codex Rust tests, real-binary probe (direct+launcher).
