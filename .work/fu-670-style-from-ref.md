# fu-670-style-from-ref

Goal: `style add --from <ref>` commits the reference as given, never the builder's working id (#670).
Status: fix and batch test committed; not merged.
Next step: review, then merge into sp4c-edit-breadth and close #670.
Blockers/questions: none.
Last verification: the batch test failed before (`from: "st1"`); cargo test -p fin 832 pass, 0 fail; pnpm gates pass.
