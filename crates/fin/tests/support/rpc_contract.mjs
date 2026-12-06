// Decodes recorded RPC exchanges with the contract's own codecs (`FinRpcs` in
// `packages/contracts`), as finisherd decodes a request (`Schema.toCodecJson` of the payload
// schema, with the RPC's parse options) and `fin`'s client a success, but refusing keys the
// contract does not have. Reads `[{tag, payload, reply?}]` on stdin; writes the problems found,
// a JSON array of strings, on stdout. Usage: node rpc_contract.mjs <repository root>.
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const root = process.argv[2];
const req = createRequire(join(root, "packages/contracts/package.json"));
const load = (p) => import(pathToFileURL(p).href);
const [{ FinRpcs }, { Context, Exit, Schema }, { Rpc }] = await Promise.all([
  load(join(root, "packages/contracts/src/index.ts")),
  load(req.resolve("effect")),
  load(req.resolve("effect/rpc")),
]);
const rpcs = new Map([...FinRpcs.requests.values()].map((rpc) => [rpc._tag, rpc]));
const problems = [];
for (const { tag, payload, reply } of JSON.parse(readFileSync(0, "utf8"))) {
  const rpc = rpcs.get(tag);
  if (!rpc) {
    problems.push(`${tag}: not an RPC of the contract`);
    continue;
  }
  const options = { ...Context.get(rpc.annotations, Rpc.ParseOptions), onExcessProperty: "error" };
  const check = (what, schema, value) => {
    const exit = Schema.decodeUnknownExit(Schema.toCodecJson(schema))(value, options);
    if (Exit.isFailure(exit)) problems.push(`${tag} ${what} ${JSON.stringify(value)}: ${String(exit.cause)}`);
  };
  check("request", rpc.payloadSchema, payload);
  if (reply !== undefined && reply !== null) check("reply", rpc.successSchema, reply);
}
process.stdout.write(JSON.stringify(problems));
