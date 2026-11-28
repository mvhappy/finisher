# fu-317-frame-gates

Goal: #317 reopened (owner 2026-11-28), lane D's test side: the frame gate requires compositor-drawn frames (client-path.spec.ts drawnHalf), and skew row S2 checks a drawn frame after the skew.probe record (plan: "still follows and draws frames").
Status: branch from integration; design for S2's drawn frame in progress.
Next step: harness mounts the player with providers ["compositor"]; spec asserts provider === "compositor"; S2 seeds a clip and draws after the partial record.
Blockers/questions: client-path.spec.ts is also changed by l4-6f-t25-windows (queued, near line 347): add the spec line after it lands, then re-merge integration.
Last verification: none yet.
