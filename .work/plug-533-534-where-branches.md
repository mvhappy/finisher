# plug-533-534-where-branches

- Goal: #533 where.branch reads review.request's source/into; #534 where.branch reads a submitted job's params branch (by its kind's declaration).
- Status: implemented (subagent, checked); Codex review and gates running.
- Design (from the tests): RpcRule.branchFields?: [{field, default?: "main"}] for where.branch only (review.request: source, into default main; never writes/targets); KindSpec.branchFields required for an RPC kind that requires a project ([] = none); the policy input gets facts.kindBranchFields for jobs.submit, read from params with the default only when the job names its project.
- Next step: act on review; land.
- Blockers/questions: none.
- Last verification: vitest agent-rules, chain, scopes, jobs, render-minutes etc. 442 ok; contracts 135 ok; typecheck, file-size, registry, generated types ok; hooks-chain fin-binary test needs the fin build (env).
