// The project folder's state, which only `finisherd` writes (arch §27.6; spec §8.10): the same
// names as `fin-sandbox`'s `PROJECT_STATE`, which the agent sandbox and the ACL broker protect.
// Nothing Finisher writes for a person (a look's frames, an export) goes into or at one of them.
export const PROJECT_STATE = [".finisher", "assets", "finisher.project.json", "finisher.rules.json", "finisher.remembered.json"] as const;
