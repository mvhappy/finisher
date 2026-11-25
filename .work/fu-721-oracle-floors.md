# fu-721-oracle-floors

Goal: #721 residuals in the seen-rev property oracle, test-only (`crates/fin-core/src` unchanged).

Status:
- Items 1-2: floors are a measured mean less four measured deviations (`Share`, `floor`), per runner; shares, deviations and least runs recorded by each constant (seeds 1-200 x 4096, 1-400 x 512).
- Item 3: LINKED counts only compared cases; run_linked's passed share falls from 2.7-3.7% to 0.6-1.6%.
- Item 4: fixed case `an_internal_record_of_ours_is_hoisted_without_the_gate`; fails with the Internal half of `unjudged` dropped.
- Item 5 and nits done (excuse reads `shifted`; `Hoisted` doc; gated share re-measured, 25.5%).

Next step: review, then merge into sp4c-edit-breadth.

Blockers/questions:
- Base fails the oracle at 4096 cases on seeds outside 1-20 (also without this branch): mixed 145, 152, 184; placement 57, 105, 198; put-back 103. Five are "ours removes below bob's records what his record changes" on a Transition; placement 57 (a slide) and 198 (an insert on t4) differ. Needs an issue.

Last verification: see the commit message.
