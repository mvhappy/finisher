#!/usr/bin/env node
// finisherd's entry: serves `FinRpcs` (`server.ts`) or runs a console command (`console/main.ts`).
// Usage: node apps/finisherd/src/main.ts [serve] [--server-data <dir>] [--plugin-dir <dir>]
//        node apps/finisherd/src/main.ts <command> …   (the owner's console, `console/main.ts`)
// Serving logs to stderr only; stdout stays empty. Console commands answer on stdout.
import "./threadpool.ts"; // First: sizes the libuv pool before anything uses it (NODE-3).
import { isEntry } from "./entry.ts";
import { main } from "./main-cli.ts";
import { serve } from "./server.ts";

if (isEntry(import.meta.url, process.argv[1])) main(process.argv.slice(2), serve);
