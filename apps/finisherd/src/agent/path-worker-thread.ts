// The path worker's thread (#288, `path-worker.ts`): serves path jobs (`path-worker-serve.ts`) on
// this host's file system. It starts no process; its file-system calls are the guard's own and the
// path rules' (`cli-paths.ts`, `path-spell.ts` module docs).
import { parentPort } from "node:worker_threads";
import { serve } from "./path-worker-serve.ts";

serve(parentPort!);
