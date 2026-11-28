# spike-244-panel-confinement

Goal: spike S-UI1 (#244), plugin panel confinement on the pinned Electron; result recorded in plugins spec §5.8, §5.16, §6.4 and Q7 and in arch §24 (b).
Status: spike run, result and review fixes written. The branch sits on the tip of home/p5-plugin-plans (plugins spec rev 15, in the land queue), so §5.8 is edited on rev 15. Not merged to integration.
Next step: coordinator review and landing (after p5-plugin-plans lands, or together with it).
Blockers/questions: owner decides the panel shape (a view and partition per panel instance; the iframe in the host's page fails focus), app-wide host-resolver-rules for DNS prefetch, the web client (panelEgress or desktop-only, Q7) and the panel memory budget's values.
Last verification: 2026-11-28, Electron 45.2.3 on macOS 27: eight shell configurations, plus filter-only, allow-forms, memory and hog runs. The spike harness is not committed.
