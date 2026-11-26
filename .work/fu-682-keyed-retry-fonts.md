# fu-682-keyed-retry-fonts

Goal: a keyed retry of a font-planning write echoes `resolved.fonts` as its first answer did (#682).
Status: fix and tests committed; not merged.
Next step: review, then merge into sp4c-edit-breadth and close #682.
Blockers/questions: notes on a retry come from `fonts.plan` with no ops on the head now: equal to the first answer while the head is the commit; omitted if `fonts.plan` fails.
Last verification: cargo test -p fin 832 pass, 0 fail (new unit test and 2 updated keyed tests fail on the old builder); cli_idem_echo full comparison restored; pnpm gates pass.
