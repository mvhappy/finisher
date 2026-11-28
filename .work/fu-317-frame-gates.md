# fu-317-frame-gates

Goal: #317 reopened (owner 2026-11-28), lane D's test side: the frame gate requires compositor-drawn frames (client-path.spec.ts drawnHalf), and skew row S2 checks a drawn frame after the skew.probe record (plan: "still follows and draws frames").
Status: compositor-only frame gate and S2 drawn half done; integration merged (b8f4a4653); skew-edits.json gains model 15 (integration's skew rows were red: no edit for NEXT=15) with a unit test.
Next step: client gates on 60d0aa098 in three shells on worker2 (running); then land submit --issue 317 and land wait.
Blockers/questions: none (l4-6f-t25-windows landed and is merged).
Review: Claude Opus 5.5 (codex_o out until 29 Nov 07:32; orch c13031 option 3): no blockers; optional findings 1, 2 and 4 fixed in 60d0aa098; 3 is the pending run.
Last verification: worker2 at 32fd437fa: gates 59/59; client-path 1/1 in chromium, electron, electron-open-codecs; skew 5/11 (all 6 failures: missing model 15, now fixed); harness-skew-edits.test.ts red without fix, green with.
