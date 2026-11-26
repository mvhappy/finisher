# fu-670-style-from-ref

Goal: no builder working id (`MemIds`) reaches a committed op: `style add --from`, and op fields read from the working copy (#670 and its review).
Status: fixes and batch tests committed; not merged.
Next step: review, then merge into sp4c-edit-breadth and close #670.
Blockers/questions: none.
Last verification: each batch repro failed before (st1, t8, lk3, tl1); cargo test -p fin 833 pass, 0 fail; pnpm gates pass.
