// Sample payloads of the `auth.*` RPCs; the mapped type makes a missing one a type error here.
import type { FinRpcTag } from "./shared.ts";

export const AUTH_PAYLOADS: { readonly [T in Extract<FinRpcTag, `auth.${string}`>]: Record<string, unknown> } = {
  "auth.prove": { mac: "x" },
  "auth.ticket": {},
  "auth.whoami": {},
  "auth.revokeSelf": {},
  "auth.audit.list": {},
  "auth.audit.purge": { all: true },
  "auth.credential.mint": { kind: "agent", label: "sample" },
  "auth.credential.list": {},
  "auth.credential.revoke": { id: "01cccccccccccccccccccccccc" },
  "auth.credential.rotateMaster": {},
  "auth.pair.offer": {},
  "auth.pair.approve": { pendingId: "01pppppppppppppppppppppppp" },
  "auth.pair.reject": { pendingId: "01pppppppppppppppppppppppp" },
  "auth.pair.pending": {},
  "auth.device.list": {},
  "auth.device.rename": { id: "01device00000000000000000a", name: "Sample tablet" },
  "auth.device.revoke": { id: "01device00000000000000000a" },
  "auth.devices.watch": {},
};
