// The e2e scenarios' finisherd environment (lib.mjs `serverEnv`): secrets always in files. In
// `auto` each scenario's server stored its data key in the OS keychain (Windows' Credential
// Manager, the macOS Keychain) and nothing removed it; on a Windows host test servers filled the
// store until no entry could be added (6F Task 25, spec §31.1).
import assert from "node:assert/strict";
import { test } from "node:test";
import { serverEnv } from "./lib.mjs";

test("serverEnv keeps the server's secrets in files, over the caller's and the scenario's", () => {
  assert.deepEqual(serverEnv({ FIN_X: "1" }, { PATH: "/bin", FIN_SECRETS: "auto" }), { PATH: "/bin", FIN_X: "1", FIN_SECRETS: "file" });
  assert.equal(serverEnv({ FIN_SECRETS: "keychain" }, {}).FIN_SECRETS, "file");
});
