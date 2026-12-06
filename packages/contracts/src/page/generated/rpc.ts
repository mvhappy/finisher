// Generated from the contracts' schemas and rules by packages/contracts/scripts/generate-page.mjs.
// Do not edit by hand: change the contract and run `pnpm regen`.
import type * as T from "@finisher/core-types";

/** Each RPC's payload as the page sends it. An optional member may be `undefined`: JSON leaves the key out. */
export interface RpcPayloads {
  "agent.session.start": {
    readonly projectId: string;
    readonly harness?: "builtin" | "claudeCode" | "codex" | "fake" | "plugin";
    readonly provider?: "openrouter" | "local";
    readonly model?: string;
    readonly role?: string;
    readonly mode?: "plan" | "draft" | "auto";
    readonly base?: string;
    readonly title?: string;
    readonly prompt?: string;
    readonly attachments?: ReadonlyArray<| {
        readonly type: "text";
        readonly text: string;
      }
    | {
        readonly type: "image";
        readonly mediaType: string;
        readonly data: string;
      }>;
    readonly context?: {
      readonly timeline?: string;
      readonly selection?: ReadonlyArray<{
        readonly kind: "item" | "track" | "asset" | "marker" | "transition";
        readonly id: string;
      }>;
      readonly playhead?: string;
      readonly visible?: {
        readonly from: string;
        readonly to: string;
      };
      readonly branch?: string;
      readonly rev?: number;
    };
    readonly budget?: {
      readonly tokens?: number;
      readonly moneyMicros?: number;
      readonly wallMs?: number;
      readonly modelCallsPerRun?: number;
      readonly toolCallsPerRun?: number;
    };
    readonly coWriter?: boolean;
    readonly eval?: {
      readonly runId: string;
      readonly taskId: string;
      readonly variant: string;
    };
  };
  "agent.session.prompt": {
    readonly sessionId: string;
    readonly text: string;
    readonly attachments?: ReadonlyArray<| {
        readonly type: "text";
        readonly text: string;
      }
    | {
        readonly type: "image";
        readonly mediaType: string;
        readonly data: string;
      }>;
    readonly context?: {
      readonly timeline?: string;
      readonly selection?: ReadonlyArray<{
        readonly kind: "item" | "track" | "asset" | "marker" | "transition";
        readonly id: string;
      }>;
      readonly playhead?: string;
      readonly visible?: {
        readonly from: string;
        readonly to: string;
      };
      readonly branch?: string;
      readonly rev?: number;
    };
  };
  "agent.session.steer": {
    readonly sessionId: string;
    readonly text: string;
    readonly context?: {
      readonly timeline?: string;
      readonly selection?: ReadonlyArray<{
        readonly kind: "item" | "track" | "asset" | "marker" | "transition";
        readonly id: string;
      }>;
      readonly playhead?: string;
      readonly visible?: {
        readonly from: string;
        readonly to: string;
      };
      readonly branch?: string;
      readonly rev?: number;
    };
  };
  "agent.session.interrupt": {
    readonly sessionId: string;
  };
  "agent.session.resume": {
    readonly sessionId: string;
    readonly prompt?: string;
    readonly resendReturned?: boolean;
    readonly context?: {
      readonly timeline?: string;
      readonly selection?: ReadonlyArray<{
        readonly kind: "item" | "track" | "asset" | "marker" | "transition";
        readonly id: string;
      }>;
      readonly playhead?: string;
      readonly visible?: {
        readonly from: string;
        readonly to: string;
      };
      readonly branch?: string;
      readonly rev?: number;
    };
  };
  "agent.session.end": {
    readonly sessionId: string;
  };
  "agent.session.wait": {
    readonly ids: ReadonlyArray<string>;
    readonly any?: boolean;
    readonly timeoutMs: number;
  };
  "agent.session.rollback": {
    readonly sessionId: string;
    readonly toRun: number;
  };
  "agent.session.list": {
    readonly projectId?: string;
    readonly status?: "starting" | "idle" | "running" | "waitingApproval" | "interrupted" | "ended";
    readonly cursor?: string;
    readonly limit?: number;
  };
  "agent.session.get": {
    readonly sessionId: string;
  };
  "agent.session.delete": {
    readonly sessionId: string;
    readonly challenge?: string | undefined;
    readonly gcWorkspace?: boolean;
  };
  "agent.watch": {
    readonly sessionId: string;
    readonly fromNode?: string;
  };
  "agent.approval.list": {
    readonly sessionId?: string;
    readonly projectId?: string;
    readonly status?: "open" | "answered" | "expired";
  };
  "agent.approval.answer": {
    readonly id: string;
    readonly decision: "allow" | "deny";
    readonly remember?: "session" | "project" | "projectLocal";
    readonly add?: {
      readonly tokens?: number;
      readonly moneyMicros?: number;
      readonly wallMs?: number;
    };
    readonly challenge?: string | undefined;
  };
  "agent.approval.wait": {
    readonly id: string;
    readonly timeoutMs: number;
  };
  "agent.providers": {
    readonly fresh?: boolean;
  };
  "agent.self": Record<string, never>;
  "agent.self.try": {
    readonly action: "record" | "setDefault" | "clear";
    readonly branch: string;
  };
  "agent.context": {
    readonly projectId: string;
    readonly only?: "budget";
  };
  "agent.note": {
    readonly projectId: string;
    readonly text: string;
  };
  "agent.guide": {
    readonly projectId: string;
    readonly topic?: string;
  };
  "agent.rules.list": {
    readonly projectId?: string;
    readonly sessionId?: string;
  };
  "agent.rules.add": {
    readonly effect: "allow" | "ask" | "deny";
    readonly command: string;
    readonly where?: {
      readonly [key: string]: unknown;
    };
    readonly projectId?: string;
    readonly sessionId?: string;
    readonly challenge?: string | undefined;
  };
  "agent.rules.remove": {
    readonly id: string;
    readonly projectId?: string;
    readonly challenge?: string | undefined;
  };
  "agent.rules.localize": {
    readonly projectId: string;
    readonly dryRun?: boolean;
    readonly expectedHash?: string;
    readonly expectedRememberedHash?: string;
    readonly challenge?: string | undefined;
  };
  "agent.project.trust": {
    readonly projectId: string;
    readonly expectedHash: string;
    readonly expectedPromptsHash?: string;
    readonly expectedHooksHash?: string;
    readonly expectedRememberedHash?: string;
    readonly expectedAdopt?: ReadonlyArray<string>;
    readonly expectedRootsHash?: string;
    readonly expectedCustomiseHash?: string;
    readonly challenge?: string | undefined;
  };
  "agent.hooks.list": {
    readonly projectId?: string;
  };
  "agent.savedPrompt.list": {
    readonly projectId?: string;
  };
  "agent.savedPrompt.run": {
    readonly projectId: string;
    readonly name: string;
    readonly params?: {
      readonly [key: string]: number | string;
    };
    readonly harness?: "builtin" | "claudeCode" | "codex" | "fake" | "plugin";
    readonly provider?: "openrouter" | "local";
    readonly model?: string;
    readonly title?: string;
  };
  "agent.key.set": {
    readonly provider: string;
    readonly key: string;
    readonly label?: string;
    readonly projectId?: string;
    readonly challenge?: string | undefined;
  };
  "agent.key.list": Record<string, never>;
  "agent.key.remove": {
    readonly id: string;
    readonly challenge?: string | undefined;
  };
  "agent.local.set": {
    readonly endpoint: string;
    readonly challenge?: string | undefined;
  };
  "agent.local.show": Record<string, never>;
  "agent.local.test": Record<string, never>;
  "agent.local.remove": {
    readonly challenge?: string | undefined;
  };
  "agent.account.confirm": {
    readonly harness: "claudeCode" | "codex";
    readonly next?: boolean;
    readonly accountHash?: string;
    readonly challenge?: string | undefined;
  };
  "analysis.get": {
    readonly projectId: string;
    readonly ref?: string | undefined;
    readonly asset?: string | undefined;
    readonly kind?: string | undefined;
    readonly branch?: string | undefined;
    readonly cursor?: number | undefined;
    readonly maxBytes?: number | undefined;
    readonly expect?: string | undefined;
  };
  "analysis.marks": {
    readonly projectId: string;
    readonly ref: string;
    readonly set: string;
    readonly fromMs: number;
    readonly toMs: number;
    readonly maxMarks: number;
  };
  "analysis.run": {
    readonly projectId: string;
    readonly branch?: string | undefined;
    readonly asset?: string | undefined;
    readonly clip?: string | undefined;
    readonly kind: string;
    readonly language?: string | undefined;
    readonly analyzer?: string | undefined;
    readonly params?: | {
        readonly [key: string]: unknown;
      }
    | undefined;
    readonly wait?: boolean | undefined;
  };
  "analysis.runLibrary": {
    readonly library: string;
    readonly fingerprint: string;
    readonly kind: string;
    readonly language?: string | undefined;
    readonly analyzer?: string | undefined;
    readonly params?: | {
        readonly [key: string]: unknown;
      }
    | undefined;
    readonly wait?: boolean | undefined;
  };
  "analysis.status": {
    readonly projectId?: string | undefined;
    readonly branch?: string | undefined;
  };
  "auth.prove": {
    readonly mac: string;
  };
  "auth.ticket": {
    readonly ttlS?: number | undefined;
  };
  "auth.whoami": Record<string, never>;
  "auth.revokeSelf": Record<string, never>;
  "console.challenge": Record<string, never>;
  "auth.audit.list": {
    readonly since?: number | undefined;
    readonly kind?: ("auth.fail" | "auth.denied" | "auth.legacy" | "auth.ticket" | "credential.mint" | "credential.revoke" | "credential.expire" | "credential.rotateMaster" | "pair.offer" | "pair.redeem" | "pair.approve" | "pair.reject" | "pair.expire" | "device.revoke" | "device.rename" | "consent.change" | "diagnostics.purge" | "settings.write" | "project.takeoverConfirmed" | "project.relocated" | "listener.start" | "listener.stop" | "env.moved" | "env.adopted" | "env.reset" | "identity.rotate" | "control.reset" | "library.add" | "library.remove" | "library.set" | "media.folder.map" | "history.drop" | "review.merge" | "review.policy" | "console.refused" | "audit.purge" | "grant" | "approval" | "hook.block" | "hook.modify" | "sandbox.violation" | "plugin.install" | "plugin.update" | "plugin.remove" | "plugin.enable" | "plugin.disable" | "plugin.revoke" | "plugin.grant" | "plugin.crashLoop" | "plugin.agents" | "plugin.project.disable" | "plugin.uiEdit" | "registry.add" | "registry.remove" | "registry.trust" | "registry.forget" | "registry.verifyFail" | "agent.rule.add" | "agent.rule.remove" | "agent.project.trust" | "customise.set" | "workspace.gc" | "ingest.begin" | "ingest.done" | "ingest.failed" | "ingest.expired" | "ingest.cancel") | undefined;
    readonly cursor?: string | undefined;
    readonly limit?: number | undefined;
  };
  "auth.audit.purge": {
    readonly all?: boolean | undefined;
    readonly before?: number | undefined;
    readonly challenge?: string | undefined;
  };
  "auth.credential.mint": {
    readonly kind: "agent" | "mcp";
    readonly label: string;
    readonly scopes?: ReadonlyArray<"public" | "server.read" | "project.read" | "project.create" | "project.write" | "project.admin" | "project.ingest" | "project.confirm" | "fonts.fetch" | "branch.protected" | "review.write" | "review.decide" | "jobs.read" | "jobs.submit" | "jobs.control" | "library.read" | "library.scan" | "library.admin" | "diagnostics.read" | "diagnostics.record" | "diagnostics.admin" | "settings.admin" | "auth.admin" | "plugin.read" | "plugin.install" | "plugin.admin" | "plugin.suggest" | "agent.read" | "agent.run" | "agent.approve" | "agent.admin"> | undefined;
    readonly projects?: ReadonlyArray<string> | undefined;
    readonly branches?: ReadonlyArray<string> | undefined;
    readonly idleS?: number | undefined;
    readonly absoluteS?: (number | null) | undefined;
    readonly challenge?: string | undefined;
  };
  "auth.credential.list": {
    readonly all?: boolean | undefined;
  };
  "auth.credential.revoke": {
    readonly id: string;
    readonly challenge?: string | undefined;
  };
  "auth.credential.rotateMaster": {
    readonly challenge?: string | undefined;
  };
  "customise.get": {
    readonly projectId?: string;
    readonly keys?: ReadonlyArray<string>;
  };
  "customise.names": {
    readonly projectId?: string;
    readonly kind: "captionStyle" | "formatTemplate" | "exportPreset" | "editPreset" | "theme" | "layout" | "role" | "prompt" | "skill" | "rubric" | "qaProfile" | "keymap" | "provider" | "profile";
  };
  "customise.set": {
    readonly layer: "server" | "user" | "local" | "project" | "folder";
    readonly projectId?: string;
    readonly key: string;
    readonly value: {} | null;
    readonly challenge?: string | undefined;
  };
  "auth.pair.offer": {
    readonly label?: string | undefined;
    readonly ttlS?: number | undefined;
    readonly self?: boolean | undefined;
    readonly challenge?: string | undefined;
  };
  "auth.pair.approve": {
    readonly pendingId: string;
    readonly challenge?: string | undefined;
  };
  "auth.pair.reject": {
    readonly pendingId: string;
    readonly challenge?: string | undefined;
  };
  "auth.pair.pending": Record<string, never>;
  "auth.device.list": {
    readonly all?: boolean | undefined;
  };
  "auth.device.rename": {
    readonly id: string;
    readonly name: string;
    readonly challenge?: string | undefined;
  };
  "auth.device.revoke": {
    readonly id: string;
    readonly challenge?: string | undefined;
  };
  "auth.devices.watch": Record<string, never>;
  "env.describe": Record<string, never>;
  "env.name": {
    readonly name: string;
    readonly challenge?: string | undefined;
  };
  "env.adopt": {
    readonly challenge?: string | undefined;
  };
  "env.reset": {
    readonly challenge?: string | undefined;
  };
  "env.rotateIdentity": {
    readonly challenge?: string | undefined;
  };
  "settings.write": {
    readonly path: "server.remote" | "server.projectRoots" | "server.origins" | "server.loopback" | "server.ingest";
    readonly value: {} | null;
    readonly challenge?: string | undefined;
  };
  "diagnostics.status": Record<string, never>;
  "diagnostics.export": {
    readonly filter?: unknown | undefined;
    readonly cursor?: string | undefined;
    readonly limit?: number | undefined;
    readonly asUpload?: ("diagnostics" | "training") | undefined;
    readonly content?: boolean | undefined;
    readonly store?: ("diagnostics" | "journal" | "agentTraces") | undefined;
  };
  "diagnostics.purge": {
    readonly selector: {} | null;
    readonly challenge?: string | undefined;
  };
  "diagnostics.project": {
    readonly projectId: string;
    readonly collect: "default" | "never";
    readonly challenge?: string | undefined;
  };
  "diagnostics.consent": {
    readonly purpose: "diagnostics" | "training";
    readonly value: "on" | "off" | "unset";
    readonly challenge?: string | undefined;
  };
  "diagnostics.record": {
    readonly kind: string;
    readonly kv: number;
    readonly ctx?: | {
        readonly project?: string | undefined;
        readonly branch?: string | undefined;
        readonly txId?: string | undefined;
      }
    | undefined;
    readonly payload: {} | null;
  };
  "branch.create": {
    readonly projectId: string;
    readonly txId: string;
    readonly author: string;
    readonly dryRun?: boolean | undefined;
    readonly argsHash?: string | undefined;
    readonly name?: string | undefined;
    readonly from: string;
    readonly at?: | (| {
          readonly seq: number;
        }
      | {
          readonly checkpoint: string;
        })
    | undefined;
  };
  "branch.list": {
    readonly projectId: string;
    readonly all?: boolean | undefined;
  };
  "branch.set": {
    readonly projectId: string;
    readonly txId: string;
    readonly author: string;
    readonly dryRun?: boolean | undefined;
    readonly argsHash?: string | undefined;
    readonly branch: string;
    readonly name?: string | undefined;
    readonly archived?: boolean | undefined;
  };
  "history.undo": {
    readonly projectId: string;
    readonly txId: string;
    readonly author: string;
    readonly dryRun?: boolean | undefined;
    readonly argsHash?: string | undefined;
    readonly branch: string;
    readonly to?: string | undefined;
  };
  "history.redo": {
    readonly projectId: string;
    readonly txId: string;
    readonly author: string;
    readonly dryRun?: boolean | undefined;
    readonly argsHash?: string | undefined;
    readonly branch: string;
  };
  "history.checkpoint": {
    readonly projectId: string;
    readonly txId: string;
    readonly author: string;
    readonly dryRun?: boolean | undefined;
    readonly argsHash?: string | undefined;
    readonly branch: string;
    readonly name: string;
  };
  "history.merge": {
    readonly projectId: string;
    readonly txId: string;
    readonly author: string;
    readonly dryRun?: boolean | undefined;
    readonly argsHash?: string | undefined;
    readonly from: string;
    readonly into: string;
    readonly skipConflicting?: boolean | undefined;
    readonly include?: ReadonlyArray<string> | undefined;
    readonly sourceUpTo?: number | undefined;
  };
  "history.cherryPick": {
    readonly projectId: string;
    readonly txId: string;
    readonly author: string;
    readonly dryRun?: boolean | undefined;
    readonly argsHash?: string | undefined;
    readonly origin: string;
    readonly into: string;
  };
  "history.revert": {
    readonly projectId: string;
    readonly txId: string;
    readonly author: string;
    readonly dryRun?: boolean | undefined;
    readonly argsHash?: string | undefined;
    readonly mergeId: string;
    readonly branch: string;
  };
  "history.log": {
    readonly projectId: string;
    readonly branch: string;
    readonly before?: number | undefined;
    readonly limit: number;
  };
  "branch.seen": {
    readonly projectId: string;
    readonly branch: string;
    readonly upTo: number;
    readonly from?: number | undefined;
  };
  "branch.seen.ack": {
    readonly projectId: string;
    readonly branch: string;
    readonly receipt: string;
  };
  "ingest.begin": {
    readonly projectId: string;
    readonly name: string;
    readonly bytes: number;
    readonly contentHash: string;
    readonly mtimeMs?: number | undefined;
    readonly challenge?: string | undefined;
  };
  "ingest.resume": {
    readonly session: string;
    readonly challenge?: string | undefined;
  };
  "ingest.status": {
    readonly session: string;
    readonly challenge?: string | undefined;
  };
  "ingest.list": {
    readonly projectId?: string | undefined;
    readonly challenge?: string | undefined;
  };
  "ingest.cancel": {
    readonly session: string;
    readonly challenge?: string | undefined;
  };
  "jobs.submit": {
    readonly kind: string;
    readonly params: {} | null;
    readonly priority?: ("interactive" | "normal" | "background") | undefined;
    readonly idemKey?: string | undefined;
    readonly project?: string | undefined;
    readonly challenge?: string | undefined;
  };
  "jobs.get": {
    readonly job: string;
  };
  "jobs.list": {
    readonly state?: ReadonlyArray<"queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled" | "interrupted"> | undefined;
    readonly kind?: string | undefined;
    readonly project?: string | undefined;
    readonly mine?: boolean | undefined;
    readonly cursor?: string | undefined;
    readonly limit?: number | undefined;
  };
  "jobs.wait": {
    readonly ids: ReadonlyArray<string>;
    readonly any?: boolean | undefined;
    readonly timeoutMs?: number | undefined;
  };
  "jobs.watch": {
    readonly ids?: ReadonlyArray<string> | undefined;
  };
  "jobs.cancel": {
    readonly job: string;
  };
  "jobs.pause": {
    readonly job?: string | undefined;
    readonly all?: boolean | undefined;
  };
  "jobs.resume": {
    readonly job?: string | undefined;
    readonly all?: boolean | undefined;
  };
  "jobs.workers": Record<string, never>;
  "library.add": {
    readonly root: string;
    readonly id?: string | undefined;
    readonly name?: string | undefined;
    readonly storage?: ("local" | "network" | "sync") | undefined;
    readonly include?: ReadonlyArray<string> | undefined;
    readonly exclude?: ReadonlyArray<string> | undefined;
    readonly kinds?: ("all" | ReadonlyArray<string>) | undefined;
    readonly scan?: | {
        readonly poll?: | (| ("demand" | number)
          | (| {
                readonly kind: "demand";
              }
            | {
                readonly kind: "interval";
                readonly seconds: number;
              }))
        | undefined;
        readonly full?: ("daily" | "weekly" | "manual") | undefined;
        readonly fullScan?: ("daily" | "weekly" | "manual") | undefined;
      }
    | undefined;
    readonly hydrate?: boolean | undefined;
    readonly bandwidthMiBs?: number | undefined;
    readonly aliases?: ReadonlyArray<string> | undefined;
    readonly challenge?: string | undefined;
  };
  "library.remove": {
    readonly id: string;
    readonly challenge?: string | undefined;
  };
  "library.set": {
    readonly id: string;
    readonly name?: string | undefined;
    readonly include?: (ReadonlyArray<string> | null) | undefined;
    readonly exclude?: ReadonlyArray<string> | undefined;
    readonly kinds?: ("all" | ReadonlyArray<string>) | undefined;
    readonly scan?: | {
        readonly poll?: | (| ("demand" | number)
          | (| {
                readonly kind: "demand";
              }
            | {
                readonly kind: "interval";
                readonly seconds: number;
              }))
        | undefined;
        readonly full?: ("daily" | "weekly" | "manual") | undefined;
        readonly fullScan?: ("daily" | "weekly" | "manual") | undefined;
      }
    | undefined;
    readonly paused?: boolean | undefined;
    readonly stages?: ReadonlyArray<string> | undefined;
    readonly aliases?: ReadonlyArray<string> | undefined;
    readonly hydrate?: boolean | undefined;
    readonly bandwidthMiBs?: (number | null) | undefined;
    readonly acceptVolume?: boolean | undefined;
    readonly acceptUnmounted?: | {
        readonly dir: string;
      }
    | undefined;
    readonly acceptEmptyRoot?: boolean | undefined;
    readonly challenge?: string | undefined;
  };
  "library.list": Record<string, never>;
  "library.status": {
    readonly id: string;
  };
  "library.files": {
    readonly id: string;
    readonly dir?: (string | number) | undefined;
    readonly state?: ("present" | "missing" | "cloudOnly" | "unreadable" | "probeFailed" | "skipped" | "offline") | undefined;
    readonly kind?: string | undefined;
    readonly cursor?: string | undefined;
    readonly limit?: number | undefined;
  };
  "library.file": {
    readonly id: string;
    readonly path?: string | undefined;
    readonly fileId?: number | undefined;
  };
  "library.search": {
    readonly query?: string | undefined;
    readonly libraries?: ReadonlyArray<string> | undefined;
    readonly kind?: string | undefined;
    readonly duration?: | {
        readonly min?: number | undefined;
        readonly max?: number | undefined;
      }
    | undefined;
    readonly width?: | {
        readonly min?: number | undefined;
        readonly max?: number | undefined;
      }
    | undefined;
    readonly height?: | {
        readonly min?: number | undefined;
        readonly max?: number | undefined;
      }
    | undefined;
    readonly since?: number | undefined;
    readonly state?: ("present" | "missing" | "cloudOnly" | "unreadable" | "probeFailed" | "skipped" | "offline") | undefined;
    readonly cursor?: string | undefined;
    readonly limit?: number | undefined;
  };
  "library.lookup": {
    readonly fingerprints?: ReadonlyArray<string> | undefined;
    readonly hashes?: ReadonlyArray<string> | undefined;
    readonly hashCandidates?: boolean | undefined;
    readonly libraries?: ReadonlyArray<string> | undefined;
  };
  "library.scan": {
    readonly id: string;
    readonly full?: boolean | undefined;
    readonly dirs?: ReadonlyArray<string> | undefined;
  };
  "library.watch": {
    readonly ids?: ReadonlyArray<string> | undefined;
  };
  "media.look": {
    readonly projectId: string;
    readonly branch?: string | undefined;
    readonly timeline?: string | undefined;
    readonly at: ReadonlyArray<string>;
    readonly out?: string | undefined;
    readonly size?: | {
        readonly width: number;
        readonly height: number;
      }
    | undefined;
    readonly wait?: boolean | undefined;
    readonly originals?: boolean | undefined;
  };
  "media.capabilities": {
    readonly requalify?: boolean | undefined;
  };
  "media.cache.status": Record<string, never>;
  "media.cache.gc": {
    readonly toGiB?: number | undefined;
    readonly challenge?: string | undefined;
  };
  "media.probeDeep": {
    readonly projectId: string;
    readonly asset: string;
    readonly branch?: string | undefined;
  };
  "media.url": | {
      readonly key: string;
      readonly file: string;
    }
  | {
      readonly projectId: string;
      readonly asset: string;
      readonly branch?: string | undefined;
    };
  "asset.reprobe": {
    readonly projectId: string;
    readonly asset: string;
    readonly branch: string;
    readonly deep?: boolean | undefined;
    readonly txId: string;
    readonly author: string;
    readonly dryRun?: boolean | undefined;
    readonly argsHash?: string | undefined;
  };
  "asset.hash": {
    readonly projectId: string;
    readonly asset: string;
    readonly branch: string;
    readonly wait?: boolean | undefined;
    readonly timeoutMs?: number | undefined;
  };
  "asset.relink": {
    readonly projectId: string;
    readonly asset: string;
    readonly branch: string;
  };
  "media.proxy": {
    readonly projectId: string;
    readonly asset: string;
    readonly branch?: string | undefined;
    readonly tier?: ("540" | "1080") | undefined;
    readonly codec?: ("h264" | "av1") | undefined;
    readonly wait?: boolean | undefined;
  };
  "media.proxy.status": {
    readonly projectId: string;
    readonly asset: string;
    readonly branch?: string | undefined;
  };
  "media.thumbs": {
    readonly projectId: string;
    readonly asset: string;
    readonly branch?: string | undefined;
    readonly at?: ReadonlyArray<string> | undefined;
    readonly strip?: boolean | undefined;
    readonly maxSide?: number | undefined;
    readonly tileHeight?: number | undefined;
    readonly wait?: boolean | undefined;
  };
  "media.frames": {
    readonly projectId: string;
    readonly asset: string;
    readonly branch?: string | undefined;
    readonly sample: {} | null;
    readonly maxSide?: number | undefined;
    readonly format?: ("rgb8" | "gray8") | undefined;
    readonly range?: | {
        readonly start: string;
        readonly end: string;
      }
    | undefined;
    readonly wait?: boolean | undefined;
  };
  "media.pcm": {
    readonly projectId: string;
    readonly asset: string;
    readonly branch?: string | undefined;
    readonly recipe?: ("pcm48" | "pcm16m") | undefined;
    readonly wait?: boolean | undefined;
  };
  "media.waveform": {
    readonly projectId: string;
    readonly asset: string;
    readonly branch?: string | undefined;
    readonly wait?: boolean | undefined;
  };
  "media.listen": {
    readonly projectId: string;
    readonly branch?: string | undefined;
    readonly timeline?: string | undefined;
    readonly from?: string | undefined;
    readonly to?: string | undefined;
    readonly wait?: boolean | undefined;
  };
  "media.render": {
    readonly projectId: string;
    readonly branch?: string | undefined;
    readonly timeline?: string | undefined;
    readonly from?: string | undefined;
    readonly to?: string | undefined;
    readonly template?: string | undefined;
    readonly purpose?: ("export" | "qaRender") | undefined;
    readonly out?: string | undefined;
    readonly overwrite?: boolean | undefined;
    readonly dryRun?: boolean | undefined;
    readonly wait?: boolean | undefined;
  };
  "media.refresh": {
    readonly projectId: string;
    readonly branch: string;
    readonly asset?: string | undefined;
    readonly all?: boolean | undefined;
    readonly expect?: | ReadonlyArray<{
        readonly asset: string;
        readonly fingerprint: string;
        readonly refreshTxId?: string | undefined;
      }>
    | undefined;
    readonly dryRun?: boolean | undefined;
    readonly action?: ("keep" | "relink" | "undo") | undefined;
    readonly author?: string | undefined;
  };
  "media.templates": {
    readonly purpose?: ("export" | "qaRender") | undefined;
    readonly projectId?: string;
  };
  "media.matte.encode": {
    readonly projectId: string;
    readonly source: string;
    readonly branch: string;
    readonly txId: string;
    readonly author: string;
  };
  "media.previewFrames": {
    readonly projectId: string;
    readonly timeline: string;
    readonly branch?: string | undefined;
    readonly at: ReadonlyArray<string>;
    readonly maxSide?: number | undefined;
    readonly layers?: ReadonlyArray<string> | undefined;
  };
  "media.svgVerdict": {
    readonly projectId: string;
    readonly asset: string;
    readonly branch?: string | undefined;
  };
  "media.templateVerdict": {
    readonly projectId: string;
    readonly asset: string;
    readonly branch?: string | undefined;
    readonly side?: (1024 | 2048 | 4096 | 8192) | undefined;
  };
  "fonts.url": {
    readonly projectId: string;
    readonly sha256: string;
    readonly branch?: string | undefined;
  };
  "media.folder.map": {
    readonly id: string;
    readonly root: string;
    readonly challenge?: string | undefined;
  };
  "asset.probe": {
    readonly projectId: string;
    readonly path: string;
    readonly as?: "matte" | undefined;
    readonly branch?: string | undefined;
    readonly place?: true | undefined;
  };
  "eval.frame": {
    readonly projectId: string;
    readonly branch?: string | undefined;
    readonly timeline?: string | undefined;
    readonly rev?: number | undefined;
    readonly at: string;
  };
  "eval.audio": {
    readonly projectId: string;
    readonly branch?: string | undefined;
    readonly timeline?: string | undefined;
    readonly rev?: number | undefined;
    readonly from: string;
    readonly to: string;
  };
  "fonts.catalog": Record<string, never>;
  "fonts.status": Record<string, never>;
  "fonts.fetch": {
    readonly sha256?: ReadonlyArray<string> | undefined;
    readonly entries?: ReadonlyArray<string> | undefined;
    readonly keys?: ReadonlyArray<string> | undefined;
    readonly pinned?: string | undefined;
  };
  "fonts.plan": {
    readonly projectId: string;
    readonly branch: string;
    readonly ops: ReadonlyArray<unknown>;
    readonly schemaVersion?: number | undefined;
    readonly minSchemaVersion?: number | undefined;
  };
  "models.list": Record<string, never>;
  "models.fetch": {
    readonly models: ReadonlyArray<string>;
  };
  "models.watch": Record<string, never>;
  "models.rm": {
    readonly models: ReadonlyArray<string>;
    readonly challenge?: string | undefined;
  };
  "models.choose": {
    readonly plugin: string;
    readonly model: string;
    readonly chosen: boolean;
    readonly challenge?: string | undefined;
  };
  "plugin.file.list": Record<string, never>;
  "plugin.file.run": {
    readonly projectId: string;
    readonly branch?: string | undefined;
    readonly name: string;
    readonly args?: unknown | undefined;
    readonly from?: string | undefined;
    readonly out?: string | undefined;
    readonly dryRun?: boolean | undefined;
  };
  "plugin.ui.contributions": {
    readonly projectId: string;
  };
  "plugin.ui.render": {
    readonly projectId: string;
    readonly branch?: string | undefined;
    readonly plugin: string;
    readonly surface: string;
    readonly context?: | {
        readonly [key: string]: unknown;
      }
    | undefined;
    readonly reveal?: string | undefined;
    readonly clientContext?: | {
        readonly timeline?: string;
        readonly selection?: ReadonlyArray<{
          readonly kind: "item" | "track" | "asset" | "marker" | "transition";
          readonly id: string;
        }>;
        readonly playhead?: string;
        readonly visible?: {
          readonly from: string;
          readonly to: string;
        };
        readonly branch?: string;
        readonly rev?: number;
      }
    | undefined;
  };
  "plugin.ui.reveal": {
    readonly projectId: string;
    readonly branch: string;
    readonly plugin: string;
    readonly surface: string;
    readonly args?: | {
        readonly [key: string]: string | ReadonlyArray<string>;
      }
    | undefined;
  };
  "plugin.ui.subscribe": {
    readonly projectId: string;
    readonly branch: string;
  };
  "plugin.ui.subscribe.update": {
    readonly projectId: string;
    readonly branch: string;
  };
  "plugin.ui.actions": {
    readonly projectId: string;
    readonly branch?: string | undefined;
    readonly plugin: string;
    readonly clientContext?: | {
        readonly timeline?: string;
        readonly selection?: ReadonlyArray<{
          readonly kind: "item" | "track" | "asset" | "marker" | "transition";
          readonly id: string;
        }>;
        readonly playhead?: string;
        readonly visible?: {
          readonly from: string;
          readonly to: string;
        };
        readonly branch?: string;
        readonly rev?: number;
      }
    | undefined;
  };
  "plugin.ui.card": {
    readonly projectId: string;
    readonly branch?: string | undefined;
    readonly job: string;
    readonly clientContext?: | {
        readonly timeline?: string;
        readonly selection?: ReadonlyArray<{
          readonly kind: "item" | "track" | "asset" | "marker" | "transition";
          readonly id: string;
        }>;
        readonly playhead?: string;
        readonly visible?: {
          readonly from: string;
          readonly to: string;
        };
        readonly branch?: string;
        readonly rev?: number;
      }
    | undefined;
  };
  "plugin.ui.act": {
    readonly actionRef: string;
    readonly inputs?: | {
        readonly [key: string]: unknown;
      }
    | undefined;
  };
  "plugin.ui.confirm": | {
      readonly actionRef: string;
      readonly token: string;
    }
  | {
      readonly instance: string;
      readonly token: string;
    };
  "plugin.ui.edit.set": {
    readonly projectId: string;
    readonly plugin: string;
    readonly allow: boolean;
  };
  "plugin.ui.edit.list": {
    readonly projectId: string;
  };
  "registry.list": Record<string, never>;
  "registry.status": {
    readonly id: string;
  };
  "registry.add": {
    readonly cfg: {
      readonly id: string;
      readonly path: string;
    };
    readonly root: | {
        readonly kind: "file";
        readonly path: string;
      }
    | {
        readonly kind: "sha256";
        readonly sha256: string;
      };
    readonly challenge?: string | undefined;
  };
  "registry.remove": {
    readonly id: string;
    readonly challenge?: string | undefined;
  };
  "registry.forget": {
    readonly rootSha256: string;
    readonly challenge?: string | undefined;
  };
  "registry.refresh": {
    readonly id?: string | undefined;
  };
  "plugin.list": Record<string, never>;
  "plugin.search": {
    readonly text?: string | undefined;
    readonly kind?: ("content" | "code") | undefined;
    readonly registry?: string | undefined;
  };
  "plugin.info": {
    readonly id: string;
  };
  "plugin.content.get": {
    readonly id: string;
    readonly kind: "captionStyle" | "formatTemplate";
    readonly name: string;
    readonly projectId?: string;
  };
  "plugin.plan": {
    readonly id: string;
    readonly version?: string | undefined;
    readonly registry?: string | undefined;
    readonly update?: boolean | undefined;
    readonly allowDowngrade?: boolean | undefined;
    readonly challenge?: string | undefined;
  };
  "plugin.discard": {
    readonly planId: string;
  };
  "plugin.install": {
    readonly planId: string;
    readonly digest: string;
    readonly accept?: | {
        readonly copyleft?: boolean | undefined;
        readonly thirdPartyCode?: boolean | undefined;
        readonly agentsUnasked?: boolean | undefined;
      }
    | undefined;
    readonly autoUpdate?: boolean | undefined;
    readonly challenge?: string | undefined;
  };
  "plugin.remove": {
    readonly id: string;
    readonly purgeData?: boolean | undefined;
    readonly challenge?: string | undefined;
  };
  "plugin.enable": {
    readonly id: string;
    readonly projectId?: string | undefined;
    readonly challenge?: string | undefined;
  };
  "plugin.disable": {
    readonly id: string;
    readonly challenge?: string | undefined;
  };
  "plugin.agents.set": {
    readonly id: string;
    readonly unasked: boolean;
    readonly challenge?: string | undefined;
  };
  "plugin.suggest": {
    readonly id: string;
    readonly reason: string;
    readonly projectId: string;
  };
  "plugin.commands": {
    readonly projectId?: string;
  };
  "plugin.command.run": {
    readonly projectId: string;
    readonly branch?: string | undefined;
    readonly name: string;
    readonly args?: unknown | undefined;
    readonly dryRun?: boolean | undefined;
    readonly seenRev?: number | undefined;
    readonly seenGeneration?: | {
        readonly incarnation: string;
        readonly n: number;
      }
    | undefined;
    readonly clientContext?: | {
        readonly timeline?: string;
        readonly selection?: ReadonlyArray<{
          readonly kind: "item" | "track" | "asset" | "marker" | "transition";
          readonly id: string;
        }>;
        readonly playhead?: string;
        readonly visible?: {
          readonly from: string;
          readonly to: string;
        };
        readonly branch?: string;
        readonly rev?: number;
      }
    | undefined;
  };
  "plugin.project.set": {
    readonly projectId: string;
    readonly id: string;
    readonly enabled: boolean;
    readonly confirm?: string;
    readonly challenge?: string | undefined;
  };
  "plugin.project.list": {
    readonly projectId: string;
  };
  "presence.subscribe": {
    readonly projectId: string;
  };
  "presence.update": {
    readonly projectId: string;
    readonly branch: string;
    readonly state: {
      readonly at?: {
        readonly generation: {
          readonly incarnation: string;
          readonly n: number;
        };
        readonly rev: number;
      };
      readonly timeline?: string;
      readonly playhead?: {
        readonly time: string;
        readonly rate?: number;
      };
      readonly selection?: ReadonlyArray<{
        readonly kind: "item" | "track" | "asset" | "marker" | "transition";
        readonly id: string;
      }>;
      readonly selectionTotal?: number;
      readonly focus?: {
        readonly items?: ReadonlyArray<string>;
        readonly timeline?: string;
      };
      readonly drag?: {
        readonly branch: string;
        readonly ops: ReadonlyArray<{
          readonly op: string;
        } & {
          readonly [key: string]: unknown;
        }>;
      };
    };
  };
  "project.create": {
    readonly dir?: string | undefined;
    readonly name: string;
    readonly rate: string;
    readonly idemKey?: string | undefined;
  };
  "project.open": {
    readonly dir?: string | undefined;
    readonly projectId?: string | undefined;
    readonly relocate?: boolean | undefined;
    readonly challenge?: string | undefined;
  };
  "project.list": Record<string, never>;
  "project.close": {
    readonly projectId: string;
  };
  "tx.commit": {
    readonly projectId: string;
    readonly tx: {} | null;
    readonly generation: {
      readonly incarnation: string;
      readonly n: number;
    };
    readonly expectRev?: number | undefined;
    readonly dryRun?: boolean | undefined;
    readonly seenGeneration?: | {
        readonly incarnation: string;
        readonly n: number;
      }
    | undefined;
  };
  "snapshot.get": {
    readonly projectId: string;
    readonly branch: string;
  };
  "ops.subscribe": {
    readonly projectId: string;
    readonly branch: string;
    readonly fromRev: number;
    readonly generation: {
      readonly incarnation: string;
      readonly n: number;
    };
  };
  "patches.subscribe": {
    readonly projectId: string;
    readonly branch: string;
    readonly fromRev: number;
    readonly generation: {
      readonly incarnation: string;
      readonly n: number;
    };
  };
  "project.status": {
    readonly projectId: string;
  };
  "project.takeover": {
    readonly projectId: string;
    readonly confirm: boolean;
    readonly challenge?: string | undefined;
    readonly branch?: string | undefined;
  };
  "project.verify": {
    readonly projectId: string;
  };
  "project.rebuild": {
    readonly projectId: string;
  };
  "project.compact": {
    readonly projectId: string;
  };
  "project.recover": {
    readonly projectId: string;
    readonly txId?: string | undefined;
    readonly author?: string | undefined;
    readonly create?: string | undefined;
    readonly importDir?: string | undefined;
    readonly dismiss?: string | undefined;
    readonly dryRun?: boolean | undefined;
  };
  "project.acknowledgeRewind": {
    readonly projectId: string;
    readonly branch: string;
    readonly generation: number;
  };
  "project.acknowledgeSalvage": {
    readonly projectId: string;
    readonly copy: string;
  };
  "project.events": {
    readonly projectId: string;
  };
  "tx.get": {
    readonly projectId: string;
    readonly txId: string;
  };
  "history.drop": {
    readonly projectId: string;
    readonly txId: string;
    readonly author: string;
    readonly dryRun?: boolean | undefined;
    readonly argsHash?: string | undefined;
    readonly from: string;
    readonly into: string;
    readonly drops?: ReadonlyArray<string> | undefined;
    readonly undrops?: ReadonlyArray<string> | undefined;
  };
  "review.request": {
    readonly projectId: string;
    readonly source: string;
    readonly into?: string | undefined;
    readonly title: string;
    readonly summary?: string | undefined;
  };
  "review.comment": {
    readonly itemId: string;
    readonly body: string;
    readonly at?: string | undefined;
    readonly txId?: string | undefined;
  };
  "review.refresh": {
    readonly itemId: string;
  };
  "review.list": {
    readonly projectId: string;
    readonly state?: ("open" | "changesRequested" | "merged" | "rejected" | "dismissed" | "superseded") | undefined;
    readonly kind?: ("branchReview" | "mergeConflict" | "pluginSuggestion") | undefined;
  };
  "review.get": {
    readonly itemId: string;
  };
  "review.watch": {
    readonly projectId: string;
  };
  "review.decide": {
    readonly itemId: string;
    readonly expect: {
      readonly sourceSeq: number;
      readonly sourceHash?: string | undefined;
      readonly targetSeq: number;
      readonly targetHash?: string | undefined;
      readonly plannedAt: number;
    };
    readonly decisions?: | ReadonlyArray<{
        readonly txId: string;
        readonly decision: "accept" | "reject" | "pending";
        readonly reason?: string | undefined;
      }>
    | undefined;
    readonly requestChanges?: | {
        readonly reason?: string | undefined;
      }
    | undefined;
  };
  "review.merge": {
    readonly itemId: string;
    readonly expect: {
      readonly sourceSeq: number;
      readonly sourceHash?: string | undefined;
      readonly targetSeq: number;
      readonly targetHash?: string | undefined;
      readonly plannedAt: number;
    };
    readonly acceptPending?: boolean | undefined;
    readonly idemKey: string;
  };
  "review.close": {
    readonly itemId: string;
    readonly state: "rejected" | "dismissed";
  };
  "review.policy": {
    readonly projectId: string;
    readonly protected?: ReadonlyArray<string> | undefined;
    readonly protect?: ReadonlyArray<string> | undefined;
    readonly unprotect?: ReadonlyArray<string> | undefined;
    readonly requireReview?: boolean | undefined;
    readonly autoMerge?: | {
        readonly enabled: boolean;
        readonly roles?: ReadonlyArray<string> | undefined;
        readonly critics?: | ReadonlyArray<{
            readonly id: string;
            readonly sha256: string;
          }>
        | undefined;
        readonly into?: string | undefined;
      }
    | undefined;
    readonly challenge?: string | undefined;
  };
  "review.policy.get": {
    readonly projectId: string;
  };
  "server.hello": {
    readonly clientNonce?: string | undefined;
    readonly env?: string | undefined;
    readonly endpoint?: string | undefined;
    readonly credential?: | (| {
          readonly kind: "local" | "console";
        }
      | {
          readonly kind: "agent" | "mcp";
          readonly id: string;
        })
    | undefined;
    readonly protocol?: | {
        readonly min: number;
        readonly max: number;
      }
    | undefined;
    readonly ui?: | {
        readonly surfaces: ReadonlyArray<string>;
        readonly gestures: ReadonlyArray<string>;
      }
    | undefined;
  };
  "server.status": Record<string, never>;
  "server.stop": {
    readonly challenge?: string | undefined;
  };
  "training.closedTargets.get": Record<string, never>;
  "training.closedTargets.set": {
    readonly state: "pendingCounsel" | "cleared" | "excluded";
    readonly challenge?: string | undefined;
  };
  "workspace.list": {
    readonly projectId: string;
    readonly session?: string | undefined;
    readonly all?: boolean | undefined;
    readonly registered?: boolean | undefined;
  };
  "workspace.gc": {
    readonly projectId: string;
    readonly session?: string | undefined;
    readonly olderMs?: number | undefined;
    readonly dryRun?: boolean | undefined;
    readonly list?: | {
        readonly hash: string;
        readonly count?: number | undefined;
        readonly bytes?: number | undefined;
        readonly paths?: ReadonlyArray<string> | undefined;
      }
    | undefined;
  };
  "workspace.watch": {
    readonly projectId: string;
  };
}

/**
 * Each RPC's answer as the page receives it; for a stream, one element. Where the server's value
 * may be `undefined` the wire carries `null`, so an optional member is absent, null or its value.
 */
export interface RpcSuccesses {
  "agent.session.start": {
    readonly sessionInfo: {
      readonly id: string;
      readonly projectId: string;
      readonly harness: string;
      readonly provider: "openrouter" | "anthropic" | "openai" | "local";
      readonly model: string;
      readonly weights: "open" | "closed" | "unknown";
      readonly role: string;
      readonly roleId?: string;
      readonly roleSha256?: string;
      readonly promptId?: string;
      readonly promptSha256?: string;
      readonly mode: "plan" | "draft" | "auto";
      readonly rootBranch?: string;
      readonly base: {
        readonly branch: string;
        readonly seq: number;
        readonly hash?: string;
      };
      readonly parent?: string;
      readonly rootSession?: string;
      readonly depth?: number;
      readonly status: "starting" | "idle" | "running" | "waitingApproval" | "interrupted" | "ended";
      readonly statusReason?: string;
      readonly credentialId: string;
      readonly budget: {
        readonly tokens?: number;
        readonly moneyMicros?: number;
        readonly wallMs?: number;
        readonly modelCallsPerRun?: number;
        readonly toolCallsPerRun?: number;
      };
      readonly usage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
      readonly creator: {
        readonly principal: {
          readonly kind: "anonymous" | "local" | "console" | "device" | "agent" | "mcp" | "plugin";
          readonly id: string;
        };
        readonly actor?: {
          readonly kind: string;
          readonly id: string;
        };
      };
      readonly createdAt: number;
      readonly endedAt?: number;
      readonly title?: string;
      readonly trigger?: "savedPrompt" | "eval";
      readonly eval?: {
        readonly runId: string;
        readonly taskId: string;
        readonly variant: string;
      };
    };
    readonly runInfo?: {
      readonly id: string;
      readonly session: string;
      readonly seq: number;
      readonly trigger: string;
      readonly status: "running" | "completed" | "interrupted" | "failed";
      readonly startedAt: number;
      readonly endedAt?: number;
      readonly headAtStart?: number;
      readonly stopReason?: string;
      readonly usage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
    };
    readonly warnings?: ReadonlyArray<{
      readonly code: string;
      readonly message: string;
      readonly details: {
        readonly [key: string]: unknown;
      };
      readonly fix?: string;
    }>;
  };
  "agent.session.prompt": {
    readonly runInfo: {
      readonly id: string;
      readonly session: string;
      readonly seq: number;
      readonly trigger: string;
      readonly status: "running" | "completed" | "interrupted" | "failed";
      readonly startedAt: number;
      readonly endedAt?: number;
      readonly headAtStart?: number;
      readonly stopReason?: string;
      readonly usage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
    };
  };
  "agent.session.steer": {
    readonly queued: boolean;
  };
  "agent.session.interrupt": {
    readonly sessionInfo: {
      readonly id: string;
      readonly projectId: string;
      readonly harness: string;
      readonly provider: "openrouter" | "anthropic" | "openai" | "local";
      readonly model: string;
      readonly weights: "open" | "closed" | "unknown";
      readonly role: string;
      readonly roleId?: string;
      readonly roleSha256?: string;
      readonly promptId?: string;
      readonly promptSha256?: string;
      readonly mode: "plan" | "draft" | "auto";
      readonly rootBranch?: string;
      readonly base: {
        readonly branch: string;
        readonly seq: number;
        readonly hash?: string;
      };
      readonly parent?: string;
      readonly rootSession?: string;
      readonly depth?: number;
      readonly status: "starting" | "idle" | "running" | "waitingApproval" | "interrupted" | "ended";
      readonly statusReason?: string;
      readonly credentialId: string;
      readonly budget: {
        readonly tokens?: number;
        readonly moneyMicros?: number;
        readonly wallMs?: number;
        readonly modelCallsPerRun?: number;
        readonly toolCallsPerRun?: number;
      };
      readonly usage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
      readonly creator: {
        readonly principal: {
          readonly kind: "anonymous" | "local" | "console" | "device" | "agent" | "mcp" | "plugin";
          readonly id: string;
        };
        readonly actor?: {
          readonly kind: string;
          readonly id: string;
        };
      };
      readonly createdAt: number;
      readonly endedAt?: number;
      readonly title?: string;
      readonly trigger?: "savedPrompt" | "eval";
      readonly eval?: {
        readonly runId: string;
        readonly taskId: string;
        readonly variant: string;
      };
    };
  };
  "agent.session.resume": {
    readonly sessionInfo: {
      readonly id: string;
      readonly projectId: string;
      readonly harness: string;
      readonly provider: "openrouter" | "anthropic" | "openai" | "local";
      readonly model: string;
      readonly weights: "open" | "closed" | "unknown";
      readonly role: string;
      readonly roleId?: string;
      readonly roleSha256?: string;
      readonly promptId?: string;
      readonly promptSha256?: string;
      readonly mode: "plan" | "draft" | "auto";
      readonly rootBranch?: string;
      readonly base: {
        readonly branch: string;
        readonly seq: number;
        readonly hash?: string;
      };
      readonly parent?: string;
      readonly rootSession?: string;
      readonly depth?: number;
      readonly status: "starting" | "idle" | "running" | "waitingApproval" | "interrupted" | "ended";
      readonly statusReason?: string;
      readonly credentialId: string;
      readonly budget: {
        readonly tokens?: number;
        readonly moneyMicros?: number;
        readonly wallMs?: number;
        readonly modelCallsPerRun?: number;
        readonly toolCallsPerRun?: number;
      };
      readonly usage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
      readonly creator: {
        readonly principal: {
          readonly kind: "anonymous" | "local" | "console" | "device" | "agent" | "mcp" | "plugin";
          readonly id: string;
        };
        readonly actor?: {
          readonly kind: string;
          readonly id: string;
        };
      };
      readonly createdAt: number;
      readonly endedAt?: number;
      readonly title?: string;
      readonly trigger?: "savedPrompt" | "eval";
      readonly eval?: {
        readonly runId: string;
        readonly taskId: string;
        readonly variant: string;
      };
    };
    readonly runInfo?: {
      readonly id: string;
      readonly session: string;
      readonly seq: number;
      readonly trigger: string;
      readonly status: "running" | "completed" | "interrupted" | "failed";
      readonly startedAt: number;
      readonly endedAt?: number;
      readonly headAtStart?: number;
      readonly stopReason?: string;
      readonly usage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
    };
    readonly notice?: string;
    readonly roleChange?: {
      readonly pinned: boolean;
      readonly available: boolean;
    };
  };
  "agent.session.end": {
    readonly sessionInfo: {
      readonly id: string;
      readonly projectId: string;
      readonly harness: string;
      readonly provider: "openrouter" | "anthropic" | "openai" | "local";
      readonly model: string;
      readonly weights: "open" | "closed" | "unknown";
      readonly role: string;
      readonly roleId?: string;
      readonly roleSha256?: string;
      readonly promptId?: string;
      readonly promptSha256?: string;
      readonly mode: "plan" | "draft" | "auto";
      readonly rootBranch?: string;
      readonly base: {
        readonly branch: string;
        readonly seq: number;
        readonly hash?: string;
      };
      readonly parent?: string;
      readonly rootSession?: string;
      readonly depth?: number;
      readonly status: "starting" | "idle" | "running" | "waitingApproval" | "interrupted" | "ended";
      readonly statusReason?: string;
      readonly credentialId: string;
      readonly budget: {
        readonly tokens?: number;
        readonly moneyMicros?: number;
        readonly wallMs?: number;
        readonly modelCallsPerRun?: number;
        readonly toolCallsPerRun?: number;
      };
      readonly usage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
      readonly creator: {
        readonly principal: {
          readonly kind: "anonymous" | "local" | "console" | "device" | "agent" | "mcp" | "plugin";
          readonly id: string;
        };
        readonly actor?: {
          readonly kind: string;
          readonly id: string;
        };
      };
      readonly createdAt: number;
      readonly endedAt?: number;
      readonly title?: string;
      readonly trigger?: "savedPrompt" | "eval";
      readonly eval?: {
        readonly runId: string;
        readonly taskId: string;
        readonly variant: string;
      };
    };
  };
  "agent.session.wait": {
    readonly children: ReadonlyArray<{
      readonly session: string;
      readonly status: "starting" | "idle" | "running" | "waitingApproval" | "interrupted" | "ended";
      readonly reason?: string;
      readonly branch?: string;
      readonly summary?: string;
    }>;
  };
  "agent.session.rollback": {
    readonly sessionInfo: {
      readonly id: string;
      readonly projectId: string;
      readonly harness: string;
      readonly provider: "openrouter" | "anthropic" | "openai" | "local";
      readonly model: string;
      readonly weights: "open" | "closed" | "unknown";
      readonly role: string;
      readonly roleId?: string;
      readonly roleSha256?: string;
      readonly promptId?: string;
      readonly promptSha256?: string;
      readonly mode: "plan" | "draft" | "auto";
      readonly rootBranch?: string;
      readonly base: {
        readonly branch: string;
        readonly seq: number;
        readonly hash?: string;
      };
      readonly parent?: string;
      readonly rootSession?: string;
      readonly depth?: number;
      readonly status: "starting" | "idle" | "running" | "waitingApproval" | "interrupted" | "ended";
      readonly statusReason?: string;
      readonly credentialId: string;
      readonly budget: {
        readonly tokens?: number;
        readonly moneyMicros?: number;
        readonly wallMs?: number;
        readonly modelCallsPerRun?: number;
        readonly toolCallsPerRun?: number;
      };
      readonly usage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
      readonly creator: {
        readonly principal: {
          readonly kind: "anonymous" | "local" | "console" | "device" | "agent" | "mcp" | "plugin";
          readonly id: string;
        };
        readonly actor?: {
          readonly kind: string;
          readonly id: string;
        };
      };
      readonly createdAt: number;
      readonly endedAt?: number;
      readonly title?: string;
      readonly trigger?: "savedPrompt" | "eval";
      readonly eval?: {
        readonly runId: string;
        readonly taskId: string;
        readonly variant: string;
      };
    };
    readonly undone: ReadonlyArray<string>;
    readonly branches: ReadonlyArray<string>;
    readonly conversation: "rolledBack" | "kept";
    readonly restored?: ReadonlyArray<string>;
    readonly archivedBranches?: ReadonlyArray<string>;
    readonly warnings?: ReadonlyArray<{
      readonly code: string;
      readonly message: string;
      readonly details: {
        readonly [key: string]: unknown;
      };
      readonly fix?: string;
    }>;
  };
  "agent.session.list": {
    readonly sessions: ReadonlyArray<{
      readonly id: string;
      readonly projectId: string;
      readonly harness: string;
      readonly provider: "openrouter" | "anthropic" | "openai" | "local";
      readonly model: string;
      readonly weights: "open" | "closed" | "unknown";
      readonly role: string;
      readonly roleId?: string;
      readonly roleSha256?: string;
      readonly promptId?: string;
      readonly promptSha256?: string;
      readonly mode: "plan" | "draft" | "auto";
      readonly rootBranch?: string;
      readonly base: {
        readonly branch: string;
        readonly seq: number;
        readonly hash?: string;
      };
      readonly parent?: string;
      readonly rootSession?: string;
      readonly depth?: number;
      readonly status: "starting" | "idle" | "running" | "waitingApproval" | "interrupted" | "ended";
      readonly statusReason?: string;
      readonly credentialId: string;
      readonly budget: {
        readonly tokens?: number;
        readonly moneyMicros?: number;
        readonly wallMs?: number;
        readonly modelCallsPerRun?: number;
        readonly toolCallsPerRun?: number;
      };
      readonly usage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
      readonly creator: {
        readonly principal: {
          readonly kind: "anonymous" | "local" | "console" | "device" | "agent" | "mcp" | "plugin";
          readonly id: string;
        };
        readonly actor?: {
          readonly kind: string;
          readonly id: string;
        };
      };
      readonly createdAt: number;
      readonly endedAt?: number;
      readonly title?: string;
      readonly trigger?: "savedPrompt" | "eval";
      readonly eval?: {
        readonly runId: string;
        readonly taskId: string;
        readonly variant: string;
      };
    }>;
    readonly next?: string;
  };
  "agent.session.get": {
    readonly sessionInfo: {
      readonly id: string;
      readonly projectId: string;
      readonly harness: string;
      readonly provider: "openrouter" | "anthropic" | "openai" | "local";
      readonly model: string;
      readonly weights: "open" | "closed" | "unknown";
      readonly role: string;
      readonly roleId?: string;
      readonly roleSha256?: string;
      readonly promptId?: string;
      readonly promptSha256?: string;
      readonly mode: "plan" | "draft" | "auto";
      readonly rootBranch?: string;
      readonly base: {
        readonly branch: string;
        readonly seq: number;
        readonly hash?: string;
      };
      readonly parent?: string;
      readonly rootSession?: string;
      readonly depth?: number;
      readonly status: "starting" | "idle" | "running" | "waitingApproval" | "interrupted" | "ended";
      readonly statusReason?: string;
      readonly credentialId: string;
      readonly budget: {
        readonly tokens?: number;
        readonly moneyMicros?: number;
        readonly wallMs?: number;
        readonly modelCallsPerRun?: number;
        readonly toolCallsPerRun?: number;
      };
      readonly usage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
      readonly creator: {
        readonly principal: {
          readonly kind: "anonymous" | "local" | "console" | "device" | "agent" | "mcp" | "plugin";
          readonly id: string;
        };
        readonly actor?: {
          readonly kind: string;
          readonly id: string;
        };
      };
      readonly createdAt: number;
      readonly endedAt?: number;
      readonly title?: string;
      readonly trigger?: "savedPrompt" | "eval";
      readonly eval?: {
        readonly runId: string;
        readonly taskId: string;
        readonly variant: string;
      };
    };
    readonly runs: ReadonlyArray<{
      readonly id: string;
      readonly session: string;
      readonly seq: number;
      readonly trigger: string;
      readonly status: "running" | "completed" | "interrupted" | "failed";
      readonly startedAt: number;
      readonly endedAt?: number;
      readonly headAtStart?: number;
      readonly stopReason?: string;
      readonly usage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
    }>;
    readonly approvals: ReadonlyArray<{
      readonly id: string;
      readonly session: string;
      readonly kind: string;
      readonly status: "open" | "answered" | "expired";
      readonly subject: {
        readonly [key: string]: unknown;
      };
      readonly argsHash: string;
      readonly requestedAt: number;
      readonly expiresAt: number;
      readonly decision?: "allow" | "deny";
      readonly by?: string;
      readonly answeredAt?: number;
      readonly consumedAt?: number;
    }>;
    readonly projectRules?: "none" | "trusted" | "untrusted" | "changed";
    readonly warnings?: ReadonlyArray<{
      readonly code: string;
      readonly message: string;
      readonly details: {
        readonly [key: string]: unknown;
      };
      readonly fix?: string;
    }>;
  };
  "agent.session.delete": {
    readonly deleted: true;
    readonly gc?: {
      readonly list: {
        readonly hash: string;
        readonly count?: number | null;
        readonly bytes?: number | null;
        readonly paths?: ReadonlyArray<string> | null;
      };
      readonly deletedFiles: ReadonlyArray<string>;
      readonly skipped: ReadonlyArray<{
        readonly path: string;
        readonly reason: "changed" | "resumed" | "committed" | "busy" | "failed";
      }>;
      readonly bytes: number;
      readonly foldersTotal: number;
      readonly dryRun?: true | null;
      readonly more?: true | null;
    };
    readonly gcError?: {
      readonly code: string;
      readonly message: string;
      readonly fix?: string;
    };
  };
  "agent.watch": | {
      readonly type: "nodeAdded";
      readonly nodeInfo: | {
          readonly id: string;
          readonly runId: string;
          readonly session: string;
          readonly seq: number;
          readonly kind: "userMessage";
          readonly providerId?: string;
          readonly callId?: string;
          readonly payload?: {
            readonly text?: string;
            readonly clientContext?: {
              readonly timeline?: string;
              readonly selection?: ReadonlyArray<{
                readonly kind: string;
                readonly id: string;
              } & {
                readonly [key: string]: unknown;
              }>;
              readonly visible?: {
                readonly from: string;
                readonly to: string;
              } & {
                readonly [key: string]: unknown;
              };
              readonly playhead?: string;
              readonly branch?: string;
              readonly rev?: number;
            } & {
              readonly [key: string]: unknown;
            };
            readonly clientContextHead?: number;
            readonly trigger?: string;
            readonly attachments?: ReadonlyArray<| {
                readonly type: "text";
                readonly text: string;
              }
            | {
                readonly type: "image";
                readonly mediaType: string;
                readonly data: string;
              }
            | {
                readonly type: string;
              } & {
                readonly [key: string]: unknown;
              }>;
            readonly hookContext?: {
              readonly event: string;
            } & {
              readonly [key: string]: unknown;
            };
            readonly role?: string;
            readonly blocks?: ReadonlyArray<| {
                readonly type: "text";
                readonly text: string;
              }
            | {
                readonly type: "image";
                readonly mediaType: string;
                readonly data: string;
              }
            | {
                readonly type: string;
              } & {
                readonly [key: string]: unknown;
              }>;
          } & {
            readonly [key: string]: unknown;
          };
          readonly blobRef?: string;
          readonly createdAt: number;
          readonly rolledBack?: boolean;
        }
      | {
          readonly id: string;
          readonly runId: string;
          readonly session: string;
          readonly seq: number;
          readonly kind: "assistantMessage";
          readonly providerId?: string;
          readonly callId?: string;
          readonly payload?: {
            readonly role: string;
            readonly blocks?: ReadonlyArray<| {
                readonly type: "text";
                readonly text: string;
              }
            | {
                readonly type: "image";
                readonly mediaType: string;
                readonly data: string;
              }
            | {
                readonly type: string;
              } & {
                readonly [key: string]: unknown;
              }>;
          } & {
            readonly [key: string]: unknown;
          };
          readonly blobRef?: string;
          readonly createdAt: number;
          readonly rolledBack?: boolean;
        }
      | {
          readonly id: string;
          readonly runId: string;
          readonly session: string;
          readonly seq: number;
          readonly kind: "reasoning";
          readonly providerId?: string;
          readonly callId?: string;
          readonly payload?: {
            readonly text?: string;
            readonly summary?: string;
          } & {
            readonly [key: string]: unknown;
          };
          readonly blobRef?: string;
          readonly createdAt: number;
          readonly rolledBack?: boolean;
        }
      | {
          readonly id: string;
          readonly runId: string;
          readonly session: string;
          readonly seq: number;
          readonly kind: "plan";
          readonly providerId?: string;
          readonly callId?: string;
          readonly payload?: {
            readonly steps: ReadonlyArray<{
              readonly text: string;
              readonly status: string;
            } & {
              readonly [key: string]: unknown;
            }>;
          } & {
            readonly [key: string]: unknown;
          };
          readonly blobRef?: string;
          readonly createdAt: number;
          readonly rolledBack?: boolean;
        }
      | {
          readonly id: string;
          readonly runId: string;
          readonly session: string;
          readonly seq: number;
          readonly kind: "toolCall";
          readonly providerId?: string;
          readonly callId?: string;
          readonly payload?: {
            readonly v: number;
            readonly kind: string;
            readonly commands: ReadonlyArray<{
              readonly id: string;
              readonly name: string;
              readonly argv: ReadonlyArray<string>;
              readonly argvMore?: number;
              readonly unknown?: boolean;
              readonly args?: {
                readonly args: ReadonlyArray<string>;
                readonly flags: {
                  readonly [key: string]: ReadonlyArray<string>;
                };
              } & {
                readonly [key: string]: unknown;
              };
            } & {
              readonly [key: string]: unknown;
            }>;
            readonly opaque?: boolean;
            readonly more?: number;
            readonly raw: {
              readonly tool: string;
            } & {
              readonly [key: string]: unknown;
            };
          } & {
            readonly [key: string]: unknown;
          };
          readonly blobRef?: string;
          readonly createdAt: number;
          readonly rolledBack?: boolean;
        }
      | {
          readonly id: string;
          readonly runId: string;
          readonly session: string;
          readonly seq: number;
          readonly kind: "toolResult";
          readonly providerId?: string;
          readonly callId?: string;
          readonly payload?: {
            readonly ok: boolean;
          } & {
            readonly [key: string]: unknown;
          };
          readonly blobRef?: string;
          readonly createdAt: number;
          readonly rolledBack?: boolean;
        }
      | {
          readonly id: string;
          readonly runId: string;
          readonly session: string;
          readonly seq: number;
          readonly kind: "approval";
          readonly providerId?: string;
          readonly callId?: string;
          readonly payload?: {
            readonly kind: string;
            readonly decision?: string;
            readonly by?: string;
            readonly reason?: string;
            readonly status?: string;
            readonly approvalId?: string;
            readonly requestId?: string;
            readonly tool?: string;
            readonly providerId?: string;
            readonly callId?: string;
            readonly answeredBy?: string;
            readonly reviewer?: string;
            readonly code?: string;
            readonly risk?: string;
            readonly layer?: string;
            readonly command?: string;
            readonly spelling?: string;
            readonly rule?: string;
            readonly escalation?: {
              readonly type: string;
              readonly reason?: string;
              readonly code?: string;
              readonly classifierApprovable?: boolean;
            } & {
              readonly [key: string]: unknown;
            };
          } & {
            readonly [key: string]: unknown;
          };
          readonly blobRef?: string;
          readonly createdAt: number;
          readonly rolledBack?: boolean;
        }
      | {
          readonly id: string;
          readonly runId: string;
          readonly session: string;
          readonly seq: number;
          readonly kind: "subagent";
          readonly providerId?: string;
          readonly callId?: string;
          readonly payload?: {
            readonly status: string;
            readonly reason?: string;
            readonly branch?: string;
            readonly summary?: string;
            readonly child?: string;
          } & {
            readonly [key: string]: unknown;
          };
          readonly blobRef?: string;
          readonly createdAt: number;
          readonly rolledBack?: boolean;
        }
      | {
          readonly id: string;
          readonly runId: string;
          readonly session: string;
          readonly seq: number;
          readonly kind: "usage";
          readonly providerId?: string;
          readonly callId?: string;
          readonly payload?: {
            readonly input: number;
            readonly output: number;
            readonly cacheRead: number;
            readonly cacheWrite: number;
            readonly reasoning: number;
            readonly moneyMicros: number;
            readonly costBasis?: string;
            readonly estimated?: boolean;
          } & {
            readonly [key: string]: unknown;
          };
          readonly blobRef?: string;
          readonly createdAt: number;
          readonly rolledBack?: boolean;
        }
      | {
          readonly id: string;
          readonly runId: string;
          readonly session: string;
          readonly seq: number;
          readonly kind: "notice";
          readonly providerId?: string;
          readonly callId?: string;
          readonly payload?: {
            readonly duplicateToolCall?: string;
            readonly unmatchedToolResult?: string;
            readonly unknownEvent?: string;
            readonly review?: {
              readonly itemId?: string;
              readonly branch: string;
              readonly headSeq: number;
            } & {
              readonly [key: string]: unknown;
            };
            readonly sandboxViolation?: {
              readonly op: string;
              readonly rootKind: string;
              readonly profile?: string;
            } & {
              readonly [key: string]: unknown;
            };
            readonly budget?: string;
            readonly roleChanged?: {
              readonly roleId: string;
              readonly recordedSha256: string;
              readonly currentSha256?: string;
              readonly pinned?: boolean;
            } & {
              readonly [key: string]: unknown;
            };
          } & {
            readonly [key: string]: unknown;
          };
          readonly blobRef?: string;
          readonly createdAt: number;
          readonly rolledBack?: boolean;
        }
      | {
          readonly id: string;
          readonly runId: string;
          readonly session: string;
          readonly seq: number;
          readonly kind: "error";
          readonly providerId?: string;
          readonly callId?: string;
          readonly payload?: {
            readonly code: string;
            readonly message: string;
            readonly details?: {
              readonly [key: string]: unknown;
            };
            readonly fix?: string;
          } & {
            readonly [key: string]: unknown;
          };
          readonly blobRef?: string;
          readonly createdAt: number;
          readonly rolledBack?: boolean;
        }
      | {
          readonly id: string;
          readonly runId: string;
          readonly session: string;
          readonly seq: number;
          readonly kind: "summary";
          readonly providerId?: string;
          readonly callId?: string;
          readonly payload?: {
            readonly prompt: string;
            readonly text: string;
          } & {
            readonly [key: string]: unknown;
          };
          readonly blobRef?: string;
          readonly createdAt: number;
          readonly rolledBack?: boolean;
        }
      | {
          readonly id: string;
          readonly runId: string;
          readonly session: string;
          readonly seq: number;
          readonly kind: "note";
          readonly providerId?: string;
          readonly callId?: string;
          readonly payload?: {
            readonly text: string;
          } & {
            readonly [key: string]: unknown;
          };
          readonly blobRef?: string;
          readonly createdAt: number;
          readonly rolledBack?: boolean;
        }
      | unknown;
    }
  | {
      readonly type: "delta";
      readonly runId: string;
      readonly text: string;
      readonly callId?: string;
      readonly kind: string;
    }
  | {
      readonly type: "statusChanged";
      readonly status: "starting" | "idle" | "running" | "waitingApproval" | "interrupted" | "ended";
      readonly reason?: string;
      readonly runId?: string;
    }
  | {
      readonly type: "usageUpdated";
      readonly runId?: string;
      readonly usage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
      readonly sessionUsage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
      readonly budget: {
        readonly tokensUse: {
          readonly limit: number;
          readonly used: number;
        };
        readonly moneyMicrosUse: {
          readonly limit: number;
          readonly used: number;
        };
        readonly wallMsUse: {
          readonly limit: number;
          readonly used: number;
        };
      };
    }
  | {
      readonly type: "approvalOpened";
      readonly approval: {
        readonly id: string;
        readonly session: string;
        readonly kind: string;
        readonly status: "open" | "answered" | "expired";
        readonly subject: {
          readonly [key: string]: unknown;
        };
        readonly argsHash: string;
        readonly requestedAt: number;
        readonly expiresAt: number;
        readonly decision?: "allow" | "deny";
        readonly by?: string;
        readonly answeredAt?: number;
        readonly consumedAt?: number;
      };
    }
  | {
      readonly type: string;
    } & {
      readonly [key: string]: unknown;
    };
  "agent.approval.list": {
    readonly approvals: ReadonlyArray<{
      readonly id: string;
      readonly session: string;
      readonly kind: string;
      readonly status: "open" | "answered" | "expired";
      readonly subject: {
        readonly [key: string]: unknown;
      };
      readonly argsHash: string;
      readonly requestedAt: number;
      readonly expiresAt: number;
      readonly decision?: "allow" | "deny";
      readonly by?: string;
      readonly answeredAt?: number;
      readonly consumedAt?: number;
    }>;
  };
  "agent.approval.answer": {
    readonly approval: {
      readonly id: string;
      readonly session: string;
      readonly kind: string;
      readonly status: "open" | "answered" | "expired";
      readonly subject: {
        readonly [key: string]: unknown;
      };
      readonly argsHash: string;
      readonly requestedAt: number;
      readonly expiresAt: number;
      readonly decision?: "allow" | "deny";
      readonly by?: string;
      readonly answeredAt?: number;
      readonly consumedAt?: number;
    };
    readonly rule?: {
      readonly id: string;
      readonly effect: "allow" | "ask" | "deny";
      readonly command: string;
      readonly where?: {
        readonly branch?: string;
        readonly mode?: "plan" | "draft" | "auto";
        readonly preset?: string;
        readonly bytesOver?: number;
        readonly costOver?: number;
        readonly minutesOver?: number;
        readonly pluginHolds?: ReadonlyArray<"net" | "secrets">;
      };
      readonly layer: "managed" | "local" | "project" | "user" | "role" | "default";
      readonly source: string;
      readonly createdBy?: string;
      readonly createdAt: number;
      readonly projectId?: string;
      readonly session?: string;
      readonly applies: boolean;
      readonly remembered?: true;
      readonly refused?: "whereInvalid";
      readonly unknownWhere?: ReadonlyArray<string>;
      readonly hostPath?: "own" | "foreign";
      readonly adoptable?: true;
      readonly origin?: "adopt";
      readonly declined?: true;
      readonly rootState?: "unmapped" | "changed";
      readonly rootPath?: string;
      readonly renamed?: {
        readonly to: string;
        readonly state: "live" | "retired";
      };
      readonly oldNamesOnly?: true;
    };
    readonly notice?: string;
  };
  "agent.approval.wait": {
    readonly approval: {
      readonly id: string;
      readonly session: string;
      readonly kind: string;
      readonly status: "open" | "answered" | "expired";
      readonly subject: {
        readonly [key: string]: unknown;
      };
      readonly argsHash: string;
      readonly requestedAt: number;
      readonly expiresAt: number;
      readonly decision?: "allow" | "deny";
      readonly by?: string;
      readonly answeredAt?: number;
      readonly consumedAt?: number;
    };
  };
  "agent.providers": {
    readonly providers: ReadonlyArray<{
      readonly harness: "builtin" | "claudeCode" | "codex" | "fake" | "plugin";
      readonly detected: boolean;
      readonly version?: string;
      readonly supported?: boolean;
      readonly signedIn?: boolean | null;
      readonly account?: string;
      readonly harnessCapabilities: {
        readonly steer: boolean;
        readonly rollback: boolean;
        readonly resume: boolean;
        readonly reasoningSupported: boolean;
        readonly images: boolean;
        readonly parallelTools: boolean;
        readonly costReported: boolean;
        readonly exactCapture: boolean;
        readonly nativeSubagents: boolean;
      };
      readonly floor?: string;
      readonly path?: string;
      readonly authMethod?: string;
      readonly accountHash?: string;
      readonly planType?: string;
      readonly warnings?: ReadonlyArray<{
        readonly code: string;
        readonly message: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
      }>;
      readonly enabled?: boolean;
      readonly error?: {
        readonly code: string;
        readonly message: string;
        readonly fix?: string;
      };
    }>;
    readonly openrouter: {
      readonly keySet: boolean;
      readonly projects?: ReadonlyArray<string>;
    };
    readonly local: {
      readonly configured: boolean;
      readonly preset?: "ollama" | "lmstudio" | "custom";
      readonly reachable?: boolean;
    };
    readonly warnings?: ReadonlyArray<{
      readonly code: string;
      readonly message: string;
      readonly details: {
        readonly [key: string]: unknown;
      };
      readonly fix?: string;
    }>;
  };
  "agent.self": {
    readonly session: string;
    readonly projectId: string;
    readonly rootBranch?: string;
    readonly defaultBranch: string;
    readonly tries: ReadonlyArray<{
      readonly branch: string;
      readonly previousDefault: string;
    }>;
  };
  "agent.self.try": {
    readonly session: string;
    readonly projectId: string;
    readonly rootBranch?: string;
    readonly defaultBranch: string;
    readonly tries: ReadonlyArray<{
      readonly branch: string;
      readonly previousDefault: string;
    }>;
  };
  "agent.context": {
    readonly project?: {
      readonly id: string;
      readonly name: string;
    };
    readonly branch?: string;
    readonly head?: number;
    readonly session?: string;
    readonly mode?: "plan" | "draft" | "auto";
    readonly role?: string;
    readonly harness?: "builtin" | "claudeCode" | "codex" | "fake" | "plugin";
    readonly model?: string;
    readonly parent?: string;
    readonly budgets?: ReadonlyArray<{
      readonly kind: "tokens" | "moneyMicros" | "wallMs" | "modelCalls" | "toolCalls";
      readonly limit: number;
      readonly used: number;
      readonly reserved: number;
      readonly left: number;
    }>;
    readonly approvals?: ReadonlyArray<{
      readonly id: string;
      readonly kind: string;
      readonly command?: string;
    }>;
    readonly approvalsTotal?: number;
    readonly children?: ReadonlyArray<{
      readonly session: string;
      readonly role: string;
      readonly status: "starting" | "idle" | "running" | "waitingApproval" | "interrupted" | "ended";
    }>;
    readonly childrenTotal?: number;
    readonly notes?: ReadonlyArray<{
      readonly node: string;
      readonly createdAt: number;
      readonly text: string;
    }>;
    readonly notesTotal?: number;
    readonly tries?: ReadonlyArray<string>;
    readonly triesTotal?: number;
  };
  "agent.note": {
    readonly node: string;
    readonly path: string;
  };
  "agent.guide": | {
      readonly kind: "list";
      readonly serverVersion: string;
      readonly topics: ReadonlyArray<{
        readonly slug: string;
        readonly title: string;
        readonly summary: string;
      }>;
    }
  | {
      readonly kind: "topic";
      readonly serverVersion: string;
      readonly topic: {
        readonly slug: string;
        readonly title: string;
        readonly revision: number;
        readonly text: string;
      };
    };
  "agent.rules.list": {
    readonly rules: ReadonlyArray<{
      readonly id: string;
      readonly effect: "allow" | "ask" | "deny";
      readonly command: string;
      readonly where?: {
        readonly branch?: string;
        readonly mode?: "plan" | "draft" | "auto";
        readonly preset?: string;
        readonly bytesOver?: number;
        readonly costOver?: number;
        readonly minutesOver?: number;
        readonly pluginHolds?: ReadonlyArray<"net" | "secrets">;
      };
      readonly layer: "managed" | "local" | "project" | "user" | "role" | "default";
      readonly source: string;
      readonly createdBy?: string;
      readonly createdAt: number;
      readonly projectId?: string;
      readonly session?: string;
      readonly applies: boolean;
      readonly remembered?: true;
      readonly refused?: "whereInvalid";
      readonly unknownWhere?: ReadonlyArray<string>;
      readonly hostPath?: "own" | "foreign";
      readonly adoptable?: true;
      readonly origin?: "adopt";
      readonly declined?: true;
      readonly rootState?: "unmapped" | "changed";
      readonly rootPath?: string;
      readonly renamed?: {
        readonly to: string;
        readonly state: "live" | "retired";
      };
      readonly oldNamesOnly?: true;
    }>;
    readonly projectRules?: "none" | "trusted" | "untrusted" | "changed";
    readonly rulesHash?: string;
    readonly projectRulesReason?: "deleted" | "unreadable" | "invalidRules";
    readonly rememberedSkipped?: ReadonlyArray<| {
        readonly id?: string;
        readonly reason: "unreadable" | "notRules" | "unknownVersion" | "conflicted" | "invalid" | "notExact";
      }
    | {
        readonly id: string;
        readonly reason: "refusedSegment";
        readonly effect: "allow" | "deny";
        readonly command: string;
      }>;
    readonly rememberedHash?: string;
    readonly rootsHash?: string;
    readonly projectCustomise?: {
      readonly status: "none" | "untrusted" | "trusted" | "changed" | "unreadable";
      readonly customiseHash?: string;
      readonly reason?: string;
      readonly fileText?: string;
      readonly namedProfile?: {
        readonly id: string;
        readonly sha256?: string;
        readonly definitionJson?: string;
      };
      readonly pluginSettings?: ReadonlyArray<{
        readonly key: string;
        readonly valueJson: string;
      }>;
      readonly ignored?: ReadonlyArray<{
        readonly key?: string;
        readonly kind?: string;
        readonly name?: string;
        readonly fromProfile?: string;
        readonly reason: string;
      }>;
      readonly suggestions?: ReadonlyArray<{
        readonly id: string;
        readonly projectId: string;
        readonly reason: string;
        readonly from: "projectFile";
      }>;
    };
  };
  "agent.rules.add": {
    readonly rule: {
      readonly id: string;
      readonly effect: "allow" | "ask" | "deny";
      readonly command: string;
      readonly where?: {
        readonly branch?: string;
        readonly mode?: "plan" | "draft" | "auto";
        readonly preset?: string;
        readonly bytesOver?: number;
        readonly costOver?: number;
        readonly minutesOver?: number;
        readonly pluginHolds?: ReadonlyArray<"net" | "secrets">;
      };
      readonly layer: "managed" | "local" | "project" | "user" | "role" | "default";
      readonly source: string;
      readonly createdBy?: string;
      readonly createdAt: number;
      readonly projectId?: string;
      readonly session?: string;
      readonly applies: boolean;
      readonly remembered?: true;
      readonly refused?: "whereInvalid";
      readonly unknownWhere?: ReadonlyArray<string>;
      readonly hostPath?: "own" | "foreign";
      readonly adoptable?: true;
      readonly origin?: "adopt";
      readonly declined?: true;
      readonly rootState?: "unmapped" | "changed";
      readonly rootPath?: string;
      readonly renamed?: {
        readonly to: string;
        readonly state: "live" | "retired";
      };
      readonly oldNamesOnly?: true;
    };
  };
  "agent.rules.remove": {
    readonly removed: boolean;
    readonly forgotten?: true;
    readonly declined?: true;
  };
  "agent.rules.localize": {
    readonly movedRules: ReadonlyArray<{
      readonly id: string;
      readonly effect: "allow" | "ask" | "deny";
      readonly command: string;
      readonly where?: {
        readonly branch?: string;
        readonly mode?: "plan" | "draft" | "auto";
        readonly preset?: string;
        readonly bytesOver?: number;
        readonly costOver?: number;
        readonly minutesOver?: number;
        readonly pluginHolds?: ReadonlyArray<"net" | "secrets">;
      };
      readonly layer: "managed" | "local" | "project" | "user" | "role" | "default";
      readonly source: string;
      readonly createdBy?: string;
      readonly createdAt: number;
      readonly projectId?: string;
      readonly session?: string;
      readonly applies: boolean;
      readonly remembered?: true;
      readonly refused?: "whereInvalid";
      readonly unknownWhere?: ReadonlyArray<string>;
      readonly hostPath?: "own" | "foreign";
      readonly adoptable?: true;
      readonly origin?: "adopt";
      readonly declined?: true;
      readonly rootState?: "unmapped" | "changed";
      readonly rootPath?: string;
      readonly renamed?: {
        readonly to: string;
        readonly state: "live" | "retired";
      };
      readonly oldNamesOnly?: true;
    }>;
    readonly untrusted: ReadonlyArray<{
      readonly id: string;
      readonly effect: "allow" | "ask" | "deny";
      readonly command: string;
      readonly where?: {
        readonly branch?: string;
        readonly mode?: "plan" | "draft" | "auto";
        readonly preset?: string;
        readonly bytesOver?: number;
        readonly costOver?: number;
        readonly minutesOver?: number;
        readonly pluginHolds?: ReadonlyArray<"net" | "secrets">;
      };
      readonly layer: "managed" | "local" | "project" | "user" | "role" | "default";
      readonly source: string;
      readonly createdBy?: string;
      readonly createdAt: number;
      readonly projectId?: string;
      readonly session?: string;
      readonly applies: boolean;
      readonly remembered?: true;
      readonly refused?: "whereInvalid";
      readonly unknownWhere?: ReadonlyArray<string>;
      readonly hostPath?: "own" | "foreign";
      readonly adoptable?: true;
      readonly origin?: "adopt";
      readonly declined?: true;
      readonly rootState?: "unmapped" | "changed";
      readonly rootPath?: string;
      readonly renamed?: {
        readonly to: string;
        readonly state: "live" | "retired";
      };
      readonly oldNamesOnly?: true;
    }>;
    readonly foreign: ReadonlyArray<{
      readonly id: string;
      readonly effect: "allow" | "ask" | "deny";
      readonly command: string;
      readonly where?: {
        readonly branch?: string;
        readonly mode?: "plan" | "draft" | "auto";
        readonly preset?: string;
        readonly bytesOver?: number;
        readonly costOver?: number;
        readonly minutesOver?: number;
        readonly pluginHolds?: ReadonlyArray<"net" | "secrets">;
      };
      readonly layer: "managed" | "local" | "project" | "user" | "role" | "default";
      readonly source: string;
      readonly createdBy?: string;
      readonly createdAt: number;
      readonly projectId?: string;
      readonly session?: string;
      readonly applies: boolean;
      readonly remembered?: true;
      readonly refused?: "whereInvalid";
      readonly unknownWhere?: ReadonlyArray<string>;
      readonly hostPath?: "own" | "foreign";
      readonly adoptable?: true;
      readonly origin?: "adopt";
      readonly declined?: true;
      readonly rootState?: "unmapped" | "changed";
      readonly rootPath?: string;
      readonly renamed?: {
        readonly to: string;
        readonly state: "live" | "retired";
      };
      readonly oldNamesOnly?: true;
    }>;
    readonly relocated: ReadonlyArray<{
      readonly id: string;
      readonly effect: "allow" | "ask" | "deny";
      readonly command: string;
      readonly where?: {
        readonly branch?: string;
        readonly mode?: "plan" | "draft" | "auto";
        readonly preset?: string;
        readonly bytesOver?: number;
        readonly costOver?: number;
        readonly minutesOver?: number;
        readonly pluginHolds?: ReadonlyArray<"net" | "secrets">;
      };
      readonly layer: "managed" | "local" | "project" | "user" | "role" | "default";
      readonly source: string;
      readonly createdBy?: string;
      readonly createdAt: number;
      readonly projectId?: string;
      readonly session?: string;
      readonly applies: boolean;
      readonly remembered?: true;
      readonly refused?: "whereInvalid";
      readonly unknownWhere?: ReadonlyArray<string>;
      readonly hostPath?: "own" | "foreign";
      readonly adoptable?: true;
      readonly origin?: "adopt";
      readonly declined?: true;
      readonly rootState?: "unmapped" | "changed";
      readonly rootPath?: string;
      readonly renamed?: {
        readonly to: string;
        readonly state: "live" | "retired";
      };
      readonly oldNamesOnly?: true;
    }>;
    readonly conflicted?: ReadonlyArray<{
      readonly id: string;
      readonly effect: "allow" | "ask" | "deny";
      readonly command: string;
      readonly where?: {
        readonly branch?: string;
        readonly mode?: "plan" | "draft" | "auto";
        readonly preset?: string;
        readonly bytesOver?: number;
        readonly costOver?: number;
        readonly minutesOver?: number;
        readonly pluginHolds?: ReadonlyArray<"net" | "secrets">;
      };
      readonly layer: "managed" | "local" | "project" | "user" | "role" | "default";
      readonly source: string;
      readonly createdBy?: string;
      readonly createdAt: number;
      readonly projectId?: string;
      readonly session?: string;
      readonly applies: boolean;
      readonly remembered?: true;
      readonly refused?: "whereInvalid";
      readonly unknownWhere?: ReadonlyArray<string>;
      readonly hostPath?: "own" | "foreign";
      readonly adoptable?: true;
      readonly origin?: "adopt";
      readonly declined?: true;
      readonly rootState?: "unmapped" | "changed";
      readonly rootPath?: string;
      readonly renamed?: {
        readonly to: string;
        readonly state: "live" | "retired";
      };
      readonly oldNamesOnly?: true;
    }>;
    readonly rulesHash: string;
    readonly rememberedHash?: string;
  };
  "agent.project.trust": {
    readonly projectId: string;
    readonly rulesHash: string;
    readonly rulesTotal: number;
    readonly promptsHash?: string;
    readonly hooksHash?: string;
    readonly adoptedTotal?: number;
    readonly rememberedHash?: string;
    readonly customiseHash?: string;
    readonly trustedAt: number;
  };
  "agent.hooks.list": {
    readonly hooks: ReadonlyArray<{
      readonly layer: "managed" | "user" | "project" | "local" | "plugin";
      readonly source: string;
      readonly id: string;
      readonly event: "SessionStart" | "SessionEnd" | "UserPrompt" | "PreCommand" | "PostCommand" | "BranchReady" | "PreMerge" | "PostMerge" | "PreRender" | "PostRender" | "JobDone" | "Approval" | "Notification";
      readonly applies: boolean;
      readonly plugin?: string;
      readonly argv?: ReadonlyArray<string>;
      readonly match?: string;
      readonly path?: string;
      readonly principals?: "agent" | "all";
      readonly finCredential?: true;
      readonly timeoutS?: number;
      readonly onTimeout?: "allow" | "block";
      readonly renamed?: {
        readonly to: string;
        readonly state: "live" | "retired";
      };
      readonly oldNamesOnly?: true;
    }>;
    readonly projectHooks?: "none" | "trusted" | "untrusted" | "changed";
    readonly hooksHash?: string;
    readonly projectHooksReason?: "deleted" | "unreadable" | "invalidHooks";
    readonly projectHooksFiles?: ReadonlyArray<string>;
  };
  "agent.savedPrompt.list": {
    readonly prompts: ReadonlyArray<{
      readonly budget?: {
        readonly modelCallsPerRun?: number;
        readonly moneyMicros?: number;
        readonly tokens?: number;
        readonly toolCallsPerRun?: number;
        readonly wallMs?: number;
      };
      readonly mode: "plan" | "draft" | "auto";
      readonly name: string;
      readonly parameters: ReadonlyArray<{
        readonly max?: number;
        readonly min?: number;
        readonly name: string;
        readonly type: "int" | "string" | "enum";
        readonly values?: ReadonlyArray<string>;
        readonly defaultInt?: number;
        readonly defaultText?: string;
      }>;
      readonly role: string;
      readonly template: string;
      readonly title: string;
      readonly id: string;
      readonly source: "bundle" | "settings" | "project" | "pack";
      readonly packSource?: "bundled" | "registry" | "dev";
    }>;
    readonly ignored?: ReadonlyArray<{
      readonly budget?: {
        readonly modelCallsPerRun?: number;
        readonly moneyMicros?: number;
        readonly tokens?: number;
        readonly toolCallsPerRun?: number;
        readonly wallMs?: number;
      };
      readonly mode: "plan" | "draft" | "auto";
      readonly name: string;
      readonly parameters: ReadonlyArray<{
        readonly max?: number;
        readonly min?: number;
        readonly name: string;
        readonly type: "int" | "string" | "enum";
        readonly values?: ReadonlyArray<string>;
        readonly defaultInt?: number;
        readonly defaultText?: string;
      }>;
      readonly role: string;
      readonly template: string;
      readonly title: string;
      readonly id: string;
      readonly source: "bundle" | "settings" | "project" | "pack";
      readonly packSource?: "bundled" | "registry" | "dev";
    }>;
    readonly invalid?: ReadonlyArray<{
      readonly source: string;
      readonly name?: string;
      readonly reason: string;
    }>;
    readonly shadowed?: ReadonlyArray<{
      readonly name: string;
      readonly source: "bundle" | "settings" | "project" | "pack";
      readonly by: "bundle" | "settings" | "project" | "pack";
    }>;
    readonly projectPrompts?: "none" | "trusted" | "untrusted" | "changed";
    readonly promptsHash?: string;
  };
  "agent.savedPrompt.run": {
    readonly sessionInfo: {
      readonly id: string;
      readonly projectId: string;
      readonly harness: string;
      readonly provider: "openrouter" | "anthropic" | "openai" | "local";
      readonly model: string;
      readonly weights: "open" | "closed" | "unknown";
      readonly role: string;
      readonly roleId?: string;
      readonly roleSha256?: string;
      readonly promptId?: string;
      readonly promptSha256?: string;
      readonly mode: "plan" | "draft" | "auto";
      readonly rootBranch?: string;
      readonly base: {
        readonly branch: string;
        readonly seq: number;
        readonly hash?: string;
      };
      readonly parent?: string;
      readonly rootSession?: string;
      readonly depth?: number;
      readonly status: "starting" | "idle" | "running" | "waitingApproval" | "interrupted" | "ended";
      readonly statusReason?: string;
      readonly credentialId: string;
      readonly budget: {
        readonly tokens?: number;
        readonly moneyMicros?: number;
        readonly wallMs?: number;
        readonly modelCallsPerRun?: number;
        readonly toolCallsPerRun?: number;
      };
      readonly usage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
      readonly creator: {
        readonly principal: {
          readonly kind: "anonymous" | "local" | "console" | "device" | "agent" | "mcp" | "plugin";
          readonly id: string;
        };
        readonly actor?: {
          readonly kind: string;
          readonly id: string;
        };
      };
      readonly createdAt: number;
      readonly endedAt?: number;
      readonly title?: string;
      readonly trigger?: "savedPrompt" | "eval";
      readonly eval?: {
        readonly runId: string;
        readonly taskId: string;
        readonly variant: string;
      };
    };
    readonly runInfo?: {
      readonly id: string;
      readonly session: string;
      readonly seq: number;
      readonly trigger: string;
      readonly status: "running" | "completed" | "interrupted" | "failed";
      readonly startedAt: number;
      readonly endedAt?: number;
      readonly headAtStart?: number;
      readonly stopReason?: string;
      readonly usage: {
        readonly input: number;
        readonly output: number;
        readonly cacheRead: number;
        readonly cacheWrite: number;
        readonly reasoning: number;
        readonly moneyMicros: number;
        readonly costBasis?: "unknown" | "reported" | "priced" | "subscription";
        readonly estimated?: boolean;
      };
    };
    readonly warnings?: ReadonlyArray<{
      readonly code: string;
      readonly message: string;
      readonly details: {
        readonly [key: string]: unknown;
      };
      readonly fix?: string;
    }>;
  };
  "agent.key.set": {
    readonly keyInfo: {
      readonly id: string;
      readonly provider: string;
      readonly label: string;
      readonly projectId?: string;
      readonly createdAt: number;
    };
  };
  "agent.key.list": {
    readonly keys: ReadonlyArray<{
      readonly id: string;
      readonly provider: string;
      readonly label: string;
      readonly projectId?: string;
      readonly createdAt: number;
    }>;
  };
  "agent.key.remove": {
    readonly removed: boolean;
  };
  "agent.local.set": {
    readonly preset: "ollama" | "lmstudio" | "custom";
    readonly warnings?: ReadonlyArray<{
      readonly code: string;
      readonly message: string;
      readonly details: {
        readonly [key: string]: unknown;
      };
      readonly fix?: string;
    }>;
  };
  "agent.local.show": {
    readonly configured: boolean;
    readonly preset?: "ollama" | "lmstudio" | "custom";
    readonly baseUrl?: string;
  };
  "agent.local.test": {
    readonly configured: boolean;
    readonly reachable: boolean;
    readonly models?: ReadonlyArray<string>;
    readonly error?: {
      readonly code: string;
      readonly message: string;
      readonly fix?: string;
    };
  };
  "agent.local.remove": {
    readonly removed: boolean;
  };
  "agent.account.confirm": {
    readonly confirmed: boolean;
    readonly expecting?: boolean;
    readonly accountHash?: string;
    readonly previous?: string;
  };
  "analysis.get": {
    readonly artifact: string;
    readonly kind: string;
    readonly fingerprint: string;
    readonly contentBlake3: string;
    readonly bytes: number;
    readonly durationMs: number;
    readonly createdAt: number;
    readonly analyzer: string;
    readonly analyzerVersion: string;
    readonly wordCount: number;
    readonly cursor: number;
    readonly nextCursor: number | null;
    readonly firstWord: number;
    readonly firstSegment: number;
    readonly firstSilence: number;
    readonly transcript: T.Transcript;
  };
  "analysis.marks": {
    readonly artifact: string;
    readonly contentBlake3: string;
    readonly set: "words" | "segments" | "silences" | "fillers";
    readonly fromMs: number;
    readonly toMs: number;
    readonly total: number;
    readonly every: number;
    readonly marks: ReadonlyArray<{
      readonly endMs: number;
      readonly index: number;
      readonly startMs: number;
      readonly text?: string;
    }>;
  };
  "analysis.run": {
    readonly state: "ready" | "making";
    readonly kind: string;
    readonly analyzer: string;
    readonly analyzerVersion: string;
    readonly fingerprint: string;
    readonly language?: string;
    readonly cached: boolean;
    readonly job: string | null;
    readonly models?: ReadonlyArray<{
      readonly id: string;
      readonly bytes: number;
      readonly licence: string;
      readonly attribution?: string;
    }>;
    readonly artifact: string;
    readonly asset: string;
  };
  "analysis.runLibrary": {
    readonly state: "ready" | "making";
    readonly kind: string;
    readonly analyzer: string;
    readonly analyzerVersion: string;
    readonly fingerprint: string;
    readonly language?: string;
    readonly cached: boolean;
    readonly job: string | null;
    readonly models?: ReadonlyArray<{
      readonly id: string;
      readonly bytes: number;
      readonly licence: string;
      readonly attribution?: string;
    }>;
    readonly artifact?: string;
    readonly library: string;
  };
  "analysis.status": {
    readonly ready: ReadonlyArray<{
      readonly artifact: string;
      readonly kind: string;
      readonly fingerprint: string;
      readonly assets: ReadonlyArray<string>;
      readonly served: boolean;
      readonly bytes: number;
      readonly createdAt: number;
      readonly lastUseAt: number;
    }>;
    readonly making: ReadonlyArray<{
      readonly artifact: string;
      readonly kind: string;
      readonly analyzer: string;
      readonly fingerprint: string;
      readonly assets: ReadonlyArray<string>;
      readonly state: "feed" | "queued" | "running" | "paused";
      readonly job: string | null;
      readonly startedAt: number;
    }>;
    readonly cache?: {
      readonly artifacts: number;
      readonly bytes: number;
      readonly capBytes: number;
      readonly pinnedArtifacts: number;
      readonly byKind: {
        readonly [key: string]: number;
      };
    };
  };
  "auth.prove": {
    readonly principal: {
      readonly kind: "anonymous" | "local" | "console" | "device" | "agent" | "mcp" | "plugin";
      readonly id: string;
      readonly scopes: ReadonlyArray<"public" | "server.read" | "project.read" | "project.create" | "project.write" | "project.admin" | "project.ingest" | "project.confirm" | "fonts.fetch" | "branch.protected" | "review.write" | "review.decide" | "jobs.read" | "jobs.submit" | "jobs.control" | "library.read" | "library.scan" | "library.admin" | "diagnostics.read" | "diagnostics.record" | "diagnostics.admin" | "settings.admin" | "auth.admin" | "plugin.read" | "plugin.install" | "plugin.admin" | "plugin.suggest" | "agent.read" | "agent.run" | "agent.approve" | "agent.admin">;
      readonly projects: ReadonlyArray<string>;
      readonly branches: ReadonlyArray<string>;
      readonly human: boolean;
      readonly subjectId?: string;
    };
  };
  "auth.ticket": {
    readonly ticket: string;
    readonly expiresAt: number;
  };
  "auth.whoami": {
    readonly principal: {
      readonly kind: "anonymous" | "local" | "console" | "device" | "agent" | "mcp" | "plugin";
      readonly id: string;
      readonly scopes: ReadonlyArray<"public" | "server.read" | "project.read" | "project.create" | "project.write" | "project.admin" | "project.ingest" | "project.confirm" | "fonts.fetch" | "branch.protected" | "review.write" | "review.decide" | "jobs.read" | "jobs.submit" | "jobs.control" | "library.read" | "library.scan" | "library.admin" | "diagnostics.read" | "diagnostics.record" | "diagnostics.admin" | "settings.admin" | "auth.admin" | "plugin.read" | "plugin.install" | "plugin.admin" | "plugin.suggest" | "agent.read" | "agent.run" | "agent.approve" | "agent.admin">;
      readonly projects: ReadonlyArray<string>;
      readonly branches: ReadonlyArray<string>;
      readonly human: boolean;
      readonly subjectId?: string;
    };
    readonly defaultBranch?: string;
    readonly author?: string;
  };
  "auth.revokeSelf": Record<string, never>;
  "console.challenge": {
    readonly code: string;
    readonly expiresAt: number;
  };
  "auth.audit.list": {
    readonly entries: ReadonlyArray<{
      readonly seq: number;
      readonly recordedAt: number;
      readonly kind: string;
      readonly principalKind: string;
      readonly principalId: string;
      readonly credentialKind?: string | null;
      readonly outcome: "ok" | "denied" | "failed" | "pending" | "unknown";
      readonly code?: string | null;
      readonly remote?: string | null;
      readonly count: number;
      readonly details: {
        readonly [key: string]: unknown;
      };
    }>;
    readonly next?: string | null;
  };
  "auth.audit.purge": {
    readonly removedTotal: number;
  };
  "auth.credential.mint": {
    readonly credential: {
      readonly id: string;
      readonly kind: "agent" | "mcp";
      readonly label: string;
      readonly scopes: ReadonlyArray<"public" | "server.read" | "project.read" | "project.create" | "project.write" | "project.admin" | "project.ingest" | "project.confirm" | "fonts.fetch" | "branch.protected" | "review.write" | "review.decide" | "jobs.read" | "jobs.submit" | "jobs.control" | "library.read" | "library.scan" | "library.admin" | "diagnostics.read" | "diagnostics.record" | "diagnostics.admin" | "settings.admin" | "auth.admin" | "plugin.read" | "plugin.install" | "plugin.admin" | "plugin.suggest" | "agent.read" | "agent.run" | "agent.approve" | "agent.admin">;
      readonly projects: ReadonlyArray<string>;
      readonly branches: ReadonlyArray<string>;
      readonly createdBy: string;
      readonly createdAt: number;
      readonly lastUsedAt?: number | null;
      readonly idleExpiryS: number;
      readonly absoluteExpiryAt?: number | null;
      readonly revokedAt?: number | null;
      readonly status: "live" | "revoked" | "expired";
    };
    readonly file: {
      readonly v: 1;
      readonly kind: "agent" | "mcp";
      readonly id: string;
      readonly key: string;
      readonly env: string;
    };
  };
  "auth.credential.list": {
    readonly credentials: ReadonlyArray<{
      readonly id: string;
      readonly kind: "agent" | "mcp";
      readonly label: string;
      readonly scopes: ReadonlyArray<"public" | "server.read" | "project.read" | "project.create" | "project.write" | "project.admin" | "project.ingest" | "project.confirm" | "fonts.fetch" | "branch.protected" | "review.write" | "review.decide" | "jobs.read" | "jobs.submit" | "jobs.control" | "library.read" | "library.scan" | "library.admin" | "diagnostics.read" | "diagnostics.record" | "diagnostics.admin" | "settings.admin" | "auth.admin" | "plugin.read" | "plugin.install" | "plugin.admin" | "plugin.suggest" | "agent.read" | "agent.run" | "agent.approve" | "agent.admin">;
      readonly projects: ReadonlyArray<string>;
      readonly branches: ReadonlyArray<string>;
      readonly createdBy: string;
      readonly createdAt: number;
      readonly lastUsedAt?: number | null;
      readonly idleExpiryS: number;
      readonly absoluteExpiryAt?: number | null;
      readonly revokedAt?: number | null;
      readonly status: "live" | "revoked" | "expired";
    }>;
  };
  "auth.credential.revoke": {
    readonly revoked: boolean;
  };
  "auth.credential.rotateMaster": {
    readonly ended: number;
  };
  "customise.get": {
    readonly values: ReadonlyArray<{
      readonly key: string;
      readonly valueJson: string;
      readonly layer: "kernel" | "bundled" | "plugin" | "server" | "user" | "folder" | "project" | "local" | "managed";
      readonly profileId?: string;
      readonly plugin?: string;
      readonly locked?: true;
      readonly overrides?: ReadonlyArray<{
        readonly layer: "kernel" | "bundled" | "plugin" | "server" | "user" | "folder" | "project" | "local" | "managed";
        readonly valueJson: string;
      }>;
    }>;
    readonly ignored?: ReadonlyArray<{
      readonly layer: "kernel" | "bundled" | "plugin" | "server" | "user" | "folder" | "project" | "local" | "managed";
      readonly key?: string;
      readonly profileId?: string;
      readonly reason: string;
    }>;
    readonly problems?: ReadonlyArray<{
      readonly layer: "kernel" | "bundled" | "plugin" | "server" | "user" | "folder" | "project" | "local" | "managed";
      readonly reason: string;
      readonly code?: string;
      readonly message: string;
    }>;
  };
  "customise.names": {
    readonly kind: "captionStyle" | "formatTemplate" | "exportPreset" | "editPreset" | "theme" | "layout" | "role" | "prompt" | "skill" | "rubric" | "qaProfile" | "keymap" | "provider" | "profile";
    readonly definitions: ReadonlyArray<{
      readonly id: string;
      readonly title?: string;
      readonly layer?: "kernel" | "bundled" | "plugin" | "server" | "user" | "folder" | "project" | "local" | "managed";
    }>;
    readonly shorts?: ReadonlyArray<{
      readonly name: string;
      readonly id?: string;
      readonly nameStep?: number;
      readonly layer?: "kernel" | "bundled" | "plugin" | "server" | "user" | "folder" | "project" | "local" | "managed";
      readonly profileId?: string;
      readonly candidates?: ReadonlyArray<string>;
    }>;
  };
  "customise.set": {
    readonly layer: "server" | "user" | "local" | "project" | "folder";
    readonly key: string;
    readonly projectId?: string;
    readonly removed?: true;
    readonly customiseHash?: string;
    readonly trustMoved?: boolean;
  };
  "auth.pair.offer": {
    readonly offerId: string;
    readonly link: string;
    readonly browserLink?: string | null;
    readonly qr: string;
    readonly expiresAt: number;
  };
  "auth.pair.approve": {
    readonly device: {
      readonly id: string;
      readonly name: string;
      readonly platform: "macos" | "windows" | "linux" | "ios" | "android" | "web" | "other";
      readonly jkt: string;
      readonly createdAt: number;
      readonly approvedBy: string;
      readonly lastSeenAt?: number | null;
      readonly lastRoute?: ("loopback" | "lan" | "tailscale" | "public" | "connect" | "other") | null;
      readonly revokedAt?: number | null;
    };
  };
  "auth.pair.reject": {
    readonly rejected: true;
  };
  "auth.pair.pending": | {
      readonly kind: "snapshot";
      readonly pending: ReadonlyArray<{
        readonly pendingId: string;
        readonly deviceName: string;
        readonly platform: "macos" | "windows" | "linux" | "ios" | "android" | "web" | "other";
        readonly safetyCode: string;
        readonly redeemedAt: number;
        readonly expiresAt: number;
      }>;
    }
  | {
      readonly kind: "added";
      readonly pairing: {
        readonly pendingId: string;
        readonly deviceName: string;
        readonly platform: "macos" | "windows" | "linux" | "ios" | "android" | "web" | "other";
        readonly safetyCode: string;
        readonly redeemedAt: number;
        readonly expiresAt: number;
      };
    }
  | {
      readonly kind: "ended";
      readonly pendingId: string;
      readonly state: "approved" | "rejected" | "expired";
    };
  "auth.device.list": {
    readonly devices: ReadonlyArray<{
      readonly id: string;
      readonly name: string;
      readonly platform: "macos" | "windows" | "linux" | "ios" | "android" | "web" | "other";
      readonly jkt: string;
      readonly createdAt: number;
      readonly approvedBy: string;
      readonly lastSeenAt?: number | null;
      readonly lastRoute?: ("loopback" | "lan" | "tailscale" | "public" | "connect" | "other") | null;
      readonly revokedAt?: number | null;
    }>;
  };
  "auth.device.rename": {
    readonly device: {
      readonly id: string;
      readonly name: string;
      readonly platform: "macos" | "windows" | "linux" | "ios" | "android" | "web" | "other";
      readonly jkt: string;
      readonly createdAt: number;
      readonly approvedBy: string;
      readonly lastSeenAt?: number | null;
      readonly lastRoute?: ("loopback" | "lan" | "tailscale" | "public" | "connect" | "other") | null;
      readonly revokedAt?: number | null;
    };
  };
  "auth.device.revoke": {
    readonly revoked: boolean;
  };
  "auth.devices.watch": | {
      readonly kind: "snapshot";
      readonly devices: ReadonlyArray<{
        readonly id: string;
        readonly name: string;
        readonly platform: "macos" | "windows" | "linux" | "ios" | "android" | "web" | "other";
        readonly jkt: string;
        readonly createdAt: number;
        readonly approvedBy: string;
        readonly lastSeenAt?: number | null;
        readonly lastRoute?: ("loopback" | "lan" | "tailscale" | "public" | "connect" | "other") | null;
        readonly revokedAt?: number | null;
      }>;
    }
  | {
      readonly kind: "added";
      readonly device: {
        readonly id: string;
        readonly name: string;
        readonly platform: "macos" | "windows" | "linux" | "ios" | "android" | "web" | "other";
        readonly jkt: string;
        readonly createdAt: number;
        readonly approvedBy: string;
        readonly lastSeenAt?: number | null;
        readonly lastRoute?: ("loopback" | "lan" | "tailscale" | "public" | "connect" | "other") | null;
        readonly revokedAt?: number | null;
      };
    }
  | {
      readonly kind: "renamed";
      readonly device: {
        readonly id: string;
        readonly name: string;
        readonly platform: "macos" | "windows" | "linux" | "ios" | "android" | "web" | "other";
        readonly jkt: string;
        readonly createdAt: number;
        readonly approvedBy: string;
        readonly lastSeenAt?: number | null;
        readonly lastRoute?: ("loopback" | "lan" | "tailscale" | "public" | "connect" | "other") | null;
        readonly revokedAt?: number | null;
      };
    }
  | {
      readonly kind: "revoked";
      readonly id: string;
    }
  | {
      readonly kind: "seen";
      readonly id: string;
      readonly seenAt: number;
      readonly route: "loopback" | "lan" | "tailscale" | "public" | "connect" | "other";
    };
  "env.describe": {
    readonly envId: string;
    readonly name: string;
    readonly spki: string;
    readonly serverIds: ReadonlyArray<string>;
    readonly protocol: {
      readonly min: number;
      readonly max: number;
    };
    readonly routes: ReadonlyArray<{
      readonly kind: "loopback" | "lan" | "tailscale" | "public" | "connect" | "other";
      readonly url: string;
      readonly pin: "identity" | "webpki";
    }>;
    readonly capabilities: ReadonlyArray<string>;
    readonly state: "ok" | "moved";
  };
  "env.name": {
    readonly envId: string;
    readonly name: string;
    readonly spki: string;
    readonly serverIds: ReadonlyArray<string>;
    readonly protocol: {
      readonly min: number;
      readonly max: number;
    };
    readonly routes: ReadonlyArray<{
      readonly kind: "loopback" | "lan" | "tailscale" | "public" | "connect" | "other";
      readonly url: string;
      readonly pin: "identity" | "webpki";
    }>;
    readonly capabilities: ReadonlyArray<string>;
    readonly state: "ok" | "moved";
  };
  "env.adopt": {
    readonly envId: string;
    readonly name: string;
    readonly spki: string;
    readonly serverIds: ReadonlyArray<string>;
    readonly protocol: {
      readonly min: number;
      readonly max: number;
    };
    readonly routes: ReadonlyArray<{
      readonly kind: "loopback" | "lan" | "tailscale" | "public" | "connect" | "other";
      readonly url: string;
      readonly pin: "identity" | "webpki";
    }>;
    readonly capabilities: ReadonlyArray<string>;
    readonly state: "ok" | "moved";
  };
  "env.reset": {
    readonly envId: string;
    readonly devicesTotal: number;
    readonly credentialsTotal: number;
  };
  "env.rotateIdentity": {
    readonly spki: string;
    readonly revokedTotal: number;
  };
  "settings.write": {
    readonly path: "server.remote" | "server.projectRoots" | "server.origins" | "server.loopback" | "server.ingest";
  };
  "diagnostics.status": {
    readonly blobBytes: number;
    readonly blobs: number;
    readonly byKind: {
      readonly [key: string]: number;
    };
    readonly byProject: {
      readonly [key: string]: "default" | "never" | "unknown";
    };
    readonly bytes: number;
    readonly code?: string;
    readonly consent: {
      readonly basis: "default" | "env" | "user";
      readonly diagnostics: "on" | "off";
      readonly doNotTrack: boolean;
      readonly envPurposes: ReadonlyArray<"diagnostics" | "training">;
      readonly rev: number;
      readonly training: "on" | "off" | "undecided";
    };
    readonly droppedTotal: number;
    readonly filesTotal: number;
    readonly newestAt?: number;
    readonly oldestAt?: number;
    readonly skippedUnknownProject?: number;
    readonly state: "off" | "on" | "suspended";
  };
  "diagnostics.export": unknown;
  "diagnostics.purge": {
    readonly blobs: number;
    readonly filesTotal: number;
    readonly removedTotal: number;
    readonly stores: {
      readonly agentTraces: {
        readonly blobs: number;
        readonly filesTotal: number;
        readonly removedTotal: number;
      };
      readonly journal: {
        readonly blobs: number;
        readonly filesTotal: number;
        readonly removedTotal: number;
      };
    };
  };
  "diagnostics.project": {
    readonly projectId: string;
    readonly collect: "default" | "never";
  };
  "diagnostics.consent": {
    readonly basis: "default" | "env" | "user";
    readonly diagnostics: "on" | "off";
    readonly doNotTrack: boolean;
    readonly envPurposes: ReadonlyArray<"diagnostics" | "training">;
    readonly rev: number;
    readonly training: "on" | "off" | "undecided";
  };
  "diagnostics.record": {
    readonly recorded: boolean;
  };
  "branch.create": {
    readonly branchInfo: {
      readonly author: string;
      readonly display: string;
      readonly forkSeq: number;
      readonly head: number;
      readonly id: string;
      readonly name: string;
      readonly parent?: string | null;
      readonly state: "active" | "archived" | "merged";
    };
    readonly dryRun: boolean;
    readonly record: T.CommittedTx;
  };
  "branch.list": {
    readonly branches: ReadonlyArray<{
      readonly author: string;
      readonly display: string;
      readonly forkSeq: number;
      readonly head: number;
      readonly id: string;
      readonly name: string;
      readonly parent?: string | null;
      readonly state: "active" | "archived" | "merged";
    }>;
  };
  "branch.set": T.CommittedTx;
  "history.undo": {
    readonly committed: ReadonlyArray<T.CommittedTx>;
    readonly dryRun: boolean;
    readonly noOp?: string;
    readonly origins?: ReadonlyArray<string>;
    readonly placements?: ReadonlyArray<{
      readonly causes?: ReadonlyArray<{
        readonly author?: string;
        readonly change: "moved" | "removed";
        readonly neighbour: string;
        readonly txId: string;
      }>;
      readonly item: string;
      readonly landed?: {
        readonly after?: string;
        readonly at: string;
        readonly before?: string;
        readonly frame?: number;
        readonly track: string;
      };
      readonly opIndex: number;
      readonly outcome: "clean" | "relocated" | "conflict";
      readonly txId: string;
    }>;
    readonly undone: ReadonlyArray<string>;
  };
  "history.redo": {
    readonly committed: ReadonlyArray<T.CommittedTx>;
    readonly dryRun: boolean;
    readonly noOp?: string;
    readonly origins?: ReadonlyArray<string>;
    readonly placements?: ReadonlyArray<{
      readonly causes?: ReadonlyArray<{
        readonly author?: string;
        readonly change: "moved" | "removed";
        readonly neighbour: string;
        readonly txId: string;
      }>;
      readonly item: string;
      readonly landed?: {
        readonly after?: string;
        readonly at: string;
        readonly before?: string;
        readonly frame?: number;
        readonly track: string;
      };
      readonly opIndex: number;
      readonly outcome: "clean" | "relocated" | "conflict";
      readonly txId: string;
    }>;
    readonly undone: ReadonlyArray<string>;
  };
  "history.checkpoint": T.CommittedTx;
  "history.merge": {
    readonly committed: ReadonlyArray<T.CommittedTx>;
    readonly dryRun: boolean;
    readonly excluded: ReadonlyArray<{
      readonly againstTx?: string | null;
      readonly details?: {
        readonly [key: string]: unknown;
      };
      readonly fix: string;
      readonly opIndex: number;
      readonly reason: string;
      readonly txId: string;
    }>;
    readonly mergeId: string;
    readonly merged: ReadonlyArray<string>;
    readonly notIncluded?: ReadonlyArray<string>;
    readonly origins?: ReadonlyArray<string>;
    readonly placements?: ReadonlyArray<{
      readonly causes?: ReadonlyArray<{
        readonly author?: string;
        readonly change: "moved" | "removed";
        readonly neighbour: string;
        readonly txId: string;
      }>;
      readonly item: string;
      readonly landed?: {
        readonly after?: string;
        readonly at: string;
        readonly before?: string;
        readonly frame?: number;
        readonly track: string;
      };
      readonly opIndex: number;
      readonly outcome: "clean" | "relocated" | "conflict";
      readonly txId: string;
    }>;
    readonly present?: ReadonlyArray<string>;
    readonly skipped: ReadonlyArray<{
      readonly againstTx?: string | null;
      readonly details?: {
        readonly [key: string]: unknown;
      };
      readonly fix: string;
      readonly opIndex: number;
      readonly reason: string;
      readonly txId: string;
    }>;
    readonly sourceState: "active" | "archived" | "merged";
  };
  "history.cherryPick": {
    readonly committed: ReadonlyArray<T.CommittedTx>;
    readonly dryRun: boolean;
    readonly noOp?: string;
    readonly origins?: ReadonlyArray<string>;
    readonly placements?: ReadonlyArray<{
      readonly causes?: ReadonlyArray<{
        readonly author?: string;
        readonly change: "moved" | "removed";
        readonly neighbour: string;
        readonly txId: string;
      }>;
      readonly item: string;
      readonly landed?: {
        readonly after?: string;
        readonly at: string;
        readonly before?: string;
        readonly frame?: number;
        readonly track: string;
      };
      readonly opIndex: number;
      readonly outcome: "clean" | "relocated" | "conflict";
      readonly txId: string;
    }>;
    readonly undone: ReadonlyArray<string>;
  };
  "history.revert": {
    readonly committed: ReadonlyArray<T.CommittedTx>;
    readonly dryRun: boolean;
    readonly noOp?: string;
    readonly origins?: ReadonlyArray<string>;
    readonly placements?: ReadonlyArray<{
      readonly causes?: ReadonlyArray<{
        readonly author?: string;
        readonly change: "moved" | "removed";
        readonly neighbour: string;
        readonly txId: string;
      }>;
      readonly item: string;
      readonly landed?: {
        readonly after?: string;
        readonly at: string;
        readonly before?: string;
        readonly frame?: number;
        readonly track: string;
      };
      readonly opIndex: number;
      readonly outcome: "clean" | "relocated" | "conflict";
      readonly txId: string;
    }>;
    readonly undone: ReadonlyArray<string>;
  };
  "history.log": {
    readonly generation: {
      readonly incarnation: string;
      readonly n: number;
    };
    readonly head: number;
    readonly records: ReadonlyArray<T.CommittedTx>;
  };
  "branch.seen": {
    readonly kept: boolean;
    readonly fromRev: number;
    readonly through: number;
    readonly generation: {
      readonly incarnation: string;
      readonly n: number;
    };
    readonly others: ReadonlyArray<{
      readonly rev: number;
      readonly author: string;
      readonly txId: string;
      readonly ids: ReadonlyArray<string>;
      readonly idsTotal: number;
    }>;
    readonly moreTotal: number;
    readonly receipt: string;
  };
  "branch.seen.ack": {
    readonly moved: boolean;
    readonly rev?: number | null;
  };
  "ingest.begin": | {
      readonly kind: "session";
      readonly session: string;
      readonly offset: number;
      readonly chunkBytes: number;
      readonly token: string;
      readonly expiresAt: number;
      readonly sessionExpiresAt: number;
      readonly syncNotice?: | {
          readonly kind: "syncUpload";
          readonly provider: string;
          readonly bytes: number;
        }
      | null;
    }
  | {
      readonly kind: "existing";
      readonly placed: {
        readonly location: {
          readonly path: string;
          readonly root: | {
              readonly kind: "project";
            }
          | {
              readonly id: string;
              readonly kind: "library";
            }
          | {
              readonly id: string;
              readonly kind: "folder";
            }
          | {
              readonly kind: "legacy";
            };
        };
        readonly path: string;
        readonly fingerprint: string;
        readonly contentHash: string;
      };
    };
  "ingest.resume": {
    readonly session: string;
    readonly offset: number;
    readonly chunkBytes: number;
    readonly token: string;
    readonly expiresAt: number;
    readonly sessionExpiresAt: number;
  };
  "ingest.status": {
    readonly state: "open" | "placing" | "done" | "failed";
    readonly offset: number;
    readonly bytes: number;
    readonly result?: | {
        readonly location: {
          readonly path: string;
          readonly root: | {
              readonly kind: "project";
            }
          | {
              readonly id: string;
              readonly kind: "library";
            }
          | {
              readonly id: string;
              readonly kind: "folder";
            }
          | {
              readonly kind: "legacy";
            };
        };
        readonly path: string;
        readonly fingerprint: string;
        readonly contentHash: string;
        readonly bytes: number;
        readonly displayName: string;
      }
    | null;
    readonly error?: | {
        readonly code: string;
        readonly message: string;
      }
    | null;
  };
  "ingest.list": {
    readonly sessions: ReadonlyArray<{
      readonly session: string;
      readonly projectId: string;
      readonly name: string;
      readonly state: "open" | "placing" | "done" | "failed";
      readonly offset: number;
      readonly bytes: number;
      readonly contentHash: string;
      readonly createdAt: number;
      readonly expiresAt: number;
      readonly sessionExpiresAt: number;
    }>;
  };
  "ingest.cancel": {
    readonly session: string;
    readonly cancelled: boolean;
  };
  "jobs.submit": {
    readonly id: string;
    readonly kind: string;
    readonly kindVersion: number;
    readonly family: string;
    readonly params: {
      readonly [key: string]: unknown;
    };
    readonly owner: {
      readonly kind: string;
      readonly id: string;
    };
    readonly via?: {
      readonly plugin: string;
    };
    readonly rights?: {
      readonly principal: {
        readonly kind: string;
        readonly id: string;
      };
      readonly class: string;
      readonly scopes: ReadonlyArray<string>;
      readonly projects: ReadonlyArray<string>;
      readonly branchReach?: {
        readonly rootBranch: string;
        readonly subtree: boolean;
      };
      readonly libraries: ReadonlyArray<string>;
      readonly grants: ReadonlyArray<T.Permission>;
      readonly rightsHash: string;
      readonly policyGeneration: number;
    };
    readonly projectId?: string;
    readonly libraryId?: string;
    readonly parent?: string;
    readonly priority: "interactive" | "normal" | "background";
    readonly state: "queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled" | "interrupted";
    readonly attempts: number;
    readonly maxAttempts: number;
    readonly idemKey?: string;
    readonly dedupeKey?: string;
    readonly progress?: {
      readonly done: number;
      readonly total?: number;
      readonly unit: "bytes" | "items" | "frames" | "seconds";
      readonly phase?: string;
      readonly updatedAt: number;
    };
    readonly result?: {
      readonly [key: string]: unknown;
    };
    readonly error?: {
      readonly code: string;
      readonly message: string;
      readonly details: {
        readonly [key: string]: unknown;
      };
      readonly fix?: string;
      readonly class?: string;
    };
    readonly itemErrors?: ReadonlyArray<{
      readonly item: string;
      readonly error: {
        readonly code: string;
        readonly message: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly class?: string;
      };
    }>;
    readonly warm: boolean;
    readonly createdAt: number;
    readonly startedAt?: number;
    readonly finishedAt?: number;
    readonly nextRunAt?: number;
  };
  "jobs.get": {
    readonly id: string;
    readonly kind: string;
    readonly kindVersion: number;
    readonly family: string;
    readonly params: {
      readonly [key: string]: unknown;
    };
    readonly owner: {
      readonly kind: string;
      readonly id: string;
    };
    readonly via?: {
      readonly plugin: string;
    };
    readonly rights?: {
      readonly principal: {
        readonly kind: string;
        readonly id: string;
      };
      readonly class: string;
      readonly scopes: ReadonlyArray<string>;
      readonly projects: ReadonlyArray<string>;
      readonly branchReach?: {
        readonly rootBranch: string;
        readonly subtree: boolean;
      };
      readonly libraries: ReadonlyArray<string>;
      readonly grants: ReadonlyArray<T.Permission>;
      readonly rightsHash: string;
      readonly policyGeneration: number;
    };
    readonly projectId?: string;
    readonly libraryId?: string;
    readonly parent?: string;
    readonly priority: "interactive" | "normal" | "background";
    readonly state: "queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled" | "interrupted";
    readonly attempts: number;
    readonly maxAttempts: number;
    readonly idemKey?: string;
    readonly dedupeKey?: string;
    readonly progress?: {
      readonly done: number;
      readonly total?: number;
      readonly unit: "bytes" | "items" | "frames" | "seconds";
      readonly phase?: string;
      readonly updatedAt: number;
    };
    readonly result?: {
      readonly [key: string]: unknown;
    };
    readonly error?: {
      readonly code: string;
      readonly message: string;
      readonly details: {
        readonly [key: string]: unknown;
      };
      readonly fix?: string;
      readonly class?: string;
    };
    readonly itemErrors?: ReadonlyArray<{
      readonly item: string;
      readonly error: {
        readonly code: string;
        readonly message: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly class?: string;
      };
    }>;
    readonly warm: boolean;
    readonly createdAt: number;
    readonly startedAt?: number;
    readonly finishedAt?: number;
    readonly nextRunAt?: number;
  };
  "jobs.list": {
    readonly jobs: ReadonlyArray<{
      readonly id: string;
      readonly kind: string;
      readonly kindVersion: number;
      readonly family: string;
      readonly params: {
        readonly [key: string]: unknown;
      };
      readonly owner: {
        readonly kind: string;
        readonly id: string;
      };
      readonly via?: {
        readonly plugin: string;
      };
      readonly rights?: {
        readonly principal: {
          readonly kind: string;
          readonly id: string;
        };
        readonly class: string;
        readonly scopes: ReadonlyArray<string>;
        readonly projects: ReadonlyArray<string>;
        readonly branchReach?: {
          readonly rootBranch: string;
          readonly subtree: boolean;
        };
        readonly libraries: ReadonlyArray<string>;
        readonly grants: ReadonlyArray<T.Permission>;
        readonly rightsHash: string;
        readonly policyGeneration: number;
      };
      readonly projectId?: string;
      readonly libraryId?: string;
      readonly parent?: string;
      readonly priority: "interactive" | "normal" | "background";
      readonly state: "queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled" | "interrupted";
      readonly attempts: number;
      readonly maxAttempts: number;
      readonly idemKey?: string;
      readonly dedupeKey?: string;
      readonly progress?: {
        readonly done: number;
        readonly total?: number;
        readonly unit: "bytes" | "items" | "frames" | "seconds";
        readonly phase?: string;
        readonly updatedAt: number;
      };
      readonly result?: {
        readonly [key: string]: unknown;
      };
      readonly error?: {
        readonly code: string;
        readonly message: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly class?: string;
      };
      readonly itemErrors?: ReadonlyArray<{
        readonly item: string;
        readonly error: {
          readonly code: string;
          readonly message: string;
          readonly details: {
            readonly [key: string]: unknown;
          };
          readonly fix?: string;
          readonly class?: string;
        };
      }>;
      readonly warm: boolean;
      readonly createdAt: number;
      readonly startedAt?: number;
      readonly finishedAt?: number;
      readonly nextRunAt?: number;
    }>;
    readonly next?: string | null;
  };
  "jobs.wait": {
    readonly jobs: ReadonlyArray<{
      readonly id: string;
      readonly kind: string;
      readonly kindVersion: number;
      readonly family: string;
      readonly params: {
        readonly [key: string]: unknown;
      };
      readonly owner: {
        readonly kind: string;
        readonly id: string;
      };
      readonly via?: {
        readonly plugin: string;
      };
      readonly rights?: {
        readonly principal: {
          readonly kind: string;
          readonly id: string;
        };
        readonly class: string;
        readonly scopes: ReadonlyArray<string>;
        readonly projects: ReadonlyArray<string>;
        readonly branchReach?: {
          readonly rootBranch: string;
          readonly subtree: boolean;
        };
        readonly libraries: ReadonlyArray<string>;
        readonly grants: ReadonlyArray<T.Permission>;
        readonly rightsHash: string;
        readonly policyGeneration: number;
      };
      readonly projectId?: string;
      readonly libraryId?: string;
      readonly parent?: string;
      readonly priority: "interactive" | "normal" | "background";
      readonly state: "queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled" | "interrupted";
      readonly attempts: number;
      readonly maxAttempts: number;
      readonly idemKey?: string;
      readonly dedupeKey?: string;
      readonly progress?: {
        readonly done: number;
        readonly total?: number;
        readonly unit: "bytes" | "items" | "frames" | "seconds";
        readonly phase?: string;
        readonly updatedAt: number;
      };
      readonly result?: {
        readonly [key: string]: unknown;
      };
      readonly error?: {
        readonly code: string;
        readonly message: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly class?: string;
      };
      readonly itemErrors?: ReadonlyArray<{
        readonly item: string;
        readonly error: {
          readonly code: string;
          readonly message: string;
          readonly details: {
            readonly [key: string]: unknown;
          };
          readonly fix?: string;
          readonly class?: string;
        };
      }>;
      readonly warm: boolean;
      readonly createdAt: number;
      readonly startedAt?: number;
      readonly finishedAt?: number;
      readonly nextRunAt?: number;
    }>;
  };
  "jobs.watch": | {
      readonly type: "state" | "progress";
      readonly jobView: {
        readonly id: string;
        readonly kind: string;
        readonly kindVersion: number;
        readonly family: string;
        readonly params: {
          readonly [key: string]: unknown;
        };
        readonly owner: {
          readonly kind: string;
          readonly id: string;
        };
        readonly via?: {
          readonly plugin: string;
        };
        readonly rights?: {
          readonly principal: {
            readonly kind: string;
            readonly id: string;
          };
          readonly class: string;
          readonly scopes: ReadonlyArray<string>;
          readonly projects: ReadonlyArray<string>;
          readonly branchReach?: {
            readonly rootBranch: string;
            readonly subtree: boolean;
          };
          readonly libraries: ReadonlyArray<string>;
          readonly grants: ReadonlyArray<T.Permission>;
          readonly rightsHash: string;
          readonly policyGeneration: number;
        };
        readonly projectId?: string;
        readonly libraryId?: string;
        readonly parent?: string;
        readonly priority: "interactive" | "normal" | "background";
        readonly state: "queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled" | "interrupted";
        readonly attempts: number;
        readonly maxAttempts: number;
        readonly idemKey?: string;
        readonly dedupeKey?: string;
        readonly progress?: {
          readonly done: number;
          readonly total?: number;
          readonly unit: "bytes" | "items" | "frames" | "seconds";
          readonly phase?: string;
          readonly updatedAt: number;
        };
        readonly result?: {
          readonly [key: string]: unknown;
        };
        readonly error?: {
          readonly code: string;
          readonly message: string;
          readonly details: {
            readonly [key: string]: unknown;
          };
          readonly fix?: string;
          readonly class?: string;
        };
        readonly itemErrors?: ReadonlyArray<{
          readonly item: string;
          readonly error: {
            readonly code: string;
            readonly message: string;
            readonly details: {
              readonly [key: string]: unknown;
            };
            readonly fix?: string;
            readonly class?: string;
          };
        }>;
        readonly warm: boolean;
        readonly createdAt: number;
        readonly startedAt?: number;
        readonly finishedAt?: number;
        readonly nextRunAt?: number;
      };
    }
  | {
      readonly type: "item";
      readonly jobView: {
        readonly id: string;
        readonly kind: string;
        readonly kindVersion: number;
        readonly family: string;
        readonly params: {
          readonly [key: string]: unknown;
        };
        readonly owner: {
          readonly kind: string;
          readonly id: string;
        };
        readonly via?: {
          readonly plugin: string;
        };
        readonly rights?: {
          readonly principal: {
            readonly kind: string;
            readonly id: string;
          };
          readonly class: string;
          readonly scopes: ReadonlyArray<string>;
          readonly projects: ReadonlyArray<string>;
          readonly branchReach?: {
            readonly rootBranch: string;
            readonly subtree: boolean;
          };
          readonly libraries: ReadonlyArray<string>;
          readonly grants: ReadonlyArray<T.Permission>;
          readonly rightsHash: string;
          readonly policyGeneration: number;
        };
        readonly projectId?: string;
        readonly libraryId?: string;
        readonly parent?: string;
        readonly priority: "interactive" | "normal" | "background";
        readonly state: "queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled" | "interrupted";
        readonly attempts: number;
        readonly maxAttempts: number;
        readonly idemKey?: string;
        readonly dedupeKey?: string;
        readonly progress?: {
          readonly done: number;
          readonly total?: number;
          readonly unit: "bytes" | "items" | "frames" | "seconds";
          readonly phase?: string;
          readonly updatedAt: number;
        };
        readonly result?: {
          readonly [key: string]: unknown;
        };
        readonly error?: {
          readonly code: string;
          readonly message: string;
          readonly details: {
            readonly [key: string]: unknown;
          };
          readonly fix?: string;
          readonly class?: string;
        };
        readonly itemErrors?: ReadonlyArray<{
          readonly item: string;
          readonly error: {
            readonly code: string;
            readonly message: string;
            readonly details: {
              readonly [key: string]: unknown;
            };
            readonly fix?: string;
            readonly class?: string;
          };
        }>;
        readonly warm: boolean;
        readonly createdAt: number;
        readonly startedAt?: number;
        readonly finishedAt?: number;
        readonly nextRunAt?: number;
      };
      readonly item: string;
      readonly error?: | {
          readonly code: string;
        }
      | null;
    };
  "jobs.cancel": {
    readonly id: string;
    readonly kind: string;
    readonly kindVersion: number;
    readonly family: string;
    readonly params: {
      readonly [key: string]: unknown;
    };
    readonly owner: {
      readonly kind: string;
      readonly id: string;
    };
    readonly via?: {
      readonly plugin: string;
    };
    readonly rights?: {
      readonly principal: {
        readonly kind: string;
        readonly id: string;
      };
      readonly class: string;
      readonly scopes: ReadonlyArray<string>;
      readonly projects: ReadonlyArray<string>;
      readonly branchReach?: {
        readonly rootBranch: string;
        readonly subtree: boolean;
      };
      readonly libraries: ReadonlyArray<string>;
      readonly grants: ReadonlyArray<T.Permission>;
      readonly rightsHash: string;
      readonly policyGeneration: number;
    };
    readonly projectId?: string;
    readonly libraryId?: string;
    readonly parent?: string;
    readonly priority: "interactive" | "normal" | "background";
    readonly state: "queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled" | "interrupted";
    readonly attempts: number;
    readonly maxAttempts: number;
    readonly idemKey?: string;
    readonly dedupeKey?: string;
    readonly progress?: {
      readonly done: number;
      readonly total?: number;
      readonly unit: "bytes" | "items" | "frames" | "seconds";
      readonly phase?: string;
      readonly updatedAt: number;
    };
    readonly result?: {
      readonly [key: string]: unknown;
    };
    readonly error?: {
      readonly code: string;
      readonly message: string;
      readonly details: {
        readonly [key: string]: unknown;
      };
      readonly fix?: string;
      readonly class?: string;
    };
    readonly itemErrors?: ReadonlyArray<{
      readonly item: string;
      readonly error: {
        readonly code: string;
        readonly message: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly class?: string;
      };
    }>;
    readonly warm: boolean;
    readonly createdAt: number;
    readonly startedAt?: number;
    readonly finishedAt?: number;
    readonly nextRunAt?: number;
  };
  "jobs.pause": {
    readonly jobs: ReadonlyArray<{
      readonly id: string;
      readonly kind: string;
      readonly kindVersion: number;
      readonly family: string;
      readonly params: {
        readonly [key: string]: unknown;
      };
      readonly owner: {
        readonly kind: string;
        readonly id: string;
      };
      readonly via?: {
        readonly plugin: string;
      };
      readonly rights?: {
        readonly principal: {
          readonly kind: string;
          readonly id: string;
        };
        readonly class: string;
        readonly scopes: ReadonlyArray<string>;
        readonly projects: ReadonlyArray<string>;
        readonly branchReach?: {
          readonly rootBranch: string;
          readonly subtree: boolean;
        };
        readonly libraries: ReadonlyArray<string>;
        readonly grants: ReadonlyArray<T.Permission>;
        readonly rightsHash: string;
        readonly policyGeneration: number;
      };
      readonly projectId?: string;
      readonly libraryId?: string;
      readonly parent?: string;
      readonly priority: "interactive" | "normal" | "background";
      readonly state: "queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled" | "interrupted";
      readonly attempts: number;
      readonly maxAttempts: number;
      readonly idemKey?: string;
      readonly dedupeKey?: string;
      readonly progress?: {
        readonly done: number;
        readonly total?: number;
        readonly unit: "bytes" | "items" | "frames" | "seconds";
        readonly phase?: string;
        readonly updatedAt: number;
      };
      readonly result?: {
        readonly [key: string]: unknown;
      };
      readonly error?: {
        readonly code: string;
        readonly message: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly class?: string;
      };
      readonly itemErrors?: ReadonlyArray<{
        readonly item: string;
        readonly error: {
          readonly code: string;
          readonly message: string;
          readonly details: {
            readonly [key: string]: unknown;
          };
          readonly fix?: string;
          readonly class?: string;
        };
      }>;
      readonly warm: boolean;
      readonly createdAt: number;
      readonly startedAt?: number;
      readonly finishedAt?: number;
      readonly nextRunAt?: number;
    }>;
    readonly dispatch: "paused" | "running";
  };
  "jobs.resume": {
    readonly jobs: ReadonlyArray<{
      readonly id: string;
      readonly kind: string;
      readonly kindVersion: number;
      readonly family: string;
      readonly params: {
        readonly [key: string]: unknown;
      };
      readonly owner: {
        readonly kind: string;
        readonly id: string;
      };
      readonly via?: {
        readonly plugin: string;
      };
      readonly rights?: {
        readonly principal: {
          readonly kind: string;
          readonly id: string;
        };
        readonly class: string;
        readonly scopes: ReadonlyArray<string>;
        readonly projects: ReadonlyArray<string>;
        readonly branchReach?: {
          readonly rootBranch: string;
          readonly subtree: boolean;
        };
        readonly libraries: ReadonlyArray<string>;
        readonly grants: ReadonlyArray<T.Permission>;
        readonly rightsHash: string;
        readonly policyGeneration: number;
      };
      readonly projectId?: string;
      readonly libraryId?: string;
      readonly parent?: string;
      readonly priority: "interactive" | "normal" | "background";
      readonly state: "queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled" | "interrupted";
      readonly attempts: number;
      readonly maxAttempts: number;
      readonly idemKey?: string;
      readonly dedupeKey?: string;
      readonly progress?: {
        readonly done: number;
        readonly total?: number;
        readonly unit: "bytes" | "items" | "frames" | "seconds";
        readonly phase?: string;
        readonly updatedAt: number;
      };
      readonly result?: {
        readonly [key: string]: unknown;
      };
      readonly error?: {
        readonly code: string;
        readonly message: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly class?: string;
      };
      readonly itemErrors?: ReadonlyArray<{
        readonly item: string;
        readonly error: {
          readonly code: string;
          readonly message: string;
          readonly details: {
            readonly [key: string]: unknown;
          };
          readonly fix?: string;
          readonly class?: string;
        };
      }>;
      readonly warm: boolean;
      readonly createdAt: number;
      readonly startedAt?: number;
      readonly finishedAt?: number;
      readonly nextRunAt?: number;
    }>;
    readonly dispatch: "paused" | "running";
  };
  "jobs.workers": unknown;
  "library.add": {
    readonly libraryView: {
      readonly id: string;
      readonly name: string;
      readonly rootPath: string;
      readonly aliases: ReadonlyArray<string>;
      readonly storage: "local" | "network" | "sync";
      readonly provider?: string;
      readonly state: "online" | "offline" | "scanning" | "paused";
      readonly offlineReason?: string;
      readonly include?: ReadonlyArray<string>;
      readonly exclude: ReadonlyArray<string>;
      readonly kinds: ReadonlyArray<string>;
      readonly scan: {
        readonly poll: | {
            readonly kind: "demand";
          }
        | {
            readonly kind: "interval";
            readonly seconds: number;
          };
        readonly fullScan: "daily" | "weekly" | "manual";
      };
      readonly hydrate: boolean;
      readonly bandwidthMiBs?: number;
      readonly stages: ReadonlyArray<string>;
      readonly counts: {
        readonly [key: string]: number;
      };
      readonly lastScan?: {
        readonly endedAt: number;
        readonly mode: "full" | "dirs" | "poll";
        readonly outcome: string;
        readonly code?: string;
      };
      readonly lastPollAt?: number;
      readonly warnings: ReadonlyArray<{
        readonly code: string;
        readonly message: string;
        readonly details?: {
          readonly dir?: string;
          readonly count?: number;
          readonly stage?: string;
          readonly reason?: string;
        };
      }>;
      readonly createdAt: number;
    };
    readonly jobView?: {
      readonly id: string;
      readonly kind: string;
      readonly kindVersion: number;
      readonly family: string;
      readonly params: {
        readonly [key: string]: unknown;
      };
      readonly owner: {
        readonly kind: string;
        readonly id: string;
      };
      readonly via?: {
        readonly plugin: string;
      };
      readonly rights?: {
        readonly principal: {
          readonly kind: string;
          readonly id: string;
        };
        readonly class: string;
        readonly scopes: ReadonlyArray<string>;
        readonly projects: ReadonlyArray<string>;
        readonly branchReach?: {
          readonly rootBranch: string;
          readonly subtree: boolean;
        };
        readonly libraries: ReadonlyArray<string>;
        readonly grants: ReadonlyArray<T.Permission>;
        readonly rightsHash: string;
        readonly policyGeneration: number;
      };
      readonly projectId?: string;
      readonly libraryId?: string;
      readonly parent?: string;
      readonly priority: "interactive" | "normal" | "background";
      readonly state: "queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled" | "interrupted";
      readonly attempts: number;
      readonly maxAttempts: number;
      readonly idemKey?: string;
      readonly dedupeKey?: string;
      readonly progress?: {
        readonly done: number;
        readonly total?: number;
        readonly unit: "bytes" | "items" | "frames" | "seconds";
        readonly phase?: string;
        readonly updatedAt: number;
      };
      readonly result?: {
        readonly [key: string]: unknown;
      };
      readonly error?: {
        readonly code: string;
        readonly message: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly class?: string;
      };
      readonly itemErrors?: ReadonlyArray<{
        readonly item: string;
        readonly error: {
          readonly code: string;
          readonly message: string;
          readonly details: {
            readonly [key: string]: unknown;
          };
          readonly fix?: string;
          readonly class?: string;
        };
      }>;
      readonly warm: boolean;
      readonly createdAt: number;
      readonly startedAt?: number;
      readonly finishedAt?: number;
      readonly nextRunAt?: number;
    };
  };
  "library.remove": Record<string, never>;
  "library.set": {
    readonly libraryView: {
      readonly id: string;
      readonly name: string;
      readonly rootPath: string;
      readonly aliases: ReadonlyArray<string>;
      readonly storage: "local" | "network" | "sync";
      readonly provider?: string;
      readonly state: "online" | "offline" | "scanning" | "paused";
      readonly offlineReason?: string;
      readonly include?: ReadonlyArray<string>;
      readonly exclude: ReadonlyArray<string>;
      readonly kinds: ReadonlyArray<string>;
      readonly scan: {
        readonly poll: | {
            readonly kind: "demand";
          }
        | {
            readonly kind: "interval";
            readonly seconds: number;
          };
        readonly fullScan: "daily" | "weekly" | "manual";
      };
      readonly hydrate: boolean;
      readonly bandwidthMiBs?: number;
      readonly stages: ReadonlyArray<string>;
      readonly counts: {
        readonly [key: string]: number;
      };
      readonly lastScan?: {
        readonly endedAt: number;
        readonly mode: "full" | "dirs" | "poll";
        readonly outcome: string;
        readonly code?: string;
      };
      readonly lastPollAt?: number;
      readonly warnings: ReadonlyArray<{
        readonly code: string;
        readonly message: string;
        readonly details?: {
          readonly dir?: string;
          readonly count?: number;
          readonly stage?: string;
          readonly reason?: string;
        };
      }>;
      readonly createdAt: number;
    };
    readonly unmounted?: number | null;
  };
  "library.list": {
    readonly libraries: ReadonlyArray<{
      readonly id: string;
      readonly name: string;
      readonly rootPath: string;
      readonly aliases: ReadonlyArray<string>;
      readonly storage: "local" | "network" | "sync";
      readonly provider?: string;
      readonly state: "online" | "offline" | "scanning" | "paused";
      readonly offlineReason?: string;
      readonly include?: ReadonlyArray<string>;
      readonly exclude: ReadonlyArray<string>;
      readonly kinds: ReadonlyArray<string>;
      readonly scan: {
        readonly poll: | {
            readonly kind: "demand";
          }
        | {
            readonly kind: "interval";
            readonly seconds: number;
          };
        readonly fullScan: "daily" | "weekly" | "manual";
      };
      readonly hydrate: boolean;
      readonly bandwidthMiBs?: number;
      readonly stages: ReadonlyArray<string>;
      readonly counts: {
        readonly [key: string]: number;
      };
      readonly lastScan?: {
        readonly endedAt: number;
        readonly mode: "full" | "dirs" | "poll";
        readonly outcome: string;
        readonly code?: string;
      };
      readonly lastPollAt?: number;
      readonly warnings: ReadonlyArray<{
        readonly code: string;
        readonly message: string;
        readonly details?: {
          readonly dir?: string;
          readonly count?: number;
          readonly stage?: string;
          readonly reason?: string;
        };
      }>;
      readonly createdAt: number;
    }>;
  };
  "library.status": {
    readonly libraryView: {
      readonly id: string;
      readonly name: string;
      readonly rootPath: string;
      readonly aliases: ReadonlyArray<string>;
      readonly storage: "local" | "network" | "sync";
      readonly provider?: string;
      readonly state: "online" | "offline" | "scanning" | "paused";
      readonly offlineReason?: string;
      readonly include?: ReadonlyArray<string>;
      readonly exclude: ReadonlyArray<string>;
      readonly kinds: ReadonlyArray<string>;
      readonly scan: {
        readonly poll: | {
            readonly kind: "demand";
          }
        | {
            readonly kind: "interval";
            readonly seconds: number;
          };
        readonly fullScan: "daily" | "weekly" | "manual";
      };
      readonly hydrate: boolean;
      readonly bandwidthMiBs?: number;
      readonly stages: ReadonlyArray<string>;
      readonly counts: {
        readonly [key: string]: number;
      };
      readonly lastScan?: {
        readonly endedAt: number;
        readonly mode: "full" | "dirs" | "poll";
        readonly outcome: string;
        readonly code?: string;
      };
      readonly lastPollAt?: number;
      readonly warnings: ReadonlyArray<{
        readonly code: string;
        readonly message: string;
        readonly details?: {
          readonly dir?: string;
          readonly count?: number;
          readonly stage?: string;
          readonly reason?: string;
        };
      }>;
      readonly createdAt: number;
    };
    readonly jobs: ReadonlyArray<string>;
    readonly stages: ReadonlyArray<{
      readonly stage: string;
      readonly version: string;
      readonly doneTotal: number;
      readonly queuedTotal: number;
      readonly failedTotal: number;
      readonly staleTotal: number;
      readonly skippedTotal: number;
    }>;
    readonly watch?: "ok" | "degraded" | "none";
    readonly watchReason?: string;
    readonly noChangePolls: number;
    readonly inUse: boolean;
  };
  "library.files": {
    readonly folder: {
      readonly dirId: number;
      readonly name: string;
      readonly display: string;
      readonly state: "present" | "missing" | "cloudOnly" | "unreadable" | "offline" | "excluded";
      readonly code: string | null;
      readonly placeholder: string | null;
      readonly collision: boolean;
    };
    readonly dirs: ReadonlyArray<{
      readonly dirId: number;
      readonly name: string;
      readonly display: string;
      readonly state: "present" | "missing" | "cloudOnly" | "unreadable" | "offline" | "excluded";
      readonly code: string | null;
      readonly placeholder: string | null;
      readonly collision: boolean;
    }>;
    readonly files: ReadonlyArray<{
      readonly fileId: number;
      readonly dirId: number;
      readonly name: string;
      readonly display: string;
      readonly ext: string | null;
      readonly kind: string | null;
      readonly size: number;
      readonly mtimeNs: string;
      readonly state: "present" | "missing" | "cloudOnly" | "unreadable" | "probeFailed" | "skipped" | "offline";
      readonly code: string | null;
      readonly placeholder: string | null;
      readonly fp: string | null;
      readonly fullHash: string | null;
      readonly probe: T.Probe | null;
      readonly probeVersion: number | null;
      readonly durationMs: number | null;
      readonly width: number | null;
      readonly height: number | null;
      readonly collision: boolean;
      readonly hardlink: boolean;
      readonly firstSeen: number;
      readonly lastSeen: number;
      readonly lastChange: number;
      readonly missingSince: number | null;
    }>;
    readonly next?: string;
    readonly stale: boolean;
    readonly offline: boolean;
    readonly lastPollAt?: number;
  };
  "library.file": {
    readonly file: {
      readonly fileId: number;
      readonly dirId: number;
      readonly name: string;
      readonly display: string;
      readonly ext: string | null;
      readonly kind: string | null;
      readonly size: number;
      readonly mtimeNs: string;
      readonly state: "present" | "missing" | "cloudOnly" | "unreadable" | "probeFailed" | "skipped" | "offline";
      readonly code: string | null;
      readonly placeholder: string | null;
      readonly fp: string | null;
      readonly fullHash: string | null;
      readonly probe: T.Probe | null;
      readonly probeVersion: number | null;
      readonly durationMs: number | null;
      readonly width: number | null;
      readonly height: number | null;
      readonly collision: boolean;
      readonly hardlink: boolean;
      readonly firstSeen: number;
      readonly lastSeen: number;
      readonly lastChange: number;
      readonly missingSince: number | null;
    };
    readonly stages: ReadonlyArray<{
      readonly stage: string;
      readonly version: string;
      readonly state: string;
      readonly code: string | null;
      readonly jobId: string | null;
      readonly attempts: number;
      readonly updatedAt: number;
    }>;
  };
  "library.search": {
    readonly hits: ReadonlyArray<{
      readonly libraryId: string;
      readonly fileId: number;
      readonly relKey: string;
      readonly display: string;
      readonly kind: string | null;
      readonly size: number;
      readonly durationMs: number | null;
      readonly width: number | null;
      readonly height: number | null;
      readonly fp: string | null;
      readonly state: "present" | "missing" | "cloudOnly" | "unreadable" | "probeFailed" | "skipped" | "offline";
      readonly collision: boolean;
      readonly score: number;
      readonly offline: boolean;
    }>;
    readonly next?: string;
    readonly truncated: boolean;
    readonly stale: boolean;
    readonly lastPollAt?: number;
  };
  "library.lookup": {
    readonly matches: ReadonlyArray<{
      readonly key: string;
      readonly library: string;
      readonly fileId: number;
      readonly relKey: string;
      readonly display: string;
      readonly state: "present" | "missing" | "cloudOnly" | "unreadable" | "probeFailed" | "skipped" | "offline";
    }>;
    readonly hashing?: {
      readonly job: string;
      readonly jobs: ReadonlyArray<{
        readonly library: string;
        readonly job: string;
      }>;
      readonly more: boolean;
    };
  };
  "library.scan": {
    readonly job: string;
    readonly state: "queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled" | "interrupted";
  };
  "library.watch": | {
      readonly type: "snapshot";
      readonly libraries: ReadonlyArray<{
        readonly id: string;
        readonly name: string;
        readonly rootPath: string;
        readonly aliases: ReadonlyArray<string>;
        readonly storage: "local" | "network" | "sync";
        readonly provider?: string;
        readonly state: "online" | "offline" | "scanning" | "paused";
        readonly offlineReason?: string;
        readonly include?: ReadonlyArray<string>;
        readonly exclude: ReadonlyArray<string>;
        readonly kinds: ReadonlyArray<string>;
        readonly scan: {
          readonly poll: | {
              readonly kind: "demand";
            }
          | {
              readonly kind: "interval";
              readonly seconds: number;
            };
          readonly fullScan: "daily" | "weekly" | "manual";
        };
        readonly hydrate: boolean;
        readonly bandwidthMiBs?: number;
        readonly stages: ReadonlyArray<string>;
        readonly counts: {
          readonly [key: string]: number;
        };
        readonly lastScan?: {
          readonly endedAt: number;
          readonly mode: "full" | "dirs" | "poll";
          readonly outcome: string;
          readonly code?: string;
        };
        readonly lastPollAt?: number;
        readonly warnings: ReadonlyArray<{
          readonly code: string;
          readonly message: string;
          readonly details?: {
            readonly dir?: string;
            readonly count?: number;
            readonly stage?: string;
            readonly reason?: string;
          };
        }>;
        readonly createdAt: number;
      }>;
    }
  | {
      readonly type: "library";
      readonly libraryView: {
        readonly id: string;
        readonly name: string;
        readonly rootPath: string;
        readonly aliases: ReadonlyArray<string>;
        readonly storage: "local" | "network" | "sync";
        readonly provider?: string;
        readonly state: "online" | "offline" | "scanning" | "paused";
        readonly offlineReason?: string;
        readonly include?: ReadonlyArray<string>;
        readonly exclude: ReadonlyArray<string>;
        readonly kinds: ReadonlyArray<string>;
        readonly scan: {
          readonly poll: | {
              readonly kind: "demand";
            }
          | {
              readonly kind: "interval";
              readonly seconds: number;
            };
          readonly fullScan: "daily" | "weekly" | "manual";
        };
        readonly hydrate: boolean;
        readonly bandwidthMiBs?: number;
        readonly stages: ReadonlyArray<string>;
        readonly counts: {
          readonly [key: string]: number;
        };
        readonly lastScan?: {
          readonly endedAt: number;
          readonly mode: "full" | "dirs" | "poll";
          readonly outcome: string;
          readonly code?: string;
        };
        readonly lastPollAt?: number;
        readonly warnings: ReadonlyArray<{
          readonly code: string;
          readonly message: string;
          readonly details?: {
            readonly dir?: string;
            readonly count?: number;
            readonly stage?: string;
            readonly reason?: string;
          };
        }>;
        readonly createdAt: number;
      };
    }
  | {
      readonly type: "scan";
      readonly library: string;
      readonly jobView: {
        readonly id: string;
        readonly kind: string;
        readonly kindVersion: number;
        readonly family: string;
        readonly params: {
          readonly [key: string]: unknown;
        };
        readonly owner: {
          readonly kind: string;
          readonly id: string;
        };
        readonly via?: {
          readonly plugin: string;
        };
        readonly rights?: {
          readonly principal: {
            readonly kind: string;
            readonly id: string;
          };
          readonly class: string;
          readonly scopes: ReadonlyArray<string>;
          readonly projects: ReadonlyArray<string>;
          readonly branchReach?: {
            readonly rootBranch: string;
            readonly subtree: boolean;
          };
          readonly libraries: ReadonlyArray<string>;
          readonly grants: ReadonlyArray<T.Permission>;
          readonly rightsHash: string;
          readonly policyGeneration: number;
        };
        readonly projectId?: string;
        readonly libraryId?: string;
        readonly parent?: string;
        readonly priority: "interactive" | "normal" | "background";
        readonly state: "queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled" | "interrupted";
        readonly attempts: number;
        readonly maxAttempts: number;
        readonly idemKey?: string;
        readonly dedupeKey?: string;
        readonly progress?: {
          readonly done: number;
          readonly total?: number;
          readonly unit: "bytes" | "items" | "frames" | "seconds";
          readonly phase?: string;
          readonly updatedAt: number;
        };
        readonly result?: {
          readonly [key: string]: unknown;
        };
        readonly error?: {
          readonly code: string;
          readonly message: string;
          readonly details: {
            readonly [key: string]: unknown;
          };
          readonly fix?: string;
          readonly class?: string;
        };
        readonly itemErrors?: ReadonlyArray<{
          readonly item: string;
          readonly error: {
            readonly code: string;
            readonly message: string;
            readonly details: {
              readonly [key: string]: unknown;
            };
            readonly fix?: string;
            readonly class?: string;
          };
        }>;
        readonly warm: boolean;
        readonly createdAt: number;
        readonly startedAt?: number;
        readonly finishedAt?: number;
        readonly nextRunAt?: number;
      };
    }
  | {
      readonly type: "progress";
      readonly library: string;
      readonly job: string;
      readonly progress: {
        readonly done: number;
        readonly total?: number;
        readonly unit: "bytes" | "items" | "frames" | "seconds";
        readonly phase?: string;
        readonly updatedAt: number;
      };
    }
  | {
      readonly type: "files";
      readonly events: ReadonlyArray<{
        readonly type: "added" | "changed" | "missing" | "renamed" | "moved" | "probed" | "stage";
        readonly library: string;
        readonly fileId: number;
        readonly fp?: string;
        readonly stage?: string;
      }>;
      readonly droppedTotal: number;
    };
  "media.look": | {
      readonly adapter: {
        readonly adaptersSeen: number;
        readonly backend: string;
        readonly deviceId: number;
        readonly deviceType: string;
        readonly driverId?: string;
        readonly driverMajor?: number;
        readonly name: string;
        readonly pick: "onlyOne" | "preferredType" | "tieBreak" | "software" | "forced" | "pinned" | "softwareFallback";
        readonly pinSource: "none" | "env" | "probe";
        readonly pinned: boolean;
        readonly software: boolean;
        readonly vendor: number;
      };
      readonly stills: ReadonlyArray<{
        readonly at: string;
        readonly path: string;
        readonly height: number;
        readonly notices?: ReadonlyArray<{
          readonly asset: string;
          readonly message: string;
          readonly reason: "originalOffline";
        }>;
        readonly planDigest: string;
        readonly proxyFallbacks?: ReadonlyArray<{
          readonly asset: string;
          readonly reason: string;
        }>;
        readonly source: "proxy" | "original";
        readonly width: number;
      }>;
      readonly rev: number;
      readonly skipped: ReadonlyArray<{
        readonly at: string;
        readonly code: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly drawn?: boolean;
        readonly item: string;
        readonly kind: ("clip" | "caption" | "graphic" | "image" | "adjustment" | "nested") | "generator";
      }>;
      readonly stats: {
        readonly deviceReused: boolean;
        readonly media?: {
          readonly backend: string;
          readonly cacheHit: boolean;
          readonly codec: string;
          readonly copyPath: "copy" | "zeroCopy";
          readonly encoder?: {
            readonly backend: string;
            readonly codec: string;
            readonly hw: boolean;
          };
          readonly frames: number;
          readonly hw: boolean;
          readonly resolutionClass: "sd" | "hd720" | "hd1080" | "qhd" | "uhd4k" | "uhd8k";
          readonly rtFactorMilli: number;
        };
        readonly sourcesOpened: number;
        readonly sourcesReused: number;
        readonly workerJobs: number;
      };
    }
  | {
      readonly job: string;
      readonly rev: number;
    };
  "media.capabilities": {
    readonly audioCodecs: ReadonlyArray<{
      readonly backends: ReadonlyArray<{
        readonly class: "os" | "gpu" | "software" | "plugin";
        readonly direction: "decode" | "encode";
        readonly hw: boolean;
        readonly name: string;
      }>;
      readonly codec: ("aac" | "opus" | "mp3" | "flac" | "alac" | "pcm" | "ac3" | "eac3") | "vorbis" | "other";
      readonly decode: ("hw" | "sw" | "none") | "unknown";
      readonly encode: ("hw" | "sw" | "none") | "unknown";
      readonly guidance?: ReadonlyArray<{
        readonly batch?: "6C" | "6D" | "6E" | "6F" | "6G";
        readonly code: "hevcExtensions" | "av1Extension" | "mediaFeaturePack" | "ltscStoreCodecs" | "gpuDriver" | "codecPlugin" | "laterBatch";
        readonly direction?: "decode" | "encode";
        readonly fix: string;
      }>;
      readonly codecProfile?: "heAac";
    }>;
    readonly codecs: ReadonlyArray<{
      readonly backends: ReadonlyArray<{
        readonly class: "os" | "gpu" | "software" | "plugin";
        readonly direction: "decode" | "encode";
        readonly hw: boolean;
        readonly name: string;
      }>;
      readonly bitDepth?: number;
      readonly codec: ("av1" | "h264" | "hevc" | "vp9" | "vp8" | "proRes") | "other";
      readonly decode: ("hw" | "sw" | "none") | "unknown";
      readonly encode: ("hw" | "sw" | "none") | "unknown";
      readonly guidance?: ReadonlyArray<{
        readonly batch?: "6C" | "6D" | "6E" | "6F" | "6G";
        readonly code: "hevcExtensions" | "av1Extension" | "mediaFeaturePack" | "ltscStoreCodecs" | "gpuDriver" | "codecPlugin" | "laterBatch";
        readonly direction?: "decode" | "encode";
        readonly fix: string;
      }>;
      readonly codecProfile?: "baseline" | "main" | "high" | "main10" | "profile0" | "profile2" | "high10" | "high422" | "main422_10" | "proRes422" | "proRes4444" | "other";
    }>;
    readonly dropped?: ReadonlyArray<{
      readonly backend: string;
      readonly class: "os" | "gpu" | "software" | "plugin";
      readonly codec: ("av1" | "h264" | "hevc" | "vp9" | "vp8" | "proRes") | "other";
      readonly reason: "openFailed" | "failed" | "hung";
    }>;
    readonly encoders: ReadonlyArray<{
      readonly adapter?: {
        readonly deviceId: number;
        readonly driverMajor?: number;
        readonly vendorId: number;
      };
      readonly backend: string;
      readonly class: "os" | "gpu" | "software" | "plugin";
      readonly codec: ("av1" | "h264" | "hevc" | "vp9" | "vp8" | "proRes") | "other";
      readonly envId?: string;
      readonly exportQuality?: {
        readonly at: string;
        readonly qualityGuidance?: {
          readonly batch?: "6C" | "6D" | "6E" | "6F" | "6G";
          readonly code: "hevcExtensions" | "av1Extension" | "mediaFeaturePack" | "ltscStoreCodecs" | "gpuDriver" | "codecPlugin" | "laterBatch";
          readonly direction?: "decode" | "encode";
          readonly fix: string;
        };
        readonly pass: boolean;
        readonly psnr: number;
        readonly ssim: number;
      };
      readonly hw: boolean;
      readonly intraFps?: number;
      readonly intraOnly: boolean;
      readonly sessionLimit?: number;
    }>;
    readonly excluded?: ReadonlyArray<{
      readonly backend: string;
      readonly class: "os" | "gpu" | "software" | "plugin";
      readonly code: string;
      readonly codec: ("av1" | "h264" | "hevc" | "vp9" | "vp8" | "proRes") | "other";
      readonly reason: "openFailed" | "failed" | "hung";
    }>;
    readonly gpu?: | {
        readonly adaptersSeen: number;
        readonly backend: string;
        readonly deviceId: number;
        readonly deviceType: string;
        readonly driverId?: string;
        readonly driverMajor?: number;
        readonly name: string;
        readonly pick: "onlyOne" | "preferredType" | "tieBreak" | "software" | "forced" | "pinned" | "softwareFallback";
        readonly pinSource: "none" | "env" | "probe";
        readonly pinned: boolean;
        readonly software: boolean;
        readonly vendor: number;
      }
    | null;
    readonly provisional?: boolean;
    readonly workerInfo: {
      readonly qualityCheck?: number;
      readonly renderVersion: number;
      readonly sandbox: "none" | "landlock" | "worker";
      readonly shaderDigest?: string;
      readonly version: string;
    };
    readonly requalifying?: string;
  };
  "media.cache.status": {
    readonly byRecipe: {
      readonly [key: string]: {
        readonly bytes: number;
        readonly entriesTotal: number;
      };
    };
    readonly bytes: number;
    readonly capBytes: number;
    readonly entriesTotal: number;
    readonly pinnedTotal: number;
  };
  "media.cache.gc": {
    readonly bytes: number;
    readonly evicted: number;
    readonly freedBytes: number;
  };
  "media.probeDeep": {
    readonly asset: string;
    readonly backend?: string;
    readonly class?: "os" | "gpu" | "software" | "plugin";
    readonly codec: ("av1" | "h264" | "hevc" | "vp9" | "vp8" | "proRes") | "other";
    readonly decodable: boolean;
    readonly failure?: {
      readonly code: string;
      readonly details?: {
        readonly [key: string]: unknown;
      };
      readonly message: string;
      readonly class?: string | null;
    };
    readonly fingerprint: string;
    readonly firstFrame?: {
      readonly format: ("rgba8" | "rgba16f") | "nv12" | "p010" | "i420" | "i420p10" | "i422" | "i422p10" | "i444" | "i444p10";
      readonly height: number;
      readonly width: number;
    };
    readonly hdr?: {
      readonly contentLight?: {
        readonly maxCll: number;
        readonly maxFall: number;
      };
      readonly dolbyVision?: {
        readonly baseLayer: boolean;
        readonly compatibility: number;
        readonly enhancementLayer: boolean;
        readonly level: number;
        readonly profile: number;
        readonly rpu: boolean;
      };
      readonly mastering?: {
        readonly maxLuminance: number;
        readonly minLuminance: number;
        readonly displayPrimaries: readonly [readonly [number, number], readonly [number, number], readonly [number, number]];
        readonly whitePoint: readonly [number, number];
      };
    };
    readonly hdrSource?: "container" | "sei" | "containerAndSei";
    readonly hw?: boolean;
    readonly media?: {
      readonly backend: string;
      readonly cacheHit: boolean;
      readonly codec: string;
      readonly copyPath: "copy" | "zeroCopy";
      readonly encoder?: {
        readonly backend: string;
        readonly codec: string;
        readonly hw: boolean;
      };
      readonly frames: number;
      readonly hw: boolean;
      readonly resolutionClass: "sd" | "hd720" | "hd1080" | "qhd" | "uhd4k" | "uhd8k";
      readonly rtFactorMilli: number;
    };
  };
  "media.url": {
    readonly url: string;
    readonly expiresAt: number;
  };
  "asset.reprobe": {
    readonly asset: string;
    readonly video?: T.VideoInfo;
    readonly audio?: {
      readonly channels: number;
      readonly sampleRate: number;
    };
    readonly deep?: {
      readonly asset: string;
      readonly backend?: string;
      readonly class?: "os" | "gpu" | "software" | "plugin";
      readonly codec: ("av1" | "h264" | "hevc" | "vp9" | "vp8" | "proRes") | "other";
      readonly decodable: boolean;
      readonly failure?: {
        readonly code: string;
        readonly details?: {
          readonly [key: string]: unknown;
        };
        readonly message: string;
        readonly class?: string | null;
      };
      readonly fingerprint: string;
      readonly firstFrame?: {
        readonly format: ("rgba8" | "rgba16f") | "nv12" | "p010" | "i420" | "i420p10" | "i422" | "i422p10" | "i444" | "i444p10";
        readonly height: number;
        readonly width: number;
      };
      readonly hdr?: {
        readonly contentLight?: {
          readonly maxCll: number;
          readonly maxFall: number;
        };
        readonly dolbyVision?: {
          readonly baseLayer: boolean;
          readonly compatibility: number;
          readonly enhancementLayer: boolean;
          readonly level: number;
          readonly profile: number;
          readonly rpu: boolean;
        };
        readonly mastering?: {
          readonly maxLuminance: number;
          readonly minLuminance: number;
          readonly displayPrimaries: readonly [readonly [number, number], readonly [number, number], readonly [number, number]];
          readonly whitePoint: readonly [number, number];
        };
      };
      readonly hdrSource?: "container" | "sei" | "containerAndSei";
      readonly hw?: boolean;
      readonly media?: {
        readonly backend: string;
        readonly cacheHit: boolean;
        readonly codec: string;
        readonly copyPath: "copy" | "zeroCopy";
        readonly encoder?: {
          readonly backend: string;
          readonly codec: string;
          readonly hw: boolean;
        };
        readonly frames: number;
        readonly hw: boolean;
        readonly resolutionClass: "sd" | "hd720" | "hd1080" | "qhd" | "uhd4k" | "uhd8k";
        readonly rtFactorMilli: number;
      };
    };
    readonly dryRun?: boolean;
    readonly unchanged?: boolean;
    readonly rev?: number;
    readonly txId?: string;
  };
  "asset.hash": {
    readonly asset: string;
    readonly contentHash?: string | null;
    readonly unchanged?: true | null;
    readonly job?: string | null;
  };
  "asset.relink": {
    readonly asset: string;
    readonly relinked?: true | null;
    readonly unchanged?: true | null;
    readonly location?: | {
        readonly path: string;
        readonly root: | {
            readonly kind: "project";
          }
        | {
            readonly id: string;
            readonly kind: "library";
          }
        | {
            readonly id: string;
            readonly kind: "folder";
          }
        | {
            readonly kind: "legacy";
          };
      }
    | null;
    readonly fingerprint?: string | null;
    readonly rev?: number | null;
    readonly txId?: string | null;
  };
  "media.proxy": {
    readonly asset: string;
    readonly tier: string;
    readonly codec: string;
    readonly key: string;
    readonly state: "ready" | "making";
    readonly cached: boolean;
    readonly job: string | null;
    readonly result?: {
      readonly audio?: {
        readonly bitrate: number;
        readonly codec: "opus";
        readonly priming: number;
      };
      readonly audioSkipped?: {
        readonly code: string;
      };
      readonly backend: string;
      readonly bytes: number;
      readonly class: "os" | "gpu" | "software" | "plugin";
      readonly codec: "h264" | "av1";
      readonly decoderName: string;
      readonly fellBack?: ReadonlyArray<{
        readonly from: string;
        readonly reason: string;
        readonly to: string;
      }>;
      readonly frames: number;
      readonly key: string;
      readonly dimensions: {
        readonly height: number;
        readonly width: number;
      };
      readonly tier: "540" | "1080";
      readonly toneMapped?: "os" | "shader";
    };
  };
  "media.proxy.status": {
    readonly asset: string;
    readonly fingerprint: string;
    readonly tiers: ReadonlyArray<{
      readonly code?: string;
      readonly codec?: "h264" | "av1";
      readonly job?: string;
      readonly key?: string;
      readonly state: string;
      readonly tier: "540" | "1080";
    }>;
  };
  "media.thumbs": {
    readonly asset: string;
    readonly mode: "thumbs" | "strip";
    readonly key: string;
    readonly state: "ready" | "making";
    readonly cached: boolean;
    readonly job: string | null;
    readonly result?: {
      readonly files: ReadonlyArray<{
        readonly name: string;
        readonly bytes: number;
      }>;
    };
  };
  "media.frames": unknown;
  "media.pcm": {
    readonly asset: string;
    readonly recipe: string;
    readonly key: string;
    readonly state: "ready" | "making";
    readonly cached: boolean;
    readonly job: string | null;
    readonly result?: {
      readonly bytes: number;
      readonly chunks: number;
      readonly decoder: {
        readonly backend: string;
        readonly class: "os" | "gpu" | "software" | "plugin";
      };
      readonly frames: number;
      readonly key: string;
      readonly layout: "mono" | "stereo";
      readonly recipe: "pcm48" | "pcm16m";
      readonly sourceChannels: number;
      readonly sourceRate: number;
    };
    readonly frames?: number;
    readonly chunks?: number;
  };
  "media.waveform": {
    readonly asset: string;
    readonly key: string;
    readonly levels: ReadonlyArray<number>;
    readonly state: "ready" | "making";
    readonly cached: boolean;
    readonly job: string | null;
    readonly result?: {
      readonly bytes: number;
      readonly frames: number;
      readonly from: "pcm48" | "decode";
      readonly key: string;
      readonly levelsTotal: number;
    };
  };
  "media.listen": | {
      readonly from: string;
      readonly mix: {
        readonly clipped: {
          readonly firstPosition?: string;
          readonly samples: number;
        };
        readonly integrated?: number;
        readonly loudest: ReadonlyArray<{
          readonly at: string;
          readonly shortTerm: number;
        }>;
        readonly loudnessRange: number;
        readonly samplePeak?: number;
        readonly silences: ReadonlyArray<{
          readonly from: string;
          readonly to: string;
        }>;
        readonly truePeak?: number;
      };
      readonly notes: ReadonlyArray<| {
          readonly asset: string;
          readonly code: "missingSource";
          readonly reason: string;
        }
      | {
          readonly code: "STRETCH_EXTREME";
          readonly item: string;
          readonly itemSpeed: string;
        }
      | {
          readonly code: "skippedEffect";
          readonly effect: string;
          readonly item: string;
          readonly kind: string;
        }
      | {
          readonly asset: string;
          readonly code: "nonFinite";
          readonly samples: number;
        }>;
      readonly rev: number;
      readonly stats: {
        readonly media?: {
          readonly backend: string;
          readonly cacheHit: boolean;
          readonly codec: string;
          readonly copyPath: "copy" | "zeroCopy";
          readonly encoder?: {
            readonly backend: string;
            readonly codec: string;
            readonly hw: boolean;
          };
          readonly frames: number;
          readonly hw: boolean;
          readonly resolutionClass: "sd" | "hd720" | "hd1080" | "qhd" | "uhd4k" | "uhd8k";
          readonly rtFactorMilli: number;
        };
        readonly sourcesDecoded: number;
        readonly sourcesFromCache: number;
      };
      readonly timeline: string;
      readonly to: string;
      readonly tracks: ReadonlyArray<{
        readonly stats: {
          readonly clipped: {
            readonly firstPosition?: string;
            readonly samples: number;
          };
          readonly integrated?: number;
          readonly loudest: ReadonlyArray<{
            readonly at: string;
            readonly shortTerm: number;
          }>;
          readonly loudnessRange: number;
          readonly samplePeak?: number;
          readonly silences: ReadonlyArray<{
            readonly from: string;
            readonly to: string;
          }>;
          readonly truePeak?: number;
        };
        readonly track: string;
      }>;
    }
  | {
      readonly job: string;
      readonly rev: number;
    };
  "media.render": | {
      readonly preflight: {
        readonly refusals: ReadonlyArray<{
          readonly class?: string;
          readonly code: string;
          readonly details: {
            readonly [key: string]: unknown;
          };
          readonly fix?: string;
          readonly message: string;
        }>;
        readonly warnings: ReadonlyArray<{
          readonly code: string;
          readonly message: string;
          readonly details?: | {
              readonly [key: string]: unknown;
            }
          | null;
          readonly fix?: string;
        }>;
      };
      readonly picked?: {
        readonly template: string;
        readonly wanted: string;
        readonly reason: "aspect" | "unsupported";
        readonly aspect: "9:16" | "other";
        readonly why: string;
      };
    }
  | {
      readonly job: string;
      readonly state: "queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled" | "interrupted";
      readonly picked?: {
        readonly template: string;
        readonly wanted: string;
        readonly reason: "aspect" | "unsupported";
        readonly aspect: "9:16" | "other";
        readonly why: string;
      };
    }
  | {
      readonly media?: {
        readonly backend: string;
        readonly cacheHit: boolean;
        readonly codec: string;
        readonly copyPath: "copy" | "zeroCopy";
        readonly encoder?: {
          readonly backend: string;
          readonly codec: string;
          readonly hw: boolean;
        };
        readonly frames: number;
        readonly hw: boolean;
        readonly resolutionClass: "sd" | "hd720" | "hd1080" | "qhd" | "uhd4k" | "uhd8k";
        readonly rtFactorMilli: number;
      };
      readonly report: {
        readonly audio: {
          readonly bitrate: number;
          readonly channels: number;
          readonly codec: ("aac" | "opus" | "mp3" | "flac" | "alac" | "pcm" | "ac3" | "eac3") | "vorbis" | "other";
          readonly encoderName: string;
          readonly loudness: {
            readonly measuredAfter: {
              readonly integrated?: number;
              readonly loudnessRange: number;
              readonly samplePeak?: number;
              readonly truePeak?: number;
            };
            readonly measuredBefore: {
              readonly integrated?: number;
              readonly loudnessRange: number;
              readonly samplePeak?: number;
              readonly truePeak?: number;
            };
            readonly ceiling?: number;
            readonly gainDb: number;
            readonly limited: boolean;
            readonly loudnessTarget?: {
              readonly integrated?: number;
              readonly truePeak?: number;
            };
          };
          readonly priming: number;
          readonly sampleRate: number;
        };
        readonly audioVersion: number;
        readonly avOffsetSamples: number;
        readonly blake3: string;
        readonly branch: string;
        readonly bytes: number;
        readonly digests: {
          readonly mixDigest: string;
          readonly planDigest: string;
          readonly render: string;
        };
        readonly duration: string;
        readonly fellBack: ReadonlyArray<{
          readonly code: string;
          readonly from: string;
          readonly to: string;
        }>;
        readonly file: {
          readonly external: boolean;
          readonly name?: string;
          readonly path?: string;
        };
        readonly frames: number;
        readonly planSamples: ReadonlyArray<{
          readonly at: string;
          readonly blake3: string;
        }>;
        readonly purpose: "export" | "qaRender";
        readonly range: {
          readonly from: string;
          readonly to: string;
        };
        readonly rate: string;
        readonly renderVersion: number;
        readonly rev: number;
        readonly dimensions: {
          readonly height: number;
          readonly width: number;
        };
        readonly templateRef: {
          readonly name: string;
          readonly pack?: {
            readonly id: string;
            readonly version: string;
          };
          readonly templateVersion: number;
        };
        readonly textEngine?: string;
        readonly verify: {
          readonly first: {
            readonly psnr?: number;
            readonly ssim: number;
          };
          readonly frames: number;
          readonly last: {
            readonly psnr?: number;
            readonly ssim: number;
          };
          readonly loudnessLu?: number;
          readonly samples: number;
        };
        readonly video: {
          readonly bitrate: number;
          readonly class: "os" | "gpu" | "software" | "plugin";
          readonly codec: ("av1" | "h264" | "hevc" | "vp9" | "vp8" | "proRes") | "other";
          readonly encoderName: string;
          readonly hw: boolean;
          readonly level?: number;
          readonly codecProfile: "baseline" | "main" | "high" | "main10" | "profile0" | "profile2" | "high10" | "high422" | "main422_10" | "proRes422" | "proRes4444" | "other";
          readonly qualified?: {
            readonly psnr: number;
            readonly ssim: number;
          };
        };
        readonly warnings: ReadonlyArray<{
          readonly code: string;
          readonly message: string;
          readonly details?: | {
              readonly [key: string]: unknown;
            }
          | null;
          readonly fix?: string;
        }>;
      };
      readonly picked?: {
        readonly template: string;
        readonly wanted: string;
        readonly reason: "aspect" | "unsupported";
        readonly aspect: "9:16" | "other";
        readonly why: string;
      };
    };
  "media.refresh": {
    readonly assets: ReadonlyArray<{
      readonly asset: string;
      readonly fingerprint: string;
      readonly to?: string | null;
      readonly differs?: | ReadonlyArray<{
          readonly what: string;
          readonly from: string;
          readonly to: string;
        }>
      | null;
      readonly auto?: boolean | null;
      readonly holds?: | ReadonlyArray<{
          readonly reason: string;
          readonly branch?: string | null;
          readonly fingerprint?: string | null;
          readonly code?: string | null;
          readonly from?: string | null;
          readonly to?: string | null;
        }>
      | null;
      readonly refusal?: | {
          readonly code: string;
          readonly reason: string;
          readonly notice: string;
          readonly actions: ReadonlyArray<"keep" | "relink">;
          readonly items?: ReadonlyArray<string> | null;
          readonly needed?: string | null;
          readonly got?: string | null;
          readonly what?: string | null;
          readonly from?: string | null;
          readonly to?: string | null;
        }
      | null;
      readonly refreshed?: | {
          readonly txId: string;
          readonly rev: number;
        }
      | null;
      readonly relinkedTo?: | {
          readonly asset: string;
          readonly txId: string;
          readonly rev: number;
          readonly items: ReadonlyArray<string>;
        }
      | null;
      readonly unchanged?: true | null;
      readonly kept?: boolean | null;
      readonly refreshUndone?: | {
          readonly refreshTxId: string;
          readonly txId?: string | null;
          readonly rev?: number | null;
        }
      | null;
      readonly changed?: true | null;
      readonly error?: | {
          readonly code: string;
          readonly message: string;
          readonly details?: | {
              readonly [key: string]: unknown;
            }
          | null;
        }
      | null;
    }>;
    readonly dryRun?: boolean | null;
  };
  "media.templates": {
    readonly templates: ReadonlyArray<{
      readonly name: string;
      readonly alias?: string | null;
      readonly title: string;
      readonly templateVersion: number;
      readonly videoCodec: string;
      readonly audioCodec: string;
      readonly pack?: | {
          readonly id: string;
          readonly version: string;
        }
      | null;
      readonly supported: boolean;
      readonly note?: string | null;
      readonly unsupported?: | {
          readonly class?: string;
          readonly code: string;
          readonly details: {
            readonly [key: string]: unknown;
          };
          readonly fix?: string;
          readonly message: string;
        }
      | null;
    }>;
  };
  "media.matte.encode": {
    readonly backend?: string;
    readonly codec?: ("av1" | "h264" | "hevc" | "vp9" | "vp8" | "proRes") | "other";
    readonly frames?: number;
    readonly height?: number;
    readonly width?: number;
    readonly asset: string | null;
    readonly path: string;
    readonly rev: number;
    readonly txId: string;
  };
  "media.previewFrames": unknown;
  "media.svgVerdict": {
    readonly state: "pass" | "fail" | "checking";
    readonly blake3: string;
    readonly raster?: | {
        readonly width: number;
        readonly height: number;
      }
    | null;
    readonly code?: string | null;
  };
  "media.templateVerdict": {
    readonly state: "pass" | "fail" | "checking";
    readonly blake3?: string | null;
    readonly side?: number | null;
    readonly sizeRefusal?: | {
        readonly side: number;
        readonly reason: string;
      }
    | null;
    readonly code?: string | null;
  };
  "fonts.url": {
    readonly url: string;
    readonly expiresAt: number;
  };
  "media.folder.map": {
    readonly folder: {
      readonly id: string;
      readonly rootPath: string;
    };
  };
  "asset.probe": {
    readonly audio?: {
      readonly channels: number;
      readonly sampleRate: number;
    };
    readonly contentHash?: string;
    readonly duration?: string;
    readonly fingerprint: string;
    readonly fontFile?: {
      readonly faces: ReadonlyArray<{
        readonly family: string;
        readonly index: number;
        readonly italic: boolean;
        readonly scripts: ReadonlyArray<string>;
        readonly weight: number;
      }>;
      readonly format: "ttf" | "otf" | "ttc";
      readonly sha256: string;
      readonly size: number;
    };
    readonly image?: {
      readonly height: number;
      readonly width: number;
    };
    readonly kind: "media" | "image" | "svg" | "lottieTemplate" | "font" | "lut" | "matte";
    readonly lottie?: {
      readonly duration: string;
      readonly fontFamilies?: ReadonlyArray<string>;
      readonly height: number;
      readonly rate: string;
      readonly slotDefs?: ReadonlyArray<{
        readonly id: string;
        readonly kind: string;
      }>;
      readonly width: number;
    };
    readonly lut?: {
      readonly size: number;
    };
    readonly media?: {
      readonly audio?: {
        readonly channels: number;
        readonly codec: ("aac" | "opus" | "mp3" | "flac" | "alac" | "pcm" | "ac3" | "eac3") | "vorbis" | "other";
        readonly fourcc: string;
        readonly padding: number;
        readonly priming: number;
        readonly sampleRate: number;
        readonly startSamples?: number;
      };
      readonly container: "mp4" | "mov" | "webm" | "matroska";
      readonly duration: string;
      readonly fragmented?: boolean;
      readonly ignored?: ReadonlyArray<{
        readonly handler: string;
        readonly trackId: number;
      }>;
      readonly video?: {
        readonly bitDepth: number;
        readonly chroma: "mono" | "yuv420" | "yuv422" | "yuv444";
        readonly codec: ("av1" | "h264" | "hevc" | "vp9" | "vp8" | "proRes") | "other";
        readonly coded: {
          readonly height: number;
          readonly width: number;
        };
        readonly colour: {
          readonly matrix: ("bt709" | "bt601" | "unknown") | "bt2020Ncl" | "identity";
          readonly primaries: ("bt709" | "bt2020" | "unknown") | "bt601_625" | "bt601_525" | "displayP3";
          readonly signalRange: "full" | "limited";
          readonly siting: "unknown" | "left" | "center" | "topLeft";
          readonly transfer: ("srgb" | "linear" | "unknown") | "bt709" | "pq" | "hlg";
        };
        readonly displaySize: {
          readonly height: number;
          readonly width: number;
        };
        readonly fourcc: string;
        readonly frames: number;
        readonly hdr?: {
          readonly contentLight?: {
            readonly maxCll: number;
            readonly maxFall: number;
          };
          readonly dolbyVision?: {
            readonly baseLayer: boolean;
            readonly compatibility: number;
            readonly enhancementLayer: boolean;
            readonly level: number;
            readonly profile: number;
            readonly rpu: boolean;
          };
          readonly mastering?: {
            readonly maxLuminance: number;
            readonly minLuminance: number;
            readonly displayPrimaries: readonly [readonly [number, number], readonly [number, number], readonly [number, number]];
            readonly whitePoint: readonly [number, number];
          };
        };
        readonly icc?: boolean;
        readonly level?: number;
        readonly nominalRate: string;
        readonly pixelAspect: string;
        readonly profile?: number;
        readonly rotation: 0 | 90 | 180 | 270;
        readonly vfr: boolean;
      };
    };
    readonly size: number;
    readonly svgFonts?: ReadonlyArray<string>;
    readonly video?: {
      readonly displaySize?: {
        readonly height: number;
        readonly width: number;
      };
      readonly height: number;
      readonly pixelAspect?: string;
      readonly rate: string;
      readonly rotation?: 0 | 90 | 180 | 270;
      readonly width: number;
    };
    readonly placed?: | {
        readonly path: string;
        readonly blake3: string;
        readonly copied: boolean;
      }
    | null;
    readonly path?: string | null;
    readonly location?: | {
        readonly path: string;
        readonly root: | {
            readonly kind: "project";
          }
        | {
            readonly id: string;
            readonly kind: "library";
          }
        | {
            readonly id: string;
            readonly kind: "folder";
          }
        | {
            readonly kind: "legacy";
          };
      }
    | null;
  };
  "eval.frame": T.FramePlan;
  "eval.audio": T.AudioPlan;
  "fonts.catalog": unknown;
  "fonts.status": {
    readonly autoFetch: boolean;
    readonly catalogVersion: string;
    readonly damaged: | {
        readonly class?: string;
        readonly code: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly message: string;
      }
    | null;
    readonly files: ReadonlyArray<{
      readonly cache: | {
          readonly kind: "cached";
        }
      | {
          readonly kind: "missing";
        }
      | {
          readonly kind: "queued";
        }
      | {
          readonly bytes: number;
          readonly kind: "fetching";
          readonly total: number;
        }
      | {
          readonly kind: "failed";
          readonly reason: string;
          readonly retryAt: number;
        };
      readonly entry?: string;
      readonly family: string;
      readonly italic: boolean;
      readonly keys: ReadonlyArray<string>;
      readonly sha256: string;
      readonly size: number;
      readonly style?: string;
      readonly weight: number;
    }>;
  };
  "fonts.fetch": {
    readonly autoFetch: boolean;
    readonly catalogVersion: string;
    readonly damaged: | {
        readonly class?: string;
        readonly code: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly message: string;
      }
    | null;
    readonly files: ReadonlyArray<{
      readonly cache: | {
          readonly kind: "cached";
        }
      | {
          readonly kind: "missing";
        }
      | {
          readonly kind: "queued";
        }
      | {
          readonly bytes: number;
          readonly kind: "fetching";
          readonly total: number;
        }
      | {
          readonly kind: "failed";
          readonly reason: string;
          readonly retryAt: number;
        };
      readonly entry?: string;
      readonly family: string;
      readonly italic: boolean;
      readonly keys: ReadonlyArray<string>;
      readonly sha256: string;
      readonly size: number;
      readonly style?: string;
      readonly weight: number;
    }>;
  };
  "fonts.plan": {
    readonly notes: ReadonlyArray<{
      readonly class?: string;
      readonly code: string;
      readonly details: {
        readonly [key: string]: unknown;
      };
      readonly fix?: string;
      readonly message: string;
    }>;
    readonly ops: ReadonlyArray<T.Op>;
  };
  "models.list": {
    readonly models: ReadonlyArray<T.ModelInfo>;
  };
  "models.fetch": {
    readonly models: ReadonlyArray<T.ModelInfo>;
  };
  "models.watch": | {
      readonly event: "state";
      readonly bytes: number;
      readonly error?: {
        readonly class?: string;
        readonly code: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly message: string;
      };
      readonly id: string;
      readonly received: number;
      readonly sha256: string;
      readonly state: "fetching" | "verifying" | "ready" | "failed";
    }
  | {
      readonly event: "choice";
      readonly chosen: boolean;
      readonly id: string;
      readonly plugin: string;
      readonly sha256: string;
    };
  "models.rm": {
    readonly removedModels: ReadonlyArray<string>;
  };
  "models.choose": {
    readonly model: T.ModelInfo;
  };
  "plugin.file.list": {
    readonly commands: ReadonlyArray<{
      readonly accepts?: ReadonlyArray<string>;
      readonly args: {
        readonly [key: string]: unknown;
      };
      readonly command: string;
      readonly direction: "import" | "export" | "publish";
      readonly name: string;
      readonly plugin: string;
      readonly produces?: ReadonlyArray<string>;
      readonly timeoutS: number;
      readonly title: string;
    }>;
    readonly digest: string;
  };
  "plugin.file.run": | {
      readonly direction: "import";
      readonly result: {
        readonly dryRun?: boolean;
        readonly ops?: ReadonlyArray<T.Op>;
        readonly outcome: "accepted" | "rebased" | "conflict" | "data";
        readonly rev?: number;
        readonly txId?: string;
      };
    }
  | {
      readonly direction: "export";
      readonly files: ReadonlyArray<{
        readonly bytes: number;
        readonly mediaType: string;
        readonly name: string;
        readonly placed: {
          readonly external: boolean;
          readonly name?: string;
          readonly path?: string;
        };
      }>;
    };
  "plugin.ui.contributions": {
    readonly digest: string;
    readonly plugins: ReadonlyArray<{
      readonly id: string;
      readonly kinds: ReadonlyArray<("fontCatalogs" | "captionStyles" | "commands" | "hooks" | "skills" | "prompts" | "roles" | "rubrics" | "analyzers" | "providers" | "codecBackends" | "matteProducers" | "audioProcessors" | "luts" | "effects" | "transitions" | "lottieTemplates" | "formatTemplates" | "exportPresets" | "qaProfiles" | "duckingRules" | "editPresets" | "ui.surfaces" | "ui.inspectors" | "ui.overlays" | "ui.railItems" | "ui.menus" | "ui.keybindings" | "ui.keymaps" | "ui.themes" | "ui.layouts" | "ui.panels" | "ui.handles" | "ui.tools" | "ui.overlays.clip" | "ui.editors" | "ui.surfaces.cards" | "agentProviders" | "slots" | "fileCommands" | "embedders") | "generators" | "settings" | "profiles" | "suggestions" | "workflows">;
      readonly ui: T.UiContributions;
      readonly version: string;
    }>;
    readonly skipped: ReadonlyArray<{
      readonly gesture?: "point" | "drag" | "rect" | "path" | "range" | "pick";
      readonly kind?: ("fontCatalogs" | "captionStyles" | "commands" | "hooks" | "skills" | "prompts" | "roles" | "rubrics" | "analyzers" | "providers" | "codecBackends" | "matteProducers" | "audioProcessors" | "luts" | "effects" | "transitions" | "lottieTemplates" | "formatTemplates" | "exportPresets" | "qaProfiles" | "duckingRules" | "editPresets" | "ui.surfaces" | "ui.inspectors" | "ui.overlays" | "ui.railItems" | "ui.menus" | "ui.keybindings" | "ui.keymaps" | "ui.themes" | "ui.layouts" | "ui.panels" | "ui.handles" | "ui.tools" | "ui.overlays.clip" | "ui.editors" | "ui.surfaces.cards" | "agentProviders" | "slots" | "fileCommands" | "embedders") | "generators" | "settings" | "profiles" | "suggestions" | "workflows";
      readonly layout?: string;
      readonly plugin: string;
      readonly reason: "kindUnsupported" | "UI_TOOL_GESTURE_UNSUPPORTED" | "surfaceAbsent";
      readonly surface: string;
      readonly tool?: string;
    }>;
  };
  "plugin.ui.render": {
    readonly actions?: ReadonlyArray<{
      readonly actionRef: string;
      readonly command: string;
      readonly inputs?: ReadonlyArray<string>;
      readonly items?: ReadonlyArray<number>;
      readonly pointer: string;
    }>;
    readonly documentJson?: string;
  };
  "plugin.ui.reveal": Record<string, never>;
  "plugin.ui.subscribe": | {
      readonly kind: "toast";
      readonly origin: "person" | "agent" | "other";
      readonly plugin: string;
      readonly projectId: string;
      readonly toast: string;
    }
  | {
      readonly args?: {
        readonly [key: string]: string | ReadonlyArray<string>;
      };
      readonly branch: string;
      readonly kind: "reveal";
      readonly mode: "open" | "suggest";
      readonly origin: "person" | "agent" | "other";
      readonly plugin: string;
      readonly projectId: string;
      readonly reveal: string;
      readonly surface: string;
    }
  | {
      readonly branch: string;
      readonly documentJson: string;
      readonly kind: "stateChanged";
      readonly plugin: string;
      readonly projectId: string;
      readonly surface: string;
    };
  "plugin.ui.subscribe.update": Record<string, never>;
  "plugin.ui.actions": {
    readonly actions: ReadonlyArray<{
      readonly actionRef: string;
      readonly command: string;
      readonly inputs?: ReadonlyArray<string>;
      readonly items?: ReadonlyArray<number>;
      readonly pointer: string;
    }>;
  };
  "plugin.ui.card": {
    readonly actions: ReadonlyArray<{
      readonly actionRef: string;
      readonly command: string;
      readonly inputs?: ReadonlyArray<string>;
      readonly items?: ReadonlyArray<number>;
      readonly pointer: string;
    }>;
    readonly command: string;
    readonly documentJson: string;
    readonly plugin: string;
  };
  "plugin.ui.act": unknown;
  "plugin.ui.confirm": unknown;
  "plugin.ui.edit.set": {
    readonly records: ReadonlyArray<{
      readonly plugin: string;
      readonly setAt: number;
      readonly setBy: string;
    }>;
  };
  "plugin.ui.edit.list": {
    readonly records: ReadonlyArray<{
      readonly plugin: string;
      readonly setAt: number;
      readonly setBy: string;
    }>;
  };
  "registry.list": {
    readonly registries: ReadonlyArray<{
      readonly advisoriesTotal: number;
      readonly freshness: string;
      readonly id: string;
      readonly kind: string;
      readonly lastRefreshAt?: number;
      readonly maxStaleDays: number;
      readonly path?: string;
      readonly pluginsTotal: number;
      readonly rootSha256: string;
      readonly staleDays?: number;
      readonly trusted: {
        readonly rootVersion: number;
        readonly snapshotVersion?: number;
        readonly targetsVersion?: number;
        readonly timestampVersion?: number;
      };
      readonly addedBy: string;
      readonly addedAt: number;
      readonly lastRefresh?: {
        readonly endedAt: number;
        readonly by: string;
        readonly byHuman: boolean;
        readonly ok: boolean;
        readonly code?: string;
      };
    }>;
    readonly problems: ReadonlyArray<{
      readonly code: string;
      readonly id: string;
      readonly message: string;
    }>;
  };
  "registry.status": {
    readonly advisoriesTotal: number;
    readonly freshness: string;
    readonly id: string;
    readonly kind: string;
    readonly lastRefreshAt?: number;
    readonly maxStaleDays: number;
    readonly path?: string;
    readonly pluginsTotal: number;
    readonly rootSha256: string;
    readonly staleDays?: number;
    readonly trusted: {
      readonly rootVersion: number;
      readonly snapshotVersion?: number;
      readonly targetsVersion?: number;
      readonly timestampVersion?: number;
    };
    readonly addedBy: string;
    readonly addedAt: number;
    readonly lastRefresh?: {
      readonly endedAt: number;
      readonly by: string;
      readonly byHuman: boolean;
      readonly ok: boolean;
      readonly code?: string;
    };
  };
  "registry.add": {
    readonly advisoriesTotal: number;
    readonly freshness: string;
    readonly id: string;
    readonly kind: string;
    readonly lastRefreshAt?: number;
    readonly maxStaleDays: number;
    readonly path?: string;
    readonly pluginsTotal: number;
    readonly rootSha256: string;
    readonly staleDays?: number;
    readonly trusted: {
      readonly rootVersion: number;
      readonly snapshotVersion?: number;
      readonly targetsVersion?: number;
      readonly timestampVersion?: number;
    };
    readonly addedBy: string;
    readonly addedAt: number;
    readonly lastRefresh?: {
      readonly endedAt: number;
      readonly by: string;
      readonly byHuman: boolean;
      readonly ok: boolean;
      readonly code?: string;
    };
  };
  "registry.remove": {
    readonly removed: boolean;
  };
  "registry.forget": {
    readonly forgotten: boolean;
  };
  "registry.refresh": {
    readonly byHuman: boolean;
    readonly results: ReadonlyArray<| {
        readonly id: string;
        readonly kind: "refreshed";
        readonly registryView: {
          readonly advisoriesTotal: number;
          readonly freshness: string;
          readonly id: string;
          readonly kind: string;
          readonly lastRefreshAt?: number;
          readonly maxStaleDays: number;
          readonly path?: string;
          readonly pluginsTotal: number;
          readonly rootSha256: string;
          readonly staleDays?: number;
          readonly trusted: {
            readonly rootVersion: number;
            readonly snapshotVersion?: number;
            readonly targetsVersion?: number;
            readonly timestampVersion?: number;
          };
          readonly addedBy: string;
          readonly addedAt: number;
          readonly lastRefresh?: {
            readonly endedAt: number;
            readonly by: string;
            readonly byHuman: boolean;
            readonly ok: boolean;
            readonly code?: string;
          };
        };
        readonly report: {
          readonly changed: boolean;
          readonly rootVersion: number;
          readonly rootsAdded: number;
          readonly snapshotVersion: number;
          readonly staleDays?: number;
          readonly targetsVersion: number;
          readonly timestampVersion: number;
          readonly warnings: ReadonlyArray<{
            readonly code: string;
            readonly details: {
              readonly [key: string]: unknown;
            };
            readonly message: string;
          }>;
        };
      }
    | {
        readonly id: string;
        readonly kind: "failed";
        readonly error: {
          readonly code: string;
          readonly message: string;
          readonly details?: {
            readonly [key: string]: unknown;
          };
          readonly fix?: string;
        };
      }>;
    readonly applied: {
      readonly revocations: ReadonlyArray<{
        readonly id: string;
        readonly version: string;
        readonly advisory: string;
      }>;
      readonly updates: ReadonlyArray<{
        readonly id: string;
        readonly from: string;
        readonly to: string;
      }>;
      readonly pending: ReadonlyArray<{
        readonly id: string;
        readonly from: string;
        readonly version: string;
        readonly registryId: string;
        readonly added: ReadonlyArray<| {
            readonly perm: "project:read";
          }
        | {
            readonly perm: "project:write";
          }
        | {
            readonly perm: "media:read";
          }
        | {
            readonly perm: "media:file";
          }
        | {
            readonly perm: "jobs:submit";
          }
        | {
            readonly perm: "gpu";
          }
        | {
            readonly origins: ReadonlyArray<string>;
            readonly perm: "net";
          }
        | {
            readonly mode: "brokered" | "raw";
            readonly names: ReadonlyArray<string>;
            readonly perm: "secrets";
          }
        | {
            readonly access: "read" | "readWrite";
            readonly perm: "fs";
            readonly scope: "pluginData";
          }
        | {
            readonly hooks: ReadonlyArray<string>;
            readonly perm: "hooks:observe";
          }
        | {
            readonly hooks: ReadonlyArray<string>;
            readonly perm: "hooks:modify";
          }>;
        readonly widened: ReadonlyArray<{
          readonly granted: | {
              readonly perm: "project:read";
            }
          | {
              readonly perm: "project:write";
            }
          | {
              readonly perm: "media:read";
            }
          | {
              readonly perm: "media:file";
            }
          | {
              readonly perm: "jobs:submit";
            }
          | {
              readonly perm: "gpu";
            }
          | {
              readonly origins: ReadonlyArray<string>;
              readonly perm: "net";
            }
          | {
              readonly mode: "brokered" | "raw";
              readonly names: ReadonlyArray<string>;
              readonly perm: "secrets";
            }
          | {
              readonly access: "read" | "readWrite";
              readonly perm: "fs";
              readonly scope: "pluginData";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:observe";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:modify";
            };
          readonly asked: | {
              readonly perm: "project:read";
            }
          | {
              readonly perm: "project:write";
            }
          | {
              readonly perm: "media:read";
            }
          | {
              readonly perm: "media:file";
            }
          | {
              readonly perm: "jobs:submit";
            }
          | {
              readonly perm: "gpu";
            }
          | {
              readonly origins: ReadonlyArray<string>;
              readonly perm: "net";
            }
          | {
              readonly mode: "brokered" | "raw";
              readonly names: ReadonlyArray<string>;
              readonly perm: "secrets";
            }
          | {
              readonly access: "read" | "readWrite";
              readonly perm: "fs";
              readonly scope: "pluginData";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:observe";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:modify";
            };
        }>;
        readonly riskUp: boolean;
        readonly foundAt: number;
      }>;
    };
  };
  "plugin.list": {
    readonly plugins: ReadonlyArray<{
      readonly id: string;
      readonly version: string;
      readonly source: "bundled" | "registry" | "dev";
      readonly registryId?: string | null;
      readonly kind: "content" | "code";
      readonly enabled: boolean;
      readonly state: "active" | "disabled" | "revoked" | "crashLoop";
      readonly autoUpdate: boolean;
      readonly installedBy: string;
      readonly installedAt: number;
      readonly registryStaleDays?: number | null;
      readonly problem?: string | null;
      readonly confined?: boolean | null;
      readonly agentsUnasked?: boolean | null;
      readonly disabledBy?: ("person" | "advisory" | "storeMissing") | null;
      readonly problems?: | ReadonlyArray<{
          readonly code: "PLUGIN_CRASH_LOOP";
          readonly projectId?: string | null;
          readonly libraryId?: string | null;
          readonly startedAt: number;
        }>
      | null;
      readonly pendingUpdate?: | {
          readonly version: string;
          readonly registryId: string;
          readonly added: ReadonlyArray<| {
              readonly perm: "project:read";
            }
          | {
              readonly perm: "project:write";
            }
          | {
              readonly perm: "media:read";
            }
          | {
              readonly perm: "media:file";
            }
          | {
              readonly perm: "jobs:submit";
            }
          | {
              readonly perm: "gpu";
            }
          | {
              readonly origins: ReadonlyArray<string>;
              readonly perm: "net";
            }
          | {
              readonly mode: "brokered" | "raw";
              readonly names: ReadonlyArray<string>;
              readonly perm: "secrets";
            }
          | {
              readonly access: "read" | "readWrite";
              readonly perm: "fs";
              readonly scope: "pluginData";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:observe";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:modify";
            }>;
          readonly widened: ReadonlyArray<{
            readonly granted: | {
                readonly perm: "project:read";
              }
            | {
                readonly perm: "project:write";
              }
            | {
                readonly perm: "media:read";
              }
            | {
                readonly perm: "media:file";
              }
            | {
                readonly perm: "jobs:submit";
              }
            | {
                readonly perm: "gpu";
              }
            | {
                readonly origins: ReadonlyArray<string>;
                readonly perm: "net";
              }
            | {
                readonly mode: "brokered" | "raw";
                readonly names: ReadonlyArray<string>;
                readonly perm: "secrets";
              }
            | {
                readonly access: "read" | "readWrite";
                readonly perm: "fs";
                readonly scope: "pluginData";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:observe";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:modify";
              };
            readonly asked: | {
                readonly perm: "project:read";
              }
            | {
                readonly perm: "project:write";
              }
            | {
                readonly perm: "media:read";
              }
            | {
                readonly perm: "media:file";
              }
            | {
                readonly perm: "jobs:submit";
              }
            | {
                readonly perm: "gpu";
              }
            | {
                readonly origins: ReadonlyArray<string>;
                readonly perm: "net";
              }
            | {
                readonly mode: "brokered" | "raw";
                readonly names: ReadonlyArray<string>;
                readonly perm: "secrets";
              }
            | {
                readonly access: "read" | "readWrite";
                readonly perm: "fs";
                readonly scope: "pluginData";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:observe";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:modify";
              };
          }>;
          readonly riskUp: boolean;
          readonly foundAt: number;
        }
      | null;
    }>;
    readonly bundled?: | {
        readonly integrity: "hashesOnly" | "signed";
        readonly plugins: ReadonlyArray<{
          readonly id: string;
          readonly version: string;
          readonly ok: boolean;
          readonly code?: string | null;
          readonly asksMore?: | {
              readonly from: string;
              readonly added: ReadonlyArray<| {
                  readonly perm: "project:read";
                }
              | {
                  readonly perm: "project:write";
                }
              | {
                  readonly perm: "media:read";
                }
              | {
                  readonly perm: "media:file";
                }
              | {
                  readonly perm: "jobs:submit";
                }
              | {
                  readonly perm: "gpu";
                }
              | {
                  readonly origins: ReadonlyArray<string>;
                  readonly perm: "net";
                }
              | {
                  readonly mode: "brokered" | "raw";
                  readonly names: ReadonlyArray<string>;
                  readonly perm: "secrets";
                }
              | {
                  readonly access: "read" | "readWrite";
                  readonly perm: "fs";
                  readonly scope: "pluginData";
                }
              | {
                  readonly hooks: ReadonlyArray<string>;
                  readonly perm: "hooks:observe";
                }
              | {
                  readonly hooks: ReadonlyArray<string>;
                  readonly perm: "hooks:modify";
                }>;
              readonly widened: ReadonlyArray<{
                readonly granted: | {
                    readonly perm: "project:read";
                  }
                | {
                    readonly perm: "project:write";
                  }
                | {
                    readonly perm: "media:read";
                  }
                | {
                    readonly perm: "media:file";
                  }
                | {
                    readonly perm: "jobs:submit";
                  }
                | {
                    readonly perm: "gpu";
                  }
                | {
                    readonly origins: ReadonlyArray<string>;
                    readonly perm: "net";
                  }
                | {
                    readonly mode: "brokered" | "raw";
                    readonly names: ReadonlyArray<string>;
                    readonly perm: "secrets";
                  }
                | {
                    readonly access: "read" | "readWrite";
                    readonly perm: "fs";
                    readonly scope: "pluginData";
                  }
                | {
                    readonly hooks: ReadonlyArray<string>;
                    readonly perm: "hooks:observe";
                  }
                | {
                    readonly hooks: ReadonlyArray<string>;
                    readonly perm: "hooks:modify";
                  };
                readonly asked: | {
                    readonly perm: "project:read";
                  }
                | {
                    readonly perm: "project:write";
                  }
                | {
                    readonly perm: "media:read";
                  }
                | {
                    readonly perm: "media:file";
                  }
                | {
                    readonly perm: "jobs:submit";
                  }
                | {
                    readonly perm: "gpu";
                  }
                | {
                    readonly origins: ReadonlyArray<string>;
                    readonly perm: "net";
                  }
                | {
                    readonly mode: "brokered" | "raw";
                    readonly names: ReadonlyArray<string>;
                    readonly perm: "secrets";
                  }
                | {
                    readonly access: "read" | "readWrite";
                    readonly perm: "fs";
                    readonly scope: "pluginData";
                  }
                | {
                    readonly hooks: ReadonlyArray<string>;
                    readonly perm: "hooks:observe";
                  }
                | {
                    readonly hooks: ReadonlyArray<string>;
                    readonly perm: "hooks:modify";
                  };
              }>;
              readonly riskUp: boolean;
            }
          | null;
        }>;
      }
    | null;
    readonly problems?: | ReadonlyArray<{
        readonly id: string;
        readonly version: string;
        readonly reason: "storeMissing" | "contentInvalid" | "fontCatalogRejected";
        readonly code?: string | null;
      }>
    | null;
  };
  "plugin.search": ReadonlyArray<{
    readonly id: string;
    readonly incompatible?: {
      readonly host: string;
      readonly missing?: ReadonlyArray<string>;
      readonly wanted: string;
    };
    readonly kind: ("content" | "code") | string;
    readonly latest: string;
    readonly license: string;
    readonly needsNewerHost?: {
      readonly keys: ReadonlyArray<string>;
    };
    readonly nodeExcluded?: {
      readonly node: string;
      readonly wanted: string;
    };
    readonly platformExcluded?: {
      readonly platform: "darwin-arm64" | "darwin-x64" | "linux-x64" | "linux-arm64" | "win32-x64" | "win32-arm64";
      readonly platforms: ReadonlyArray<("darwin-arm64" | "darwin-x64" | "linux-x64" | "linux-arm64" | "win32-x64" | "win32-arm64") | string>;
    };
    readonly registryId: string;
    readonly versions: ReadonlyArray<string>;
  }>;
  "plugin.info": {
    readonly id: string;
    readonly installed?: {
      readonly id: string;
      readonly version: string;
      readonly source: "bundled" | "registry" | "dev";
      readonly registryId?: string | undefined;
      readonly kind: "content" | "code";
      readonly enabled: boolean;
      readonly state: "active" | "disabled" | "revoked" | "crashLoop";
      readonly autoUpdate: boolean;
      readonly installedBy: string;
      readonly installedAt: number;
      readonly registryStaleDays?: number | undefined;
      readonly problem?: string | undefined;
      readonly confined?: boolean | undefined;
      readonly agentsUnasked?: boolean | undefined;
      readonly disabledBy?: ("person" | "advisory" | "storeMissing") | undefined;
      readonly problems?: | ReadonlyArray<{
          readonly code: "PLUGIN_CRASH_LOOP";
          readonly projectId?: string | undefined;
          readonly libraryId?: string | undefined;
          readonly startedAt: number;
        }>
      | undefined;
      readonly pendingUpdate?: | {
          readonly version: string;
          readonly registryId: string;
          readonly added: ReadonlyArray<| {
              readonly perm: "project:read";
            }
          | {
              readonly perm: "project:write";
            }
          | {
              readonly perm: "media:read";
            }
          | {
              readonly perm: "media:file";
            }
          | {
              readonly perm: "jobs:submit";
            }
          | {
              readonly perm: "gpu";
            }
          | {
              readonly origins: ReadonlyArray<string>;
              readonly perm: "net";
            }
          | {
              readonly mode: "brokered" | "raw";
              readonly names: ReadonlyArray<string>;
              readonly perm: "secrets";
            }
          | {
              readonly access: "read" | "readWrite";
              readonly perm: "fs";
              readonly scope: "pluginData";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:observe";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:modify";
            }>;
          readonly widened: ReadonlyArray<{
            readonly granted: | {
                readonly perm: "project:read";
              }
            | {
                readonly perm: "project:write";
              }
            | {
                readonly perm: "media:read";
              }
            | {
                readonly perm: "media:file";
              }
            | {
                readonly perm: "jobs:submit";
              }
            | {
                readonly perm: "gpu";
              }
            | {
                readonly origins: ReadonlyArray<string>;
                readonly perm: "net";
              }
            | {
                readonly mode: "brokered" | "raw";
                readonly names: ReadonlyArray<string>;
                readonly perm: "secrets";
              }
            | {
                readonly access: "read" | "readWrite";
                readonly perm: "fs";
                readonly scope: "pluginData";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:observe";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:modify";
              };
            readonly asked: | {
                readonly perm: "project:read";
              }
            | {
                readonly perm: "project:write";
              }
            | {
                readonly perm: "media:read";
              }
            | {
                readonly perm: "media:file";
              }
            | {
                readonly perm: "jobs:submit";
              }
            | {
                readonly perm: "gpu";
              }
            | {
                readonly origins: ReadonlyArray<string>;
                readonly perm: "net";
              }
            | {
                readonly mode: "brokered" | "raw";
                readonly names: ReadonlyArray<string>;
                readonly perm: "secrets";
              }
            | {
                readonly access: "read" | "readWrite";
                readonly perm: "fs";
                readonly scope: "pluginData";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:observe";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:modify";
              };
          }>;
          readonly riskUp: boolean;
          readonly foundAt: number;
        }
      | undefined;
    };
    readonly registries: ReadonlyArray<{
      readonly advisories: ReadonlyArray<{
        readonly action: "warn" | "disable";
        readonly id: string;
        readonly plugin: string;
        readonly severity: "low" | "medium" | "high" | "critical";
        readonly signedBy: string;
        readonly summary: string;
        readonly url?: string;
        readonly versionRange: string;
      }>;
      readonly id: string;
      readonly registryId: string;
      readonly versions: ReadonlyArray<{
        readonly bytesUnpacked: number;
        readonly hostApi: string;
        readonly kind: ("content" | "code") | string;
        readonly length: number;
        readonly license: string;
        readonly manifestSha256: string;
        readonly needsNewerHost?: {
          readonly keys: ReadonlyArray<string>;
        };
        readonly node?: string;
        readonly permissionsDigest: string;
        readonly platforms: ReadonlyArray<("darwin-arm64" | "darwin-x64" | "linux-x64" | "linux-arm64" | "win32-x64" | "win32-arm64") | string>;
        readonly requires?: ReadonlyArray<string>;
        readonly sha256: string;
        readonly target: string;
        readonly version: string;
        readonly yanked: boolean;
      }>;
    }>;
  };
  "plugin.content.get": | {
      readonly id: string;
      readonly version: string;
      readonly kind: "captionStyle";
      readonly name: string;
      readonly title?: string | null;
      readonly captionStyle: {
        readonly [key: string]: unknown;
      };
    }
  | {
      readonly id: string;
      readonly version: string;
      readonly kind: "formatTemplate";
      readonly name: string;
      readonly ref: string;
      readonly formatTemplate: {
        readonly [key: string]: unknown;
      };
    };
  "plugin.plan": unknown;
  "plugin.discard": {
    readonly discarded: boolean;
  };
  "plugin.install": {
    readonly action: "install" | "update" | "downgrade";
    readonly installed: {
      readonly id: string;
      readonly version: string;
      readonly source: "bundled" | "registry" | "dev";
      readonly registryId?: string | null;
      readonly kind: "content" | "code";
      readonly enabled: boolean;
      readonly state: "active" | "disabled" | "revoked" | "crashLoop";
      readonly autoUpdate: boolean;
      readonly installedBy: string;
      readonly installedAt: number;
      readonly registryStaleDays?: number | null;
      readonly problem?: string | null;
      readonly confined?: boolean | null;
      readonly agentsUnasked?: boolean | null;
      readonly disabledBy?: ("person" | "advisory" | "storeMissing") | null;
      readonly problems?: | ReadonlyArray<{
          readonly code: "PLUGIN_CRASH_LOOP";
          readonly projectId?: string | null;
          readonly libraryId?: string | null;
          readonly startedAt: number;
        }>
      | null;
      readonly pendingUpdate?: | {
          readonly version: string;
          readonly registryId: string;
          readonly added: ReadonlyArray<| {
              readonly perm: "project:read";
            }
          | {
              readonly perm: "project:write";
            }
          | {
              readonly perm: "media:read";
            }
          | {
              readonly perm: "media:file";
            }
          | {
              readonly perm: "jobs:submit";
            }
          | {
              readonly perm: "gpu";
            }
          | {
              readonly origins: ReadonlyArray<string>;
              readonly perm: "net";
            }
          | {
              readonly mode: "brokered" | "raw";
              readonly names: ReadonlyArray<string>;
              readonly perm: "secrets";
            }
          | {
              readonly access: "read" | "readWrite";
              readonly perm: "fs";
              readonly scope: "pluginData";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:observe";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:modify";
            }>;
          readonly widened: ReadonlyArray<{
            readonly granted: | {
                readonly perm: "project:read";
              }
            | {
                readonly perm: "project:write";
              }
            | {
                readonly perm: "media:read";
              }
            | {
                readonly perm: "media:file";
              }
            | {
                readonly perm: "jobs:submit";
              }
            | {
                readonly perm: "gpu";
              }
            | {
                readonly origins: ReadonlyArray<string>;
                readonly perm: "net";
              }
            | {
                readonly mode: "brokered" | "raw";
                readonly names: ReadonlyArray<string>;
                readonly perm: "secrets";
              }
            | {
                readonly access: "read" | "readWrite";
                readonly perm: "fs";
                readonly scope: "pluginData";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:observe";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:modify";
              };
            readonly asked: | {
                readonly perm: "project:read";
              }
            | {
                readonly perm: "project:write";
              }
            | {
                readonly perm: "media:read";
              }
            | {
                readonly perm: "media:file";
              }
            | {
                readonly perm: "jobs:submit";
              }
            | {
                readonly perm: "gpu";
              }
            | {
                readonly origins: ReadonlyArray<string>;
                readonly perm: "net";
              }
            | {
                readonly mode: "brokered" | "raw";
                readonly names: ReadonlyArray<string>;
                readonly perm: "secrets";
              }
            | {
                readonly access: "read" | "readWrite";
                readonly perm: "fs";
                readonly scope: "pluginData";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:observe";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:modify";
              };
          }>;
          readonly riskUp: boolean;
          readonly foundAt: number;
        }
      | null;
    };
  };
  "plugin.remove": {
    readonly removed: boolean;
  };
  "plugin.enable": {
    readonly installed: {
      readonly id: string;
      readonly version: string;
      readonly source: "bundled" | "registry" | "dev";
      readonly registryId?: string | null;
      readonly kind: "content" | "code";
      readonly enabled: boolean;
      readonly state: "active" | "disabled" | "revoked" | "crashLoop";
      readonly autoUpdate: boolean;
      readonly installedBy: string;
      readonly installedAt: number;
      readonly registryStaleDays?: number | null;
      readonly problem?: string | null;
      readonly confined?: boolean | null;
      readonly agentsUnasked?: boolean | null;
      readonly disabledBy?: ("person" | "advisory" | "storeMissing") | null;
      readonly problems?: | ReadonlyArray<{
          readonly code: "PLUGIN_CRASH_LOOP";
          readonly projectId?: string | null;
          readonly libraryId?: string | null;
          readonly startedAt: number;
        }>
      | null;
      readonly pendingUpdate?: | {
          readonly version: string;
          readonly registryId: string;
          readonly added: ReadonlyArray<| {
              readonly perm: "project:read";
            }
          | {
              readonly perm: "project:write";
            }
          | {
              readonly perm: "media:read";
            }
          | {
              readonly perm: "media:file";
            }
          | {
              readonly perm: "jobs:submit";
            }
          | {
              readonly perm: "gpu";
            }
          | {
              readonly origins: ReadonlyArray<string>;
              readonly perm: "net";
            }
          | {
              readonly mode: "brokered" | "raw";
              readonly names: ReadonlyArray<string>;
              readonly perm: "secrets";
            }
          | {
              readonly access: "read" | "readWrite";
              readonly perm: "fs";
              readonly scope: "pluginData";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:observe";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:modify";
            }>;
          readonly widened: ReadonlyArray<{
            readonly granted: | {
                readonly perm: "project:read";
              }
            | {
                readonly perm: "project:write";
              }
            | {
                readonly perm: "media:read";
              }
            | {
                readonly perm: "media:file";
              }
            | {
                readonly perm: "jobs:submit";
              }
            | {
                readonly perm: "gpu";
              }
            | {
                readonly origins: ReadonlyArray<string>;
                readonly perm: "net";
              }
            | {
                readonly mode: "brokered" | "raw";
                readonly names: ReadonlyArray<string>;
                readonly perm: "secrets";
              }
            | {
                readonly access: "read" | "readWrite";
                readonly perm: "fs";
                readonly scope: "pluginData";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:observe";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:modify";
              };
            readonly asked: | {
                readonly perm: "project:read";
              }
            | {
                readonly perm: "project:write";
              }
            | {
                readonly perm: "media:read";
              }
            | {
                readonly perm: "media:file";
              }
            | {
                readonly perm: "jobs:submit";
              }
            | {
                readonly perm: "gpu";
              }
            | {
                readonly origins: ReadonlyArray<string>;
                readonly perm: "net";
              }
            | {
                readonly mode: "brokered" | "raw";
                readonly names: ReadonlyArray<string>;
                readonly perm: "secrets";
              }
            | {
                readonly access: "read" | "readWrite";
                readonly perm: "fs";
                readonly scope: "pluginData";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:observe";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:modify";
              };
          }>;
          readonly riskUp: boolean;
          readonly foundAt: number;
        }
      | null;
    };
  };
  "plugin.disable": {
    readonly installed: {
      readonly id: string;
      readonly version: string;
      readonly source: "bundled" | "registry" | "dev";
      readonly registryId?: string | null;
      readonly kind: "content" | "code";
      readonly enabled: boolean;
      readonly state: "active" | "disabled" | "revoked" | "crashLoop";
      readonly autoUpdate: boolean;
      readonly installedBy: string;
      readonly installedAt: number;
      readonly registryStaleDays?: number | null;
      readonly problem?: string | null;
      readonly confined?: boolean | null;
      readonly agentsUnasked?: boolean | null;
      readonly disabledBy?: ("person" | "advisory" | "storeMissing") | null;
      readonly problems?: | ReadonlyArray<{
          readonly code: "PLUGIN_CRASH_LOOP";
          readonly projectId?: string | null;
          readonly libraryId?: string | null;
          readonly startedAt: number;
        }>
      | null;
      readonly pendingUpdate?: | {
          readonly version: string;
          readonly registryId: string;
          readonly added: ReadonlyArray<| {
              readonly perm: "project:read";
            }
          | {
              readonly perm: "project:write";
            }
          | {
              readonly perm: "media:read";
            }
          | {
              readonly perm: "media:file";
            }
          | {
              readonly perm: "jobs:submit";
            }
          | {
              readonly perm: "gpu";
            }
          | {
              readonly origins: ReadonlyArray<string>;
              readonly perm: "net";
            }
          | {
              readonly mode: "brokered" | "raw";
              readonly names: ReadonlyArray<string>;
              readonly perm: "secrets";
            }
          | {
              readonly access: "read" | "readWrite";
              readonly perm: "fs";
              readonly scope: "pluginData";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:observe";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:modify";
            }>;
          readonly widened: ReadonlyArray<{
            readonly granted: | {
                readonly perm: "project:read";
              }
            | {
                readonly perm: "project:write";
              }
            | {
                readonly perm: "media:read";
              }
            | {
                readonly perm: "media:file";
              }
            | {
                readonly perm: "jobs:submit";
              }
            | {
                readonly perm: "gpu";
              }
            | {
                readonly origins: ReadonlyArray<string>;
                readonly perm: "net";
              }
            | {
                readonly mode: "brokered" | "raw";
                readonly names: ReadonlyArray<string>;
                readonly perm: "secrets";
              }
            | {
                readonly access: "read" | "readWrite";
                readonly perm: "fs";
                readonly scope: "pluginData";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:observe";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:modify";
              };
            readonly asked: | {
                readonly perm: "project:read";
              }
            | {
                readonly perm: "project:write";
              }
            | {
                readonly perm: "media:read";
              }
            | {
                readonly perm: "media:file";
              }
            | {
                readonly perm: "jobs:submit";
              }
            | {
                readonly perm: "gpu";
              }
            | {
                readonly origins: ReadonlyArray<string>;
                readonly perm: "net";
              }
            | {
                readonly mode: "brokered" | "raw";
                readonly names: ReadonlyArray<string>;
                readonly perm: "secrets";
              }
            | {
                readonly access: "read" | "readWrite";
                readonly perm: "fs";
                readonly scope: "pluginData";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:observe";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:modify";
              };
          }>;
          readonly riskUp: boolean;
          readonly foundAt: number;
        }
      | null;
    };
  };
  "plugin.agents.set": {
    readonly installed: {
      readonly id: string;
      readonly version: string;
      readonly source: "bundled" | "registry" | "dev";
      readonly registryId?: string | null;
      readonly kind: "content" | "code";
      readonly enabled: boolean;
      readonly state: "active" | "disabled" | "revoked" | "crashLoop";
      readonly autoUpdate: boolean;
      readonly installedBy: string;
      readonly installedAt: number;
      readonly registryStaleDays?: number | null;
      readonly problem?: string | null;
      readonly confined?: boolean | null;
      readonly agentsUnasked?: boolean | null;
      readonly disabledBy?: ("person" | "advisory" | "storeMissing") | null;
      readonly problems?: | ReadonlyArray<{
          readonly code: "PLUGIN_CRASH_LOOP";
          readonly projectId?: string | null;
          readonly libraryId?: string | null;
          readonly startedAt: number;
        }>
      | null;
      readonly pendingUpdate?: | {
          readonly version: string;
          readonly registryId: string;
          readonly added: ReadonlyArray<| {
              readonly perm: "project:read";
            }
          | {
              readonly perm: "project:write";
            }
          | {
              readonly perm: "media:read";
            }
          | {
              readonly perm: "media:file";
            }
          | {
              readonly perm: "jobs:submit";
            }
          | {
              readonly perm: "gpu";
            }
          | {
              readonly origins: ReadonlyArray<string>;
              readonly perm: "net";
            }
          | {
              readonly mode: "brokered" | "raw";
              readonly names: ReadonlyArray<string>;
              readonly perm: "secrets";
            }
          | {
              readonly access: "read" | "readWrite";
              readonly perm: "fs";
              readonly scope: "pluginData";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:observe";
            }
          | {
              readonly hooks: ReadonlyArray<string>;
              readonly perm: "hooks:modify";
            }>;
          readonly widened: ReadonlyArray<{
            readonly granted: | {
                readonly perm: "project:read";
              }
            | {
                readonly perm: "project:write";
              }
            | {
                readonly perm: "media:read";
              }
            | {
                readonly perm: "media:file";
              }
            | {
                readonly perm: "jobs:submit";
              }
            | {
                readonly perm: "gpu";
              }
            | {
                readonly origins: ReadonlyArray<string>;
                readonly perm: "net";
              }
            | {
                readonly mode: "brokered" | "raw";
                readonly names: ReadonlyArray<string>;
                readonly perm: "secrets";
              }
            | {
                readonly access: "read" | "readWrite";
                readonly perm: "fs";
                readonly scope: "pluginData";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:observe";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:modify";
              };
            readonly asked: | {
                readonly perm: "project:read";
              }
            | {
                readonly perm: "project:write";
              }
            | {
                readonly perm: "media:read";
              }
            | {
                readonly perm: "media:file";
              }
            | {
                readonly perm: "jobs:submit";
              }
            | {
                readonly perm: "gpu";
              }
            | {
                readonly origins: ReadonlyArray<string>;
                readonly perm: "net";
              }
            | {
                readonly mode: "brokered" | "raw";
                readonly names: ReadonlyArray<string>;
                readonly perm: "secrets";
              }
            | {
                readonly access: "read" | "readWrite";
                readonly perm: "fs";
                readonly scope: "pluginData";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:observe";
              }
            | {
                readonly hooks: ReadonlyArray<string>;
                readonly perm: "hooks:modify";
              };
          }>;
          readonly riskUp: boolean;
          readonly foundAt: number;
        }
      | null;
    };
  };
  "plugin.suggest": {
    readonly suggestionId: string;
  };
  "plugin.commands": {
    readonly commands: ReadonlyArray<{
      readonly aliases?: ReadonlyArray<{
        readonly name: string;
        readonly state: "live" | "retired";
      }>;
      readonly args: {
        readonly [key: string]: unknown;
      };
      readonly command: string;
      readonly name: string;
      readonly plugin: string;
      readonly timeoutS: number;
      readonly title: string;
      readonly writes: boolean;
    }>;
    readonly digest: string;
  };
  "plugin.command.run": unknown;
  "plugin.project.set": {
    readonly projectId: string;
    readonly pluginProject: {
      readonly id: string;
      readonly offered: boolean;
      readonly narrowedBy: ReadonlyArray<{
        readonly by: "server" | "managed" | "profile" | "projectFile" | "person";
        readonly profileId?: string;
        readonly kind?: string;
      }>;
      readonly person?: {
        readonly enabled: boolean;
        readonly setBy: string;
        readonly setAt: number;
      };
      readonly blockingHooks?: true;
    };
  };
  "plugin.project.list": {
    readonly projectId: string;
    readonly plugins: ReadonlyArray<{
      readonly id: string;
      readonly offered: boolean;
      readonly narrowedBy: ReadonlyArray<{
        readonly by: "server" | "managed" | "profile" | "projectFile" | "person";
        readonly profileId?: string;
        readonly kind?: string;
      }>;
      readonly person?: {
        readonly enabled: boolean;
        readonly setBy: string;
        readonly setAt: number;
      };
      readonly blockingHooks?: true;
    }>;
  };
  "presence.subscribe": | {
      readonly type: "state";
      readonly sender: {
        readonly kind: string;
        readonly id: string;
        readonly subjectId?: string;
        readonly session?: string;
      };
      readonly connection: string;
      readonly branch: string;
      readonly age: number;
      readonly presence: {
        readonly seen?: {
          readonly generation: {
            readonly incarnation: string;
            readonly n: number;
          };
          readonly rev: number;
        };
        readonly timeline?: string;
        readonly playhead?: {
          readonly time: string;
          readonly speed?: number;
        };
        readonly selection?: ReadonlyArray<{
          readonly kind: string;
          readonly id: string;
        }>;
        readonly selectionTotal?: number;
        readonly focus?: {
          readonly items?: ReadonlyArray<string>;
          readonly timeline?: string;
        };
        readonly drag?: {
          readonly branch: string;
          readonly ops: ReadonlyArray<T.Op>;
        };
      };
    }
  | {
      readonly type: "left";
      readonly sender: {
        readonly kind: string;
        readonly id: string;
        readonly subjectId?: string;
        readonly session?: string;
      };
      readonly connection: string;
    }
  | {
      readonly type: string;
    } & {
      readonly [key: string]: unknown;
    };
  "presence.update": {
    readonly accepted: boolean;
    readonly reason?: string;
  };
  "project.create": {
    readonly projectId: string;
    readonly rev: number;
  };
  "project.open": {
    readonly projectId: string;
    readonly rev: number;
  };
  "project.list": {
    readonly projects: ReadonlyArray<{
      readonly projectId: string;
      readonly name?: string | null;
      readonly open: boolean;
      readonly available: boolean;
      readonly lastOpenedAt: number;
      readonly dir?: string | null;
      readonly poster?: string | null;
      readonly duration?: string | null;
    }>;
  };
  "project.close": {
    readonly closed: boolean;
  };
  "tx.commit": T.CommitAnswer;
  "snapshot.get": {
    readonly rev: number;
    readonly project: {
      readonly [key: string]: unknown;
    };
    readonly generation: {
      readonly incarnation: string;
      readonly n: number;
    };
  };
  "ops.subscribe": T.CommittedTx;
  "patches.subscribe": T.PatchRecord;
  "project.status": {
    readonly autoRefreshed?: ReadonlyArray<{
      readonly asset: string;
      readonly branch: string;
      readonly refreshedAt: number;
      readonly txId: string;
    }>;
    readonly beat: {
      readonly ageServerMs?: number | null;
      readonly check?: string | null;
    };
    readonly branches: ReadonlyArray<{
      readonly branch: string;
      readonly exportedThrough: number;
      readonly forkSeq: number;
      readonly head: number;
      readonly name: string;
      readonly parent?: string | null;
      readonly readOnly?: {
        readonly reason: ("LEASE_HELD" | "LEASE_LOST" | "CHAIN_FORK" | "CONFLICT_COPY" | "NEWER_FORMAT" | "OLD_LAYOUT" | "IMPORT_ERROR" | "CATCHING_UP" | "DISCONNECTED") | "REMOTE_OWNER";
        readonly scope: string;
      };
      readonly rewinds: number;
      readonly state: "active" | "archived" | "merged";
    }>;
    readonly busy?: | {
        readonly operation: string;
        readonly sinceMs: number;
      }
    | null;
    readonly compaction: {
      readonly lastError?: string | null;
      readonly lastRunMs?: number | null;
      readonly pending: ReadonlyArray<{
        readonly branch?: string | null;
        readonly graceEndsMs?: number | null;
        readonly manifest: string;
        readonly reason?: string | null;
        readonly state: string;
        readonly writerId?: string | null;
      }>;
    };
    readonly exportError?: | {
        readonly class?: string;
        readonly code: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly message: string;
      }
    | null;
    readonly fonts?: {
      readonly failed: ReadonlyArray<{
        readonly key: string;
        readonly reason: string;
        readonly retryAt: number;
        readonly sha256: string;
      }>;
      readonly fetching: ReadonlyArray<{
        readonly bytes: number;
        readonly key: string;
        readonly sha256: string;
        readonly total: number;
      }>;
      readonly missing: ReadonlyArray<{
        readonly key: string;
        readonly reason: string;
        readonly sha256: string;
      }>;
    };
    readonly foreign: ReadonlyArray<string>;
    readonly importError?: | {
        readonly class?: string;
        readonly code: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly message: string;
      }
    | null;
    readonly incarnation: string;
    readonly lastExportMs?: number | null;
    readonly leases: {
      readonly [key: string]: | {
          readonly epoch: number;
          readonly state: "held";
        }
      | {
          readonly ageServerMs?: number | null;
          readonly epoch: number;
          readonly holder: string;
          readonly state: "heldElsewhere";
        }
      | {
          readonly epoch: number;
          readonly holder: string;
          readonly state: "stale";
        }
      | {
          readonly reason: string;
          readonly state: "lost";
        };
    };
    readonly pending: ReadonlyArray<string>;
    readonly projectId: string;
    readonly quarantine: {
      readonly count: number;
      readonly origins: ReadonlyArray<string>;
      readonly reasons: {
        readonly [key: string]: number;
      };
    };
    readonly readOnly?: | {
        readonly fix: string;
        readonly reason: ("LEASE_HELD" | "LEASE_LOST" | "CHAIN_FORK" | "CONFLICT_COPY" | "NEWER_FORMAT" | "OLD_LAYOUT" | "IMPORT_ERROR" | "CATCHING_UP" | "DISCONNECTED") | "REMOTE_OWNER";
      }
    | null;
    readonly relays?: {
      readonly [key: string]: string;
    };
    readonly storage: "local" | "network" | "sync:dropbox" | "sync:syncthing" | "sync:icloud" | "sync:onedrive" | "sync:googledrive" | "sync:unknown";
    readonly storageWarning?: string | null;
    readonly unknownBranches: ReadonlyArray<string>;
    readonly waiting: ReadonlyArray<string>;
    readonly warnings: ReadonlyArray<{
      readonly code: string;
      readonly details?: {
        readonly [key: string]: unknown;
      };
      readonly fix?: string;
      readonly message: string;
    }>;
  };
  "project.takeover": {
    readonly autoRefreshed?: ReadonlyArray<{
      readonly asset: string;
      readonly branch: string;
      readonly refreshedAt: number;
      readonly txId: string;
    }>;
    readonly beat: {
      readonly ageServerMs?: number | null;
      readonly check?: string | null;
    };
    readonly branches: ReadonlyArray<{
      readonly branch: string;
      readonly exportedThrough: number;
      readonly forkSeq: number;
      readonly head: number;
      readonly name: string;
      readonly parent?: string | null;
      readonly readOnly?: {
        readonly reason: ("LEASE_HELD" | "LEASE_LOST" | "CHAIN_FORK" | "CONFLICT_COPY" | "NEWER_FORMAT" | "OLD_LAYOUT" | "IMPORT_ERROR" | "CATCHING_UP" | "DISCONNECTED") | "REMOTE_OWNER";
        readonly scope: string;
      };
      readonly rewinds: number;
      readonly state: "active" | "archived" | "merged";
    }>;
    readonly busy?: | {
        readonly operation: string;
        readonly sinceMs: number;
      }
    | null;
    readonly compaction: {
      readonly lastError?: string | null;
      readonly lastRunMs?: number | null;
      readonly pending: ReadonlyArray<{
        readonly branch?: string | null;
        readonly graceEndsMs?: number | null;
        readonly manifest: string;
        readonly reason?: string | null;
        readonly state: string;
        readonly writerId?: string | null;
      }>;
    };
    readonly exportError?: | {
        readonly class?: string;
        readonly code: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly message: string;
      }
    | null;
    readonly fonts?: {
      readonly failed: ReadonlyArray<{
        readonly key: string;
        readonly reason: string;
        readonly retryAt: number;
        readonly sha256: string;
      }>;
      readonly fetching: ReadonlyArray<{
        readonly bytes: number;
        readonly key: string;
        readonly sha256: string;
        readonly total: number;
      }>;
      readonly missing: ReadonlyArray<{
        readonly key: string;
        readonly reason: string;
        readonly sha256: string;
      }>;
    };
    readonly foreign: ReadonlyArray<string>;
    readonly importError?: | {
        readonly class?: string;
        readonly code: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly message: string;
      }
    | null;
    readonly incarnation: string;
    readonly lastExportMs?: number | null;
    readonly leases: {
      readonly [key: string]: | {
          readonly epoch: number;
          readonly state: "held";
        }
      | {
          readonly ageServerMs?: number | null;
          readonly epoch: number;
          readonly holder: string;
          readonly state: "heldElsewhere";
        }
      | {
          readonly epoch: number;
          readonly holder: string;
          readonly state: "stale";
        }
      | {
          readonly reason: string;
          readonly state: "lost";
        };
    };
    readonly pending: ReadonlyArray<string>;
    readonly projectId: string;
    readonly quarantine: {
      readonly count: number;
      readonly origins: ReadonlyArray<string>;
      readonly reasons: {
        readonly [key: string]: number;
      };
    };
    readonly readOnly?: | {
        readonly fix: string;
        readonly reason: ("LEASE_HELD" | "LEASE_LOST" | "CHAIN_FORK" | "CONFLICT_COPY" | "NEWER_FORMAT" | "OLD_LAYOUT" | "IMPORT_ERROR" | "CATCHING_UP" | "DISCONNECTED") | "REMOTE_OWNER";
      }
    | null;
    readonly relays?: {
      readonly [key: string]: string;
    };
    readonly storage: "local" | "network" | "sync:dropbox" | "sync:syncthing" | "sync:icloud" | "sync:onedrive" | "sync:googledrive" | "sync:unknown";
    readonly storageWarning?: string | null;
    readonly unknownBranches: ReadonlyArray<string>;
    readonly waiting: ReadonlyArray<string>;
    readonly warnings: ReadonlyArray<{
      readonly code: string;
      readonly details?: {
        readonly [key: string]: unknown;
      };
      readonly fix?: string;
      readonly message: string;
    }>;
  };
  "project.verify": {
    readonly checks: ReadonlyArray<{
      readonly details: {
        readonly [key: string]: unknown;
      };
      readonly name: string;
      readonly ok: boolean;
    }>;
    readonly ok: boolean;
  };
  "project.rebuild": {
    readonly corruptCopy?: string | null;
    readonly genesisMismatch: boolean;
    readonly importError?: | {
        readonly class?: string;
        readonly code: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly message: string;
      }
    | null;
    readonly keptForRecovery: ReadonlyArray<string>;
    readonly missingFromFolder: number;
    readonly problem?: string | null;
    readonly reason: string;
    readonly rebuiltThrough: number;
    readonly recordsTotal: number;
    readonly salvageComplete: boolean;
    readonly salvageErrors: ReadonlyArray<string>;
    readonly salvaged: number;
    readonly salvagedCopies: ReadonlyArray<string>;
    readonly seededFromSnapshot?: number | null;
    readonly verify: {
      readonly checks: ReadonlyArray<{
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly name: string;
        readonly ok: boolean;
      }>;
      readonly ok: boolean;
    };
  };
  "project.compact": {
    readonly abandoned: ReadonlyArray<readonly [string, string]>;
    readonly deletedTotal: number;
    readonly finished: ReadonlyArray<string>;
    readonly manifests: ReadonlyArray<string>;
    readonly packsWritten: number;
    readonly replaced: number;
    readonly skipReason?: string | null;
    readonly waiting: ReadonlyArray<readonly [string, string]>;
  };
  "project.recover": {
    readonly committed: ReadonlyArray<T.CommittedTx>;
    readonly created: ReadonlyArray<{
      readonly author: string;
      readonly display: string;
      readonly forkSeq: number;
      readonly head: number;
      readonly id: string;
      readonly name: string;
      readonly parent?: string | null;
      readonly state: "active" | "archived" | "merged";
    }>;
    readonly dismissed: number;
    readonly dryRun: boolean;
    readonly groups: ReadonlyArray<{
      readonly branch: string;
      readonly children: ReadonlyArray<string>;
      readonly firstCommittedAt: number;
      readonly forkGroup?: string | null;
      readonly forkHash?: string | null;
      readonly forkSeq: number;
      readonly id: string;
      readonly name: string;
      readonly notes: ReadonlyArray<{
        readonly againstTx?: string | null;
        readonly details?: {
          readonly [key: string]: unknown;
        };
        readonly fix: string;
        readonly opIndex: number;
        readonly reason: string;
        readonly txId: string;
      }>;
      readonly origin: string;
      readonly problems: ReadonlyArray<{
        readonly againstTx?: string | null;
        readonly details?: {
          readonly [key: string]: unknown;
        };
        readonly fix: string;
        readonly opIndex: number;
        readonly reason: string;
        readonly txId: string;
      }>;
      readonly reasons: {
        readonly [key: string]: number;
      };
      readonly recordsBranch: string;
      readonly recordsTotal: number;
      readonly recoverable: boolean;
      readonly serverId: string;
    }>;
    readonly imported: number;
    readonly manual?: string | null;
    readonly skippedFiles: ReadonlyArray<{
      readonly path: string;
      readonly reason: string;
    }>;
  };
  "project.acknowledgeRewind": {
    readonly acknowledged: boolean;
  };
  "project.acknowledgeSalvage": {
    readonly acknowledged: boolean;
  };
  "project.events": | {
      readonly type: "status";
      readonly projectStatus: {
        readonly autoRefreshed?: ReadonlyArray<{
          readonly asset: string;
          readonly branch: string;
          readonly refreshedAt: number;
          readonly txId: string;
        }>;
        readonly beat: {
          readonly ageServerMs?: number | null;
          readonly check?: string | null;
        };
        readonly branches: ReadonlyArray<{
          readonly branch: string;
          readonly exportedThrough: number;
          readonly forkSeq: number;
          readonly head: number;
          readonly name: string;
          readonly parent?: string | null;
          readonly readOnly?: {
            readonly reason: ("LEASE_HELD" | "LEASE_LOST" | "CHAIN_FORK" | "CONFLICT_COPY" | "NEWER_FORMAT" | "OLD_LAYOUT" | "IMPORT_ERROR" | "CATCHING_UP" | "DISCONNECTED") | "REMOTE_OWNER";
            readonly scope: string;
          };
          readonly rewinds: number;
          readonly state: "active" | "archived" | "merged";
        }>;
        readonly busy?: | {
            readonly operation: string;
            readonly sinceMs: number;
          }
        | null;
        readonly compaction: {
          readonly lastError?: string | null;
          readonly lastRunMs?: number | null;
          readonly pending: ReadonlyArray<{
            readonly branch?: string | null;
            readonly graceEndsMs?: number | null;
            readonly manifest: string;
            readonly reason?: string | null;
            readonly state: string;
            readonly writerId?: string | null;
          }>;
        };
        readonly exportError?: | {
            readonly class?: string;
            readonly code: string;
            readonly details: {
              readonly [key: string]: unknown;
            };
            readonly fix?: string;
            readonly message: string;
          }
        | null;
        readonly fonts?: {
          readonly failed: ReadonlyArray<{
            readonly key: string;
            readonly reason: string;
            readonly retryAt: number;
            readonly sha256: string;
          }>;
          readonly fetching: ReadonlyArray<{
            readonly bytes: number;
            readonly key: string;
            readonly sha256: string;
            readonly total: number;
          }>;
          readonly missing: ReadonlyArray<{
            readonly key: string;
            readonly reason: string;
            readonly sha256: string;
          }>;
        };
        readonly foreign: ReadonlyArray<string>;
        readonly importError?: | {
            readonly class?: string;
            readonly code: string;
            readonly details: {
              readonly [key: string]: unknown;
            };
            readonly fix?: string;
            readonly message: string;
          }
        | null;
        readonly incarnation: string;
        readonly lastExportMs?: number | null;
        readonly leases: {
          readonly [key: string]: | {
              readonly epoch: number;
              readonly state: "held";
            }
          | {
              readonly ageServerMs?: number | null;
              readonly epoch: number;
              readonly holder: string;
              readonly state: "heldElsewhere";
            }
          | {
              readonly epoch: number;
              readonly holder: string;
              readonly state: "stale";
            }
          | {
              readonly reason: string;
              readonly state: "lost";
            };
        };
        readonly pending: ReadonlyArray<string>;
        readonly projectId: string;
        readonly quarantine: {
          readonly count: number;
          readonly origins: ReadonlyArray<string>;
          readonly reasons: {
            readonly [key: string]: number;
          };
        };
        readonly readOnly?: | {
            readonly fix: string;
            readonly reason: ("LEASE_HELD" | "LEASE_LOST" | "CHAIN_FORK" | "CONFLICT_COPY" | "NEWER_FORMAT" | "OLD_LAYOUT" | "IMPORT_ERROR" | "CATCHING_UP" | "DISCONNECTED") | "REMOTE_OWNER";
          }
        | null;
        readonly relays?: {
          readonly [key: string]: string;
        };
        readonly storage: "local" | "network" | "sync:dropbox" | "sync:syncthing" | "sync:icloud" | "sync:onedrive" | "sync:googledrive" | "sync:unknown";
        readonly storageWarning?: string | null;
        readonly unknownBranches: ReadonlyArray<string>;
        readonly waiting: ReadonlyArray<string>;
        readonly warnings: ReadonlyArray<{
          readonly code: string;
          readonly details?: {
            readonly [key: string]: unknown;
          };
          readonly fix?: string;
          readonly message: string;
        }>;
      };
    }
  | {
      readonly type: "rewound";
      readonly branch: string;
      readonly fromRev: number;
      readonly quarantined: number;
      readonly own: boolean;
      readonly rewinds: number;
      readonly incarnation: string;
    }
  | {
      readonly type: "rebuilt";
      readonly incarnation: string;
    }
  | {
      readonly type: "error";
      readonly error: {
        readonly code: string;
        readonly message: string;
        readonly details: {
          readonly [key: string]: unknown;
        };
        readonly fix?: string;
        readonly class?: string;
      };
      readonly fatal: boolean;
    }
  | {
      readonly type: "readOnlyChanged";
      readonly branches: ReadonlyArray<string>;
    };
  "tx.get": | {
      readonly kind: "committed";
      readonly record: T.CommittedTx;
    }
  | {
      readonly kind: "setAside";
      readonly setAside: {
        readonly txId: string;
        readonly branch: string;
        readonly reason: string;
        readonly origin: string;
      };
    }
  | {
      readonly kind: "unseen";
    };
  "history.drop": T.CommittedTx;
  "review.request": {
    readonly review: {
      readonly id: string;
      readonly projectId: string;
      readonly kind: "branchReview" | "mergeConflict" | "pluginSuggestion";
      readonly state: "open" | "changesRequested" | "merged" | "rejected" | "dismissed" | "superseded";
      readonly source?: string | null;
      readonly target?: string | null;
      readonly snapshot?: | {
          readonly sourceSeq: number;
          readonly sourceHash?: string | null;
          readonly targetSeq: number;
          readonly targetHash?: string | null;
          readonly plannedAt: number;
        }
      | null;
      readonly title: string;
      readonly summary?: string | null;
      readonly requestedBy: {
        readonly principalId: string;
        readonly actor?: | {
            readonly kind: string;
            readonly session?: string;
            readonly call?: string;
          }
        | null;
      };
      readonly createdAt: number;
      readonly updatedAt: number;
      readonly closedAt?: number | null;
      readonly closedBy?: string | null;
      readonly mergeId?: string | null;
      readonly rederived: boolean;
      readonly subject?: | (| {
            readonly kind: "conflicts";
            readonly conflicts: ReadonlyArray<T.Conflict>;
          }
        | {
            readonly kind: "plugin";
            readonly pluginId: string;
          })
      | null;
      readonly author?: string | null;
    };
    readonly existing: boolean;
  };
  "review.comment": {
    readonly comment: {
      readonly id: string;
      readonly itemId: string;
      readonly principalId: string;
      readonly actor?: | {
          readonly kind: string;
          readonly session?: string;
          readonly call?: string;
        }
      | null;
      readonly body: string;
      readonly at?: string | null;
      readonly txId?: string | null;
      readonly createdAt: number;
    };
  };
  "review.refresh": {
    readonly review: {
      readonly id: string;
      readonly projectId: string;
      readonly kind: "branchReview" | "mergeConflict" | "pluginSuggestion";
      readonly state: "open" | "changesRequested" | "merged" | "rejected" | "dismissed" | "superseded";
      readonly source?: string | null;
      readonly target?: string | null;
      readonly snapshot?: | {
          readonly sourceSeq: number;
          readonly sourceHash?: string | null;
          readonly targetSeq: number;
          readonly targetHash?: string | null;
          readonly plannedAt: number;
        }
      | null;
      readonly title: string;
      readonly summary?: string | null;
      readonly requestedBy: {
        readonly principalId: string;
        readonly actor?: | {
            readonly kind: string;
            readonly session?: string;
            readonly call?: string;
          }
        | null;
      };
      readonly createdAt: number;
      readonly updatedAt: number;
      readonly closedAt?: number | null;
      readonly closedBy?: string | null;
      readonly mergeId?: string | null;
      readonly rederived: boolean;
      readonly subject?: | (| {
            readonly kind: "conflicts";
            readonly conflicts: ReadonlyArray<T.Conflict>;
          }
        | {
            readonly kind: "plugin";
            readonly pluginId: string;
          })
      | null;
      readonly author?: string | null;
    };
    readonly stale: boolean;
    readonly plan?: | {
        readonly conflicts: ReadonlyArray<{
          readonly againstTx?: string | null;
          readonly details?: {
            readonly [key: string]: unknown;
          };
          readonly fix: string;
          readonly opIndex: number;
          readonly reason: string;
          readonly txId: string;
        }>;
        readonly entries: ReadonlyArray<{
          readonly actor?: {
            readonly call?: string;
            readonly kind: "user" | "agent" | "plugin" | "system" | "unknown";
            readonly session?: string;
          };
          readonly author: string;
          readonly blame?: string;
          readonly branch: string;
          readonly committedAt: number;
          readonly kind: "edit" | "undo" | "redo" | "merge" | "cherryPick" | "revert" | "checkpoint" | "branch" | "branchSet" | "drop" | "present";
          readonly opsCount: number;
          readonly origin: string;
          readonly reason?: string;
          readonly seq: number;
          readonly stack?: string;
          readonly status: "willMerge" | "alreadyPresent" | "dropped" | "excluded" | "dependsOnSkipped" | "conflict";
          readonly txId: string;
        }>;
        readonly sourceHead: {
          readonly branch: string;
          readonly branchGeneration?: {
            readonly incarnation: string;
            readonly n: number;
          };
          readonly hash?: string;
          readonly seq: number;
        };
        readonly targetHead: {
          readonly branch: string;
          readonly branchGeneration?: {
            readonly incarnation: string;
            readonly n: number;
          };
          readonly hash?: string;
          readonly seq: number;
        };
        readonly truncated: boolean;
      }
    | null;
    readonly decisions: ReadonlyArray<{
      readonly txId: string;
      readonly decision: "accept" | "reject";
      readonly decidedBy: string;
      readonly reason?: string | null;
      readonly decidedAt: number;
    }>;
    readonly comments: ReadonlyArray<{
      readonly id: string;
      readonly itemId: string;
      readonly principalId: string;
      readonly actor?: | {
          readonly kind: string;
          readonly session?: string;
          readonly call?: string;
        }
      | null;
      readonly body: string;
      readonly at?: string | null;
      readonly txId?: string | null;
      readonly createdAt: number;
    }>;
    readonly undropped?: | ReadonlyArray<{
        readonly txId: string;
        readonly dropTx: string;
        readonly droppedBy: string;
      }>
    | null;
  };
  "review.list": {
    readonly reviews: ReadonlyArray<{
      readonly id: string;
      readonly projectId: string;
      readonly kind: "branchReview" | "mergeConflict" | "pluginSuggestion";
      readonly state: "open" | "changesRequested" | "merged" | "rejected" | "dismissed" | "superseded";
      readonly source?: string | null;
      readonly target?: string | null;
      readonly snapshot?: | {
          readonly sourceSeq: number;
          readonly sourceHash?: string | null;
          readonly targetSeq: number;
          readonly targetHash?: string | null;
          readonly plannedAt: number;
        }
      | null;
      readonly title: string;
      readonly summary?: string | null;
      readonly requestedBy: {
        readonly principalId: string;
        readonly actor?: | {
            readonly kind: string;
            readonly session?: string;
            readonly call?: string;
          }
        | null;
      };
      readonly createdAt: number;
      readonly updatedAt: number;
      readonly closedAt?: number | null;
      readonly closedBy?: string | null;
      readonly mergeId?: string | null;
      readonly rederived: boolean;
      readonly subject?: | (| {
            readonly kind: "conflicts";
            readonly conflicts: ReadonlyArray<T.Conflict>;
          }
        | {
            readonly kind: "plugin";
            readonly pluginId: string;
          })
      | null;
      readonly author?: string | null;
    }>;
  };
  "review.get": {
    readonly review: {
      readonly id: string;
      readonly projectId: string;
      readonly kind: "branchReview" | "mergeConflict" | "pluginSuggestion";
      readonly state: "open" | "changesRequested" | "merged" | "rejected" | "dismissed" | "superseded";
      readonly source?: string | null;
      readonly target?: string | null;
      readonly snapshot?: | {
          readonly sourceSeq: number;
          readonly sourceHash?: string | null;
          readonly targetSeq: number;
          readonly targetHash?: string | null;
          readonly plannedAt: number;
        }
      | null;
      readonly title: string;
      readonly summary?: string | null;
      readonly requestedBy: {
        readonly principalId: string;
        readonly actor?: | {
            readonly kind: string;
            readonly session?: string;
            readonly call?: string;
          }
        | null;
      };
      readonly createdAt: number;
      readonly updatedAt: number;
      readonly closedAt?: number | null;
      readonly closedBy?: string | null;
      readonly mergeId?: string | null;
      readonly rederived: boolean;
      readonly subject?: | (| {
            readonly kind: "conflicts";
            readonly conflicts: ReadonlyArray<T.Conflict>;
          }
        | {
            readonly kind: "plugin";
            readonly pluginId: string;
          })
      | null;
      readonly author?: string | null;
    };
    readonly stale: boolean;
    readonly plan?: | {
        readonly conflicts: ReadonlyArray<{
          readonly againstTx?: string | null;
          readonly details?: {
            readonly [key: string]: unknown;
          };
          readonly fix: string;
          readonly opIndex: number;
          readonly reason: string;
          readonly txId: string;
        }>;
        readonly entries: ReadonlyArray<{
          readonly actor?: {
            readonly call?: string;
            readonly kind: "user" | "agent" | "plugin" | "system" | "unknown";
            readonly session?: string;
          };
          readonly author: string;
          readonly blame?: string;
          readonly branch: string;
          readonly committedAt: number;
          readonly kind: "edit" | "undo" | "redo" | "merge" | "cherryPick" | "revert" | "checkpoint" | "branch" | "branchSet" | "drop" | "present";
          readonly opsCount: number;
          readonly origin: string;
          readonly reason?: string;
          readonly seq: number;
          readonly stack?: string;
          readonly status: "willMerge" | "alreadyPresent" | "dropped" | "excluded" | "dependsOnSkipped" | "conflict";
          readonly txId: string;
        }>;
        readonly sourceHead: {
          readonly branch: string;
          readonly branchGeneration?: {
            readonly incarnation: string;
            readonly n: number;
          };
          readonly hash?: string;
          readonly seq: number;
        };
        readonly targetHead: {
          readonly branch: string;
          readonly branchGeneration?: {
            readonly incarnation: string;
            readonly n: number;
          };
          readonly hash?: string;
          readonly seq: number;
        };
        readonly truncated: boolean;
      }
    | null;
    readonly decisions: ReadonlyArray<{
      readonly txId: string;
      readonly decision: "accept" | "reject";
      readonly decidedBy: string;
      readonly reason?: string | null;
      readonly decidedAt: number;
    }>;
    readonly comments: ReadonlyArray<{
      readonly id: string;
      readonly itemId: string;
      readonly principalId: string;
      readonly actor?: | {
          readonly kind: string;
          readonly session?: string;
          readonly call?: string;
        }
      | null;
      readonly body: string;
      readonly at?: string | null;
      readonly txId?: string | null;
      readonly createdAt: number;
    }>;
    readonly undropped?: | ReadonlyArray<{
        readonly txId: string;
        readonly dropTx: string;
        readonly droppedBy: string;
      }>
    | null;
  };
  "review.watch": | {
      readonly type: "snapshot";
      readonly reviews: ReadonlyArray<{
        readonly id: string;
        readonly projectId: string;
        readonly kind: "branchReview" | "mergeConflict" | "pluginSuggestion";
        readonly state: "open" | "changesRequested" | "merged" | "rejected" | "dismissed" | "superseded";
        readonly source?: string | null;
        readonly target?: string | null;
        readonly snapshot?: | {
            readonly sourceSeq: number;
            readonly sourceHash?: string | null;
            readonly targetSeq: number;
            readonly targetHash?: string | null;
            readonly plannedAt: number;
          }
        | null;
        readonly title: string;
        readonly summary?: string | null;
        readonly requestedBy: {
          readonly principalId: string;
          readonly actor?: | {
              readonly kind: string;
              readonly session?: string;
              readonly call?: string;
            }
          | null;
        };
        readonly createdAt: number;
        readonly updatedAt: number;
        readonly closedAt?: number | null;
        readonly closedBy?: string | null;
        readonly mergeId?: string | null;
        readonly rederived: boolean;
        readonly subject?: | (| {
              readonly kind: "conflicts";
              readonly conflicts: ReadonlyArray<T.Conflict>;
            }
          | {
              readonly kind: "plugin";
              readonly pluginId: string;
            })
        | null;
        readonly author?: string | null;
      }>;
    }
  | {
      readonly type: "item";
      readonly review: {
        readonly id: string;
        readonly projectId: string;
        readonly kind: "branchReview" | "mergeConflict" | "pluginSuggestion";
        readonly state: "open" | "changesRequested" | "merged" | "rejected" | "dismissed" | "superseded";
        readonly source?: string | null;
        readonly target?: string | null;
        readonly snapshot?: | {
            readonly sourceSeq: number;
            readonly sourceHash?: string | null;
            readonly targetSeq: number;
            readonly targetHash?: string | null;
            readonly plannedAt: number;
          }
        | null;
        readonly title: string;
        readonly summary?: string | null;
        readonly requestedBy: {
          readonly principalId: string;
          readonly actor?: | {
              readonly kind: string;
              readonly session?: string;
              readonly call?: string;
            }
          | null;
        };
        readonly createdAt: number;
        readonly updatedAt: number;
        readonly closedAt?: number | null;
        readonly closedBy?: string | null;
        readonly mergeId?: string | null;
        readonly rederived: boolean;
        readonly subject?: | (| {
              readonly kind: "conflicts";
              readonly conflicts: ReadonlyArray<T.Conflict>;
            }
          | {
              readonly kind: "plugin";
              readonly pluginId: string;
            })
        | null;
        readonly author?: string | null;
      };
    };
  "review.decide": {
    readonly review: {
      readonly id: string;
      readonly projectId: string;
      readonly kind: "branchReview" | "mergeConflict" | "pluginSuggestion";
      readonly state: "open" | "changesRequested" | "merged" | "rejected" | "dismissed" | "superseded";
      readonly source?: string | null;
      readonly target?: string | null;
      readonly snapshot?: | {
          readonly sourceSeq: number;
          readonly sourceHash?: string | null;
          readonly targetSeq: number;
          readonly targetHash?: string | null;
          readonly plannedAt: number;
        }
      | null;
      readonly title: string;
      readonly summary?: string | null;
      readonly requestedBy: {
        readonly principalId: string;
        readonly actor?: | {
            readonly kind: string;
            readonly session?: string;
            readonly call?: string;
          }
        | null;
      };
      readonly createdAt: number;
      readonly updatedAt: number;
      readonly closedAt?: number | null;
      readonly closedBy?: string | null;
      readonly mergeId?: string | null;
      readonly rederived: boolean;
      readonly subject?: | (| {
            readonly kind: "conflicts";
            readonly conflicts: ReadonlyArray<T.Conflict>;
          }
        | {
            readonly kind: "plugin";
            readonly pluginId: string;
          })
      | null;
      readonly author?: string | null;
    };
    readonly stale: boolean;
    readonly plan?: | {
        readonly conflicts: ReadonlyArray<{
          readonly againstTx?: string | null;
          readonly details?: {
            readonly [key: string]: unknown;
          };
          readonly fix: string;
          readonly opIndex: number;
          readonly reason: string;
          readonly txId: string;
        }>;
        readonly entries: ReadonlyArray<{
          readonly actor?: {
            readonly call?: string;
            readonly kind: "user" | "agent" | "plugin" | "system" | "unknown";
            readonly session?: string;
          };
          readonly author: string;
          readonly blame?: string;
          readonly branch: string;
          readonly committedAt: number;
          readonly kind: "edit" | "undo" | "redo" | "merge" | "cherryPick" | "revert" | "checkpoint" | "branch" | "branchSet" | "drop" | "present";
          readonly opsCount: number;
          readonly origin: string;
          readonly reason?: string;
          readonly seq: number;
          readonly stack?: string;
          readonly status: "willMerge" | "alreadyPresent" | "dropped" | "excluded" | "dependsOnSkipped" | "conflict";
          readonly txId: string;
        }>;
        readonly sourceHead: {
          readonly branch: string;
          readonly branchGeneration?: {
            readonly incarnation: string;
            readonly n: number;
          };
          readonly hash?: string;
          readonly seq: number;
        };
        readonly targetHead: {
          readonly branch: string;
          readonly branchGeneration?: {
            readonly incarnation: string;
            readonly n: number;
          };
          readonly hash?: string;
          readonly seq: number;
        };
        readonly truncated: boolean;
      }
    | null;
    readonly decisions: ReadonlyArray<{
      readonly txId: string;
      readonly decision: "accept" | "reject";
      readonly decidedBy: string;
      readonly reason?: string | null;
      readonly decidedAt: number;
    }>;
    readonly comments: ReadonlyArray<{
      readonly id: string;
      readonly itemId: string;
      readonly principalId: string;
      readonly actor?: | {
          readonly kind: string;
          readonly session?: string;
          readonly call?: string;
        }
      | null;
      readonly body: string;
      readonly at?: string | null;
      readonly txId?: string | null;
      readonly createdAt: number;
    }>;
    readonly undropped?: | ReadonlyArray<{
        readonly txId: string;
        readonly dropTx: string;
        readonly droppedBy: string;
      }>
    | null;
  };
  "review.merge": {
    readonly review: {
      readonly id: string;
      readonly projectId: string;
      readonly kind: "branchReview" | "mergeConflict" | "pluginSuggestion";
      readonly state: "open" | "changesRequested" | "merged" | "rejected" | "dismissed" | "superseded";
      readonly source?: string | null;
      readonly target?: string | null;
      readonly snapshot?: | {
          readonly sourceSeq: number;
          readonly sourceHash?: string | null;
          readonly targetSeq: number;
          readonly targetHash?: string | null;
          readonly plannedAt: number;
        }
      | null;
      readonly title: string;
      readonly summary?: string | null;
      readonly requestedBy: {
        readonly principalId: string;
        readonly actor?: | {
            readonly kind: string;
            readonly session?: string;
            readonly call?: string;
          }
        | null;
      };
      readonly createdAt: number;
      readonly updatedAt: number;
      readonly closedAt?: number | null;
      readonly closedBy?: string | null;
      readonly mergeId?: string | null;
      readonly rederived: boolean;
      readonly subject?: | (| {
            readonly kind: "conflicts";
            readonly conflicts: ReadonlyArray<T.Conflict>;
          }
        | {
            readonly kind: "plugin";
            readonly pluginId: string;
          })
      | null;
      readonly author?: string | null;
    };
    readonly merge: {
      readonly committed: ReadonlyArray<T.CommittedTx>;
      readonly dryRun: boolean;
      readonly excluded: ReadonlyArray<{
        readonly againstTx?: string | null;
        readonly details?: {
          readonly [key: string]: unknown;
        };
        readonly fix: string;
        readonly opIndex: number;
        readonly reason: string;
        readonly txId: string;
      }>;
      readonly mergeId: string;
      readonly merged: ReadonlyArray<string>;
      readonly notIncluded?: ReadonlyArray<string>;
      readonly origins?: ReadonlyArray<string>;
      readonly placements?: ReadonlyArray<{
        readonly causes?: ReadonlyArray<{
          readonly author?: string;
          readonly change: "moved" | "removed";
          readonly neighbour: string;
          readonly txId: string;
        }>;
        readonly item: string;
        readonly landed?: {
          readonly after?: string;
          readonly at: string;
          readonly before?: string;
          readonly frame?: number;
          readonly track: string;
        };
        readonly opIndex: number;
        readonly outcome: "clean" | "relocated" | "conflict";
        readonly txId: string;
      }>;
      readonly present?: ReadonlyArray<string>;
      readonly skipped: ReadonlyArray<{
        readonly againstTx?: string | null;
        readonly details?: {
          readonly [key: string]: unknown;
        };
        readonly fix: string;
        readonly opIndex: number;
        readonly reason: string;
        readonly txId: string;
      }>;
      readonly sourceState: "active" | "archived" | "merged";
    };
    readonly targetMoved: boolean;
    readonly archived: boolean;
  };
  "review.close": {
    readonly review: {
      readonly id: string;
      readonly projectId: string;
      readonly kind: "branchReview" | "mergeConflict" | "pluginSuggestion";
      readonly state: "open" | "changesRequested" | "merged" | "rejected" | "dismissed" | "superseded";
      readonly source?: string | null;
      readonly target?: string | null;
      readonly snapshot?: | {
          readonly sourceSeq: number;
          readonly sourceHash?: string | null;
          readonly targetSeq: number;
          readonly targetHash?: string | null;
          readonly plannedAt: number;
        }
      | null;
      readonly title: string;
      readonly summary?: string | null;
      readonly requestedBy: {
        readonly principalId: string;
        readonly actor?: | {
            readonly kind: string;
            readonly session?: string;
            readonly call?: string;
          }
        | null;
      };
      readonly createdAt: number;
      readonly updatedAt: number;
      readonly closedAt?: number | null;
      readonly closedBy?: string | null;
      readonly mergeId?: string | null;
      readonly rederived: boolean;
      readonly subject?: | (| {
            readonly kind: "conflicts";
            readonly conflicts: ReadonlyArray<T.Conflict>;
          }
        | {
            readonly kind: "plugin";
            readonly pluginId: string;
          })
      | null;
      readonly author?: string | null;
    };
  };
  "review.policy": {
    readonly policy: {
      readonly protected: ReadonlyArray<string>;
      readonly requireReview: boolean;
      readonly autoMerge: {
        readonly enabled: boolean;
        readonly roles?: ReadonlyArray<string> | null;
        readonly critics?: | ReadonlyArray<{
            readonly id: string;
            readonly sha256: string;
          }>
        | null;
        readonly into?: string | null;
      };
    };
    readonly old: {
      readonly protected: ReadonlyArray<string>;
      readonly requireReview: boolean;
      readonly autoMerge: {
        readonly enabled: boolean;
        readonly roles?: ReadonlyArray<string> | null;
        readonly critics?: | ReadonlyArray<{
            readonly id: string;
            readonly sha256: string;
          }>
        | null;
        readonly into?: string | null;
      };
    };
  };
  "review.policy.get": {
    readonly policy: {
      readonly protected: ReadonlyArray<string>;
      readonly requireReview: boolean;
      readonly autoMerge: {
        readonly enabled: boolean;
        readonly roles?: ReadonlyArray<string> | null;
        readonly critics?: | ReadonlyArray<{
            readonly id: string;
            readonly sha256: string;
          }>
        | null;
        readonly into?: string | null;
      };
    };
  };
  "server.hello": {
    readonly protocolVersion: number;
    readonly protocol?: | {
        readonly min: number;
        readonly max: number;
      }
    | null;
    readonly serverVersion: string;
    readonly capabilities: ReadonlyArray<string>;
    readonly envId?: string | null;
    readonly endpoint?: string | null;
    readonly serverNonce?: string | null;
    readonly proof?: string | null;
  };
  "server.status": {
    readonly version: string;
    readonly protocolVersion: number;
    readonly envId: string;
    readonly envInfo?: | {
        readonly state: "ok" | "moved";
        readonly spki: string;
        readonly routes: ReadonlyArray<{
          readonly kind: "loopback" | "lan" | "tailscale" | "public" | "connect" | "other";
          readonly url: string;
          readonly pin: "identity" | "webpki";
        }>;
      }
    | null;
    readonly pid: number;
    readonly listeners: ReadonlyArray<{
      readonly transport: "socket" | "pipe" | "ws" | "wss" | "agentTcp";
      readonly endpoint: string;
      readonly spki?: string | null;
      readonly mode?: ("selfSigned" | "files") | null;
      readonly source?: ("env" | "settings" | "test") | null;
    }>;
    readonly connections: {
      readonly [key: string]: number;
    };
    readonly journal: {
      readonly enabled: boolean;
    };
    readonly auditFailures: number;
    readonly jobHost: {
      readonly caps: {
        readonly killTree: string;
        readonly watchdog: boolean;
        readonly cgroupMemory: boolean;
        readonly leafLimits: boolean;
        readonly sandbox: string;
        readonly sandboxed: boolean;
        readonly profiles: {
          readonly worker: "enforced" | "disabled" | "unavailable";
          readonly plugin: "enforced" | "disabled" | "unavailable";
        };
        readonly perJobGrants: boolean;
      };
    };
    readonly hookStats?: | {
        readonly byEvent: {
          readonly SessionStart: {
            readonly runsTotal: number;
            readonly blocksTotal: number;
            readonly timeoutsTotal: number;
            readonly failuresTotal: number;
          };
          readonly SessionEnd: {
            readonly runsTotal: number;
            readonly blocksTotal: number;
            readonly timeoutsTotal: number;
            readonly failuresTotal: number;
          };
          readonly UserPrompt: {
            readonly runsTotal: number;
            readonly blocksTotal: number;
            readonly timeoutsTotal: number;
            readonly failuresTotal: number;
          };
          readonly PreCommand: {
            readonly runsTotal: number;
            readonly blocksTotal: number;
            readonly timeoutsTotal: number;
            readonly failuresTotal: number;
          };
          readonly PostCommand: {
            readonly runsTotal: number;
            readonly blocksTotal: number;
            readonly timeoutsTotal: number;
            readonly failuresTotal: number;
          };
          readonly BranchReady: {
            readonly runsTotal: number;
            readonly blocksTotal: number;
            readonly timeoutsTotal: number;
            readonly failuresTotal: number;
          };
          readonly PreMerge: {
            readonly runsTotal: number;
            readonly blocksTotal: number;
            readonly timeoutsTotal: number;
            readonly failuresTotal: number;
          };
          readonly PostMerge: {
            readonly runsTotal: number;
            readonly blocksTotal: number;
            readonly timeoutsTotal: number;
            readonly failuresTotal: number;
          };
          readonly PreRender: {
            readonly runsTotal: number;
            readonly blocksTotal: number;
            readonly timeoutsTotal: number;
            readonly failuresTotal: number;
          };
          readonly PostRender: {
            readonly runsTotal: number;
            readonly blocksTotal: number;
            readonly timeoutsTotal: number;
            readonly failuresTotal: number;
          };
          readonly JobDone: {
            readonly runsTotal: number;
            readonly blocksTotal: number;
            readonly timeoutsTotal: number;
            readonly failuresTotal: number;
          };
          readonly Approval: {
            readonly runsTotal: number;
            readonly blocksTotal: number;
            readonly timeoutsTotal: number;
            readonly failuresTotal: number;
          };
          readonly Notification: {
            readonly runsTotal: number;
            readonly blocksTotal: number;
            readonly timeoutsTotal: number;
            readonly failuresTotal: number;
          };
        };
        readonly droppedTotal: number;
        readonly unreadable: ReadonlyArray<"managed" | "user" | "project" | "local" | "plugin">;
      }
    | null;
    readonly warnings: ReadonlyArray<{
      readonly code: string;
      readonly message: string;
      readonly details?: {
        readonly [key: string]: unknown;
      };
      readonly fix?: string;
    }>;
  };
  "server.stop": {
    readonly stopping: true;
  };
  "training.closedTargets.get": {
    readonly state: "pendingCounsel" | "cleared" | "excluded";
  };
  "training.closedTargets.set": {
    readonly state: "pendingCounsel" | "cleared" | "excluded";
  };
  "workspace.list": {
    readonly files: ReadonlyArray<{
      readonly path: string;
      readonly session?: string | null;
      readonly size: number;
      readonly mtime: number;
      readonly registered: boolean;
      readonly unknown?: true | null;
    }>;
    readonly truncated: boolean;
  };
  "workspace.gc": {
    readonly list: {
      readonly hash: string;
      readonly count?: number | null;
      readonly bytes?: number | null;
      readonly paths?: ReadonlyArray<string> | null;
    };
    readonly deletedFiles: ReadonlyArray<string>;
    readonly skipped: ReadonlyArray<{
      readonly path: string;
      readonly reason: "changed" | "resumed" | "committed" | "busy" | "failed";
    }>;
    readonly bytes: number;
    readonly foldersTotal: number;
    readonly dryRun?: true | null;
    readonly more?: true | null;
  };
  "workspace.watch": | {
      readonly type: "snapshot";
      readonly files: ReadonlyArray<{
        readonly path: string;
        readonly session?: string | null;
        readonly size: number;
        readonly mtime: number;
        readonly registered: boolean;
        readonly unknown?: true | null;
      }>;
      readonly truncated: boolean;
    }
  | {
      readonly type: "added" | "changed" | "removed" | "registered";
      readonly file: {
        readonly path: string;
        readonly session?: string | null;
        readonly size: number;
        readonly mtime: number;
        readonly registered: boolean;
        readonly unknown?: true | null;
      };
    };
}

export type RpcTag = keyof RpcPayloads;
