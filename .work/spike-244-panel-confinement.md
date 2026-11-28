# spike-244-panel-confinement

Goal: spike S-UI1 (#244), plugin panel confinement on the pinned Electron; result recorded in plugins spec §5.8, §5.16 and Q7 and in arch §24 (b).
Status: spike run and result written. Merged home/p5-plugin-plans (plugins spec rev 15, in the land queue), so §5.8 is edited on rev 15. Not merged to integration.
Next step: coordinator review and landing (after p5-plugin-plans lands, or together with it).
Blockers/questions: owner decides the panel shape (a view and partition per panel instance; the iframe in the host's page fails focus) and whether to take app-wide host-resolver-rules for DNS prefetch.
Last verification: 2026-11-28, Electron 45.2.3 on macOS 27, harness configs C0 to C3b, C1fo, C2fo, the allow-forms runs, memory and hog runs; the harness is in archive/ and is not committed.
