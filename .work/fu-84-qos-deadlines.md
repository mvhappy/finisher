# fu-84-qos-deadlines

Goal: Gitea #84 as decided: deadlines scale with the worker's QoS class (x20 at macOS
background, x1 elsewhere); a request that joins a background job promotes it to utility.

Status: review findings fixed: promotion kept per job (`Engine.promoted`) so queued, retried and
resumed runs start at utility; a joined queued/paused job takes the joiner's priority;
`promote` required in media wiring; no warm kind at background QoS; spec worst case noted.

Next step: re-review; on merge close #84 citing the merge commit.

Blockers/questions: none.

Last verification: see the review-fix commit message.
