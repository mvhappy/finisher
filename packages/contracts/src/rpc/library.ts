// The library feature (#230): libraries of originals (sub-project 5D Task 13), their rules and
// their streams. Payloads are in `library.ts`.
import { Schema } from "effect";
import { Rpc } from "effect/rpc";
import { FinError } from "../errors.ts";
import { LIBRARY_ADMIN_FIELDS, LibraryAddPayload, LibraryAddSuccess, LibraryFilePayload, LibraryFileSuccess, LibraryFilesPayload, LibraryFilesSuccess, LibraryListSuccess, LibraryLookupPayload, LibraryLookupSuccess, LibraryRemovePayload, LibraryRemoveSuccess, LibraryScanPayload, LibraryScanSuccess, LibrarySearchPayload, LibrarySearchSuccess, LibrarySetPayload, LibrarySetSuccess, LibraryStatusPayload, LibraryStatusSuccess, LibraryWatchEventSchema, LibraryWatchPayload } from "../library.ts";
import type { RulesFor } from "./rule.ts";

export const RPCS = [
  // Libraries (sub-project 5D Task 13): the owner's folders of originals, their catalogs and search.
  Rpc.make("library.add", { payload: LibraryAddPayload, success: LibraryAddSuccess, error: FinError }),
  Rpc.make("library.remove", { payload: LibraryRemovePayload, success: LibraryRemoveSuccess, error: FinError }),
  Rpc.make("library.set", { payload: LibrarySetPayload, success: LibrarySetSuccess, error: FinError }),
  Rpc.make("library.list", { payload: Schema.Struct({}), success: LibraryListSuccess, error: FinError }),
  Rpc.make("library.status", { payload: LibraryStatusPayload, success: LibraryStatusSuccess, error: FinError }),
  Rpc.make("library.files", { payload: LibraryFilesPayload, success: LibraryFilesSuccess, error: FinError }),
  Rpc.make("library.file", { payload: LibraryFilePayload, success: LibraryFileSuccess, error: FinError }),
  Rpc.make("library.search", { payload: LibrarySearchPayload, success: LibrarySearchSuccess, error: FinError }),
  Rpc.make("library.lookup", { payload: LibraryLookupPayload, success: LibraryLookupSuccess, error: FinError }),
  Rpc.make("library.scan", { payload: LibraryScanPayload, success: LibraryScanSuccess, error: FinError }),
  Rpc.make("library.watch", { payload: LibraryWatchPayload, success: LibraryWatchEventSchema, error: FinError, stream: true }),
] as const;

export const RULES: RulesFor<typeof RPCS> = {
  // Libraries (5D Decision 47). Adding and removing are the owner's, with a challenge code in the
  // console; `library.set` needs `library.scan` for the ordinary fields and `library.admin`
  // (human-only) for the ones only a person decides. Everything that reads needs `library.read`
  // and reaches the libraries the caller reads (`libraryReach`); a scan also needs `jobs.submit`,
  // and so does hashing candidates, which submits jobs.
  "library.add": { scopes: ["library.admin"], resolve: ["libraryRoot"] },
  "library.remove": { scopes: ["library.admin"] },
  "library.set": {
    scopes: ["library.scan"],
    escalate: (p) => (LIBRARY_ADMIN_FIELDS.some((f) => p[f] !== undefined) ? ["library.admin"] : []),
  },
  "library.list": { scopes: ["library.read"] },
  "library.status": { scopes: ["library.read"] },
  "library.files": { scopes: ["library.read"] },
  "library.file": { scopes: ["library.read"] },
  "library.search": { scopes: ["library.read"] },
  "library.lookup": { scopes: ["library.read"], escalate: (p) => (p.hashCandidates === true ? ["library.scan", "jobs.submit"] : []) },
  "library.scan": { scopes: ["library.scan", "jobs.submit"] },
  "library.watch": { scopes: ["library.read"] },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = ["library.watch"];
