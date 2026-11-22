# arch-358-purge-journal

Goal: #358, find what the journal holds after diagnostics.purge in a loaded e2e run, and fix its cause.
Status: done, test first: purge(All) drops the open stats window and the unreported drops; the server does not time diagnostics.purge; e2e checks both purges by their contract, names leftovers and waits out in-flight jobs (the media.capabilities probe, the named cause).
Next step: full set on the final tip, land.
Blockers/questions: none.
Last verification: e2e auth 48/48 (8 at once) after the review fixes; Codex re-check no blockers (races filed as #455).
