# fu-780-skew-tmp-realpath

Goal: scripts/build-skew-next.test.mjs passes on macOS, where the temp dir is under a link (#780).
Status: fix committed; not merged.
Next step: review, then merge into sp4c-edit-breadth and close #780.
Blockers/questions: none.
Last verification: node --test scripts/build-skew-next.test.mjs 5/5 (2 failed before); pnpm test:gates 940 pass, 0 fail; pnpm gates pass.
