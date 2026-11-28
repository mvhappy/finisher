# fu-317-frame-gates

Goal: #317 reopened (owner 2026-11-28), lane D's test side: the frame gate requires compositor-drawn frames (client-path.spec.ts drawnHalf), and skew row S2 checks a drawn frame after the skew.probe record (plan: "still follows and draws frames").
Status: compositor-only frame gate and S2 drawn half done; integration merged (b8f4a4653); skew-edits.json gains model 15 (integration's skew rows were red: no edit for NEXT=15) with a unit test.
Next step: rerun client-path + skew in three shells on worker2 (S2's 1/10 frame unproven); Codex review (running); land via queue.
Blockers/questions: none (l4-6f-t25-windows landed and is merged).
Last verification: worker2 at 32fd437fa: gates 59/59; client-path 1/1 in chromium, electron, electron-open-codecs; skew 5/11 (all 6 failures: missing model 15, now fixed); harness-skew-edits.test.ts red without fix, green with.
