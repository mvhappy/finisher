# fu-682-keyed-retry-fonts

Goal: a keyed retry of a font-planning write echoes `resolved.fonts` as its first answer did (#682).
Status: fix and tests committed; not merged.
Next step: review, then merge into sp4c-edit-breadth and close #682.
Blockers/questions: none (notes at the current head are the documented behaviour, arch §9 item 2).
Last verification: cargo test -p fin 833 pass, 0 fail (new unit tests fail on the old builder); cli_idem_echo full comparison restored; pnpm gates pass.
