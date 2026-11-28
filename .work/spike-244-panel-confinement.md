# spike-244-panel-confinement

Goal: spike S-UI1 (#244), plugin panel confinement on the pinned Electron; result recorded in plugins spec §5.8, §5.16, §6.4 and Q7 and in arch §24 (b).
Status: spike run, result, review fixes, the 2026-11-28 decisions (Q1 view and partition per panel, Q2 MAP * ~NOTFOUND, web client gets no panels) and the follow-up checks written. The branch sits on the tip of home/p5-plugin-plans (plugins spec rev 15). Not merged to integration.
Next step: coordinator review and landing (land entry resubmitted).
Blockers/questions: Q2 as decided breaks the host page's loopback connection to finisherd; the loopback-only EXCLUDE needs the decider's OK. Owed: Windows 11 and Linux runs; on an unlocked screen, the real-input, overlap-pixel, drop and accessibility-tree checks; the budget's values.
Last verification: 2026-11-28, Electron 45.2.3 on macOS 27: eight shell configurations, plus filter-only, allow-forms, memory, hog, resolver-rule and tab-order runs. The spike harness is not committed.
