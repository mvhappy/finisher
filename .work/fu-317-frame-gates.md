# fu-317-frame-gates

Goal: #317 reopened (owner 2026-11-28), lane D's test side: the frame gate requires compositor-drawn frames (client-path.spec.ts drawnHalf), and skew row S2 checks a drawn frame after the skew.probe record (plan: "still follows and draws frames").
Status: 7b6576ed5 — harness offers the compositor only; frame/pending/presence steps assert it; S2 partial row seeds a clip and checks a compositor-drawn frame after the partial record; helpers in harness/drawn.ts.
Next step: gates; run client-path + skew specs in the three shells (FIN_REQUIRE_BROWSER=1 FIN_REQUIRE_BROWSER_GPU=1, nice 10); Codex review; queue.
Blockers/questions: client-path.spec.ts is also changed by l4-6f-t25-windows (queued, near line 347): add the spec line after it lands, then re-merge integration.
Last verification: harness tsc --noEmit clean.
