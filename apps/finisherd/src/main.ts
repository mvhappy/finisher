#!/usr/bin/env node
// finisherd's entry: serves `FinRpcs` (`server.ts`) or runs a console command (`console/main.ts`).
// Usage: node apps/finisherd/src/main.ts [serve] [--server-data <dir>] [--plugin-dir <dir>]
//        node apps/finisherd/src/main.ts <command> …   (the owner's console, `console/main.ts`)
// Serving logs to stderr only; stdout stays empty. Console commands answer on stdout.
// The server graph is imported only for `serve` (`main-cli.ts`): a console command does not load it.
import "./threadpool.ts"; // First: sizes the libuv pool before anything uses it (NODE-3).
import { isEntry } from "./entry.ts";
import { main } from "./main-cli.ts";

if (isEntry(import.meta.url, process.argv[1])) void main(process.argv.slice(2), () => import("./server.ts").then((m) => m.serve));
