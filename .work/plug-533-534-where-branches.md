# plug-533-534-where-branches

- Goal: #533 where.branch reads review.request's source/into; #534 where.branch reads a submitted job's params branch (by its kind's declaration).
- Status: implemented (subagent, checked); Codex review and gates running.
- Design (from the tests): RpcRule.branchFields?: [{field, default?: "main"}] for where.branch only (review.request: source, into default main; never writes/targets); KindSpec.branchFields required for an RPC kind that requires a project ([] = none); the policy input gets facts.kindBranchFields for jobs.submit, read from params with the default only when the job names its project.
- Next step: act on review; land.
- Blockers/questions: none.
- Last verification: after re-merge: vitest rules, chain, jobs, policy-gate, scopes 448 ok; typecheck ok; gates 54/54.
