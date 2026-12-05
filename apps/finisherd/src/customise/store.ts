// The `customise` chain's store (8I Task 7, Decision 5): the only module that touches its tables.
// Importing it registers the chain (`customise/wiring.ts`, imported by `server.ts` before the
// control store opens). Task 7 reads and writes the `local` layer; pins (Task 13) and evidence
// (Task 15) add their own methods over the same chain.

import type { CustomiseDoc } from "@finisher/core-types";
import type { ControlStore } from "../control/db.ts";
import { registerChain } from "../control/migrations.ts";
import { customise0001 } from "../control/migrations/customise/0001.ts";
import { parseDoc } from "./doc.ts";

registerChain("customise", [customise0001], { formatVersion: 1, minReaderVersion: 1 });

/** A project's `local` layer as stored: its document, or why it does not read. */
export type LocalRow = { readonly text: string; readonly doc: CustomiseDoc } | { readonly text: string; readonly invalid: string };

/** A document with no field at all (the writer drops the containers an edit empties; a field it does not know is kept). */
const isEmpty = (d: CustomiseDoc): boolean => Object.keys(d).length === 0;

export class CustomiseStore {
  readonly #control: Pick<ControlStore, "db" | "tx">;
  readonly #clock: () => number;

  constructor(control: Pick<ControlStore, "db" | "tx">, clock: () => number = Date.now) {
    this.#control = control;
    this.#clock = clock;
  }

  /** `projectId`'s `local` layer, or `undefined` when it has none. `text` is what was stored (the snapshot cache keys on it). */
  local(projectId: string): LocalRow | undefined {
    const row = this.#control.db.prepare("SELECT doc FROM customise_local WHERE projectId = ?").get(projectId) as { doc: string } | undefined;
    if (row === undefined) return undefined;
    try {
      return { text: row.doc, doc: parseDoc(JSON.parse(row.doc) as unknown, "local") };
    } catch (e) {
      return { text: row.doc, invalid: e instanceof Error ? e.message : String(e) };
    }
  }

  /** Replaces `projectId`'s `local` layer with `doc`; an empty document removes the row. */
  setLocal(projectId: string, doc: CustomiseDoc, by: string): void {
    this.#control.tx(() => {
      if (isEmpty(doc)) {
        this.#control.db.prepare("DELETE FROM customise_local WHERE projectId = ?").run(projectId);
        return;
      }
      this.#control.db
        .prepare("INSERT INTO customise_local (projectId, doc, updatedBy, updatedAt) VALUES (?, ?, ?, ?) ON CONFLICT (projectId) DO UPDATE SET doc = excluded.doc, updatedBy = excluded.updatedBy, updatedAt = excluded.updatedAt")
        .run(projectId, JSON.stringify(doc), by, this.#clock());
    });
  }
}
