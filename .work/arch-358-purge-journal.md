# arch-358-purge-journal

Goal: #358, find what the journal holds after diagnostics.purge in a loaded e2e run, and fix its cause.
Status: done, test first: purge(All) drops the open stats window and the unreported drops; the server does not time diagnostics.purge; e2e checks both purges by their contract and names leftovers.
Next step: Codex review, full set, land.
Blockers/questions: none.
Last verification: fin-journal all pass; diagnostics.test 20/20; e2e auth 36/36 (6 at once) on pre-fix binaries after the e2e change; 1/36 before it (step 1's before purge, 11 entries).
