# fu-84-qos-deadlines

Goal: Gitea #84 as decided: deadlines scale with the worker's QoS class (×20 at macOS
background, ×1 elsewhere); a request that joins a running background job promotes it to utility.

Status: implemented (fin_jobs::qos, `promote {}` host message, host hung scale, fin-codecs hang
scale source, engine/join promotion, test.qos kind); spec 5 §6.2 as-built line written.

Next step: load comparison of media-proxy / media-look-proxy (before on the base, after here).

Blockers/questions: none.

Last verification: see the latest commit message.
