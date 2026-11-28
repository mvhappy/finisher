# fu-798-resync

Goal: #798 — `resync_after_import_is_a_noop` red for a two-word caption held at both outer edges whose words do not touch.
Status: root cause is the #728-kept blind spot (judge 2026-11-26): only the inner edges lie on the line, so `exact_line` finds none and the span line retimes once. The property now asserts the ruled bound for that case (within the held amounts, then settled); the plan and `exact_line` docs say so.
Next step: run props_builders and transcript_captions; review done (no blockers, optional wording fixed); land via the queue with Task: #798.
Blockers/questions: none (no design change; the ruling stands).
Last verification: props_builders 3/3, resync fuzz 4000 cases, transcript_captions 33/33, clippy -D warnings, fmt.
