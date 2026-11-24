# plug-533-534-where-branches

- Goal: #533 where.branch reads review.request's source/into; #534 where.branch reads a submitted job's params branch (by its kind's declaration).
- Status: failing tests committed (agent-rules, chain, jobs/kinds, contracts scopes); implementation next.
- Design (from the tests): RpcRule.branchFields?: [{field, default?: "main"}] for where.branch only (review.request: source, into default main; never writes/targets); KindSpec.branchFields required for an RPC kind that requires a project ([] = none); the policy input gets facts.kindBranchFields for jobs.submit, read from params with the default only when the job names its project.
- Next step: implement in packages/contracts/src/scopes.ts, apps/finisherd/src/agent/rules.ts (resolveFor), jobs/kinds.ts registry check, the chain's policy facts for jobs.submit, media kinds' branchFields; specs; review; land.
- Blockers/questions: none.
- Last verification: none yet (tests expected to fail).
