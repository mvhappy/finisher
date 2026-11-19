// The model request in Finisher's own neutral form, and its Chat Completions body (plan 7A
// Decisions 7 and 8). Finisher builds every body itself; the SDK only carries it. One
// OpenAI-compatible API, two presets: `openrouter` (the user's key; reasoning and explicit cache
// breakpoints where the catalogue says) and `local` (Ollama, LM Studio or another server the
// user runs; no key, plain Chat Completions).
import type { Caching } from "../catalogue/catalogue.ts";

export type Preset = "openrouter" | "local";

/** `width` and `height` (when known) price an image for the token estimates: ⌈w·h / 750⌉. */
export type InputBlock = { type: "text"; text: string } | { type: "image"; mediaType: string; data: string; width?: number; height?: number };

/** The tokens an image is estimated at (the context stop, compaction, the gate, a failed attempt). */
export const imageTokens = (width: number, height: number) => Math.ceil((Math.max(0, width) * Math.max(0, height)) / 750);

/**
 * A frame a tool result named (arch D52; `tool-images.ts`): its project-relative file, its size
 * from the PNG header, its byte length and BLAKE3. Read again before each request, never held
 * in the conversation as bytes.
 */
export interface ImageRef {
  /** Its 1-based place among the result's frames. */
  readonly n: number;
  readonly file: string;
  readonly width: number;
  readonly height: number;
  readonly bytes: number;
  readonly hash: string;
}

/** A tool result's frames: the label that follows them (verbatim, as recorded) and their references. */
export interface ToolImages {
  readonly label: string;
  readonly refs: readonly ImageRef[];
}

export interface ToolCall {
  readonly id: string;
  readonly name: string;
  /** The arguments as the model wrote them (JSON text). */
  readonly arguments: string;
}

export type ModelMessage =
  | { readonly role: "user"; readonly content: readonly InputBlock[] }
  | {
      readonly role: "assistant";
      readonly text?: string;
      readonly toolCalls?: readonly ToolCall[];
      /** The provider's reasoning details, opaque, sent back unchanged. */
      readonly reasoning?: readonly unknown[];
    }
  | {
      readonly role: "tool";
      readonly toolCallId: string;
      readonly content: string;
      /** The result's frames, in the conversation (references). */
      readonly images?: ToolImages;
      /** What a request shows of them (`materialise`): image parts, then the label. */
      readonly shown?: readonly InputBlock[];
    };

/** The base64 characters and estimated tokens of a request's images (the failed-attempt estimate). */
export function imageWeight(messages: readonly ModelMessage[]): { chars: number; tokens: number } {
  let chars = 0;
  let tokens = 0;
  const add = (b: InputBlock) => {
    if (b.type !== "image") return;
    chars += b.data.length;
    tokens += b.width !== undefined && b.height !== undefined ? imageTokens(b.width, b.height) : 0;
  };
  for (const m of messages) {
    if (m.role === "user") m.content.forEach(add);
    if (m.role === "tool") m.shown?.forEach(add);
  }
  return { chars, tokens };
}

export interface ToolDef {
  readonly name: string;
  readonly description: string;
  /** JSON Schema of the arguments. */
  readonly parameters: Record<string, unknown>;
}

export interface ReasoningSpec {
  readonly effort?: "minimal" | "low" | "medium" | "high";
  readonly maxTokens?: number;
}

/** One model call, neutral. `model` is the wire id (`Catalogue.wireModel`). */
export interface ModelRequest {
  readonly system: string;
  readonly tools: readonly ToolDef[];
  readonly messages: readonly ModelMessage[];
  readonly model: string;
  readonly maxTokens: number;
  readonly temperature?: number;
  readonly reasoning?: ReasoningSpec;
}

/**
 * OpenRouter provider routing (owner decision after review 7A-1): by default every upstream may
 * serve a call. A per-server or per-model setting may ask for upstreams that do not collect
 * data (`data_collection: "deny"`) and/or Zero Data Retention endpoints only (`zdr`).
 */
export interface Routing {
  readonly dataCollection?: "deny";
  readonly zdr?: boolean;
}

export interface BodyOptions {
  readonly preset: Preset;
  /** The model's caching class (the catalogue's); `explicit` adds `cache_control` breakpoints. */
  readonly caching: Caching;
  /** OpenRouter only; absent: no `provider` object, every upstream allowed. */
  readonly routing?: Routing;
}

const EPHEMERAL = { type: "ephemeral" } as const;

type Part = Record<string, unknown>;

function parts(content: readonly InputBlock[]): Part[] {
  // An image's `width` and `height` are Finisher's (the estimates), never sent.
  return content.map((b) =>
    b.type === "text" ? { type: "text", text: b.text } : { type: "image_url", image_url: { url: `data:${b.mediaType};base64,${b.data}` } },
  );
}

/** A message whose content is one string unless it must be parts (images, a breakpoint). */
function wireMessage(m: ModelMessage, breakpoint: boolean): Record<string, unknown> {
  switch (m.role) {
    case "user": {
      const ps = parts(m.content);
      if (breakpoint && ps.length > 0) ps[ps.length - 1] = { ...ps[ps.length - 1], cache_control: EPHEMERAL };
      const plain = !breakpoint && ps.every((p) => p.type === "text") && ps.length === 1;
      return { role: "user", content: plain ? (ps[0]!.text as string) : ps };
    }
    case "tool":
      return {
        role: "tool",
        tool_call_id: m.toolCallId,
        content: breakpoint ? [{ type: "text", text: m.content, cache_control: EPHEMERAL }] : m.content,
      };
    case "assistant": {
      const out: Record<string, unknown> = { role: "assistant", content: m.text ?? null };
      if (m.toolCalls && m.toolCalls.length > 0) {
        out.tool_calls = m.toolCalls.map((c) => ({ id: c.id, type: "function", function: { name: c.name, arguments: c.arguments } }));
      }
      if (m.reasoning && m.reasoning.length > 0) out.reasoning_details = m.reasoning;
      return out;
    }
  }
}

/**
 * The Chat Completions body for `req`, keys in a fixed order (so the same request always
 * serialises to the same bytes). For `caching: explicit` on OpenRouter: a breakpoint on the
 * system block (which also covers the tools, which precede it in the cached prefix) and one on
 * the last message, the most stable prefix the next call will repeat; two of the four allowed.
 */
export function chatBody(req: ModelRequest, opts: BodyOptions): Record<string, unknown> {
  const explicit = opts.preset === "openrouter" && opts.caching === "explicit";
  const system = explicit ? { role: "system", content: [{ type: "text", text: req.system, cache_control: EPHEMERAL }] } : { role: "system", content: req.system };
  const last = req.messages.length - 1;
  const messages: Record<string, unknown>[] = [system];
  // The frames of a reply's tool results follow them as one user message (arch D52): image parts
  // then a label per result, so it ends in text. A breakpoint due on the last tool message goes
  // on that message instead.
  let shown: InputBlock[] = [];
  const flush = (breakpoint: boolean) => {
    if (shown.length > 0) messages.push(wireMessage({ role: "user", content: shown }, breakpoint));
    shown = [];
  };
  req.messages.forEach((m, i) => {
    if (m.role !== "tool") flush(false);
    if (m.role === "tool" && m.shown !== undefined) shown.push(...m.shown);
    const trailing = m.role === "tool" && shown.length > 0;
    messages.push(wireMessage(m, explicit && i === last && m.role !== "assistant" && !trailing));
    if (i === last) flush(explicit && m.role === "tool");
  });
  const body: Record<string, unknown> = { model: req.model, messages };
  if (req.tools.length > 0) {
    body.tools = req.tools.map((t) => ({ type: "function", function: { name: t.name, description: t.description, parameters: t.parameters } }));
  }
  body.max_tokens = req.maxTokens;
  if (req.temperature !== undefined) body.temperature = req.temperature;
  if (opts.preset === "openrouter" && req.reasoning) {
    body.reasoning = req.reasoning.maxTokens !== undefined ? { max_tokens: req.reasoning.maxTokens } : { effort: req.reasoning.effort ?? "medium" };
  }
  if (opts.preset === "openrouter" && opts.routing && (opts.routing.dataCollection === "deny" || opts.routing.zdr === true)) {
    body.provider = {
      ...(opts.routing.dataCollection === "deny" ? { data_collection: "deny" } : {}),
      ...(opts.routing.zdr === true ? { zdr: true } : {}),
    };
  }
  body.stream = true;
  // Usage on the last chunk: OpenRouter always sends it (this is a no-op there); local servers
  // need it.
  body.stream_options = { include_usage: true };
  return body;
}
