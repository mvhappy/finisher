import type { FormHTMLAttributes, HTMLAttributes, KeyboardEvent, ReactNode, Ref } from "react";
import { cn } from "../lib/cn.ts";
import { hueStyle, type Hue } from "../lib/hue.ts";
import { TOUCH_SIZE } from "../lib/styles.ts";
import { useFocusOnSettle } from "../lib/useFocusOnSettle.ts";
import { Badge } from "./Badge.tsx";
import { Button } from "./Button.tsx";
import { Icon } from "./Icon.tsx";
import { WorkingDot } from "./WorkingDot.tsx";

export type ConversationProps = HTMLAttributes<HTMLDivElement> & {
  /** Names the conversation for screen readers. */
  label: string;
  /** The scrolling element, e.g. to keep the newest message in view. */
  ref?: Ref<HTMLDivElement> | undefined;
};

/**
 * The agent conversation: messages, tool calls and cards, newest last. Give it
 * a height and `overflow-y-auto` to make it scroll; its children keep their
 * size instead of being squeezed.
 */
export function Conversation({ label, className, ...rest }: ConversationProps) {
  return <div role="log" aria-label={label} className={cn("relative flex flex-col gap-3 *:shrink-0", className)} {...rest} />;
}

export type MessageProps = Omit<HTMLAttributes<HTMLDivElement>, "children"> & {
  /** Who wrote it. A person's message sits in a bubble; an agent's is set plain under its name. */
  from: "person" | "agent";
  /** The writer's name. */
  author: string;
  /** For an agent: the hue of the branch it works on. */
  hue?: Hue | undefined;
  /** When it was sent, already formatted. */
  time?: string | undefined;
  children?: ReactNode;
};

/** One message in the conversation. */
export function Message({ from, author, hue = "cyan", time, className, style, children, ...rest }: MessageProps) {
  if (from === "person") {
    return (
      <div className={cn("ms-auto max-w-[88%] rounded-panel rounded-ee-[0.1875rem] bg-room-700 px-3 py-2 text-sm wrap-anywhere whitespace-pre-line text-ink", className)} style={style} {...rest}>
        <span className="sr-only">{author}: </span>
        {children}
      </div>
    );
  }
  return (
    <div className={cn("grid grid-cols-1 gap-1 text-sm text-ink", className)} style={{ ...hueStyle(hue), ...style }} {...rest}>
      <div className="type-label flex items-center gap-1.5 text-ink-muted">
        <span aria-hidden="true" className="size-2 rounded-full bg-(--hue)" />
        <span className="text-(color:--hue)">{author}</span>
        {time !== undefined ? <span className="type-code ms-auto text-[0.6875rem] font-normal">{time}</span> : null}
      </div>
      <div className="grid grid-cols-1 gap-2">{children}</div>
    </div>
  );
}

export type ToolCallStatus = "running" | "done" | "failed";

export type ToolCallRowProps = Omit<HTMLAttributes<HTMLDivElement>, "children"> & {
  /** The command the agent ran, as it typed it. */
  command: string;
  status?: ToolCallStatus | undefined;
  /** The status in words, for screen readers. */
  statusLabel: string;
  /** Shown at the end: how long it took, or a result count. */
  detail?: ReactNode;
};

/**
 * One tool call by an agent: the command and how it went. While it runs, the
 * dot at its end fills with a wipe, in the agent's hue when the row sits in a
 * `Message` (or anything else that sets `--hue`).
 */
export function ToolCallRow({ command, status = "done", statusLabel, detail, className, ...rest }: ToolCallRowProps) {
  return (
    <div
      className={cn("flex h-8 items-center gap-2 rounded-control border border-line-soft bg-room-950 px-2", className)}
      data-status={status}
      {...rest}
    >
      <Icon name="terminal" className="size-4 text-ink-faint" />
      <code dir="ltr" className="type-code min-w-0 flex-1 truncate text-xs text-ink-muted rtl:text-right">
        {command}
      </code>
      {detail !== undefined && detail !== null ? (
        <bdi className="type-code shrink-0 text-[0.6875rem] text-ink-faint">{detail}</bdi>
      ) : null}
      {status === "running" ? (
        <WorkingDot role="img" aria-label={statusLabel} className="mx-1" />
      ) : (
        <Icon
          name={status === "done" ? "check" : "close"}
          title={statusLabel}
          className={cn("size-4", status === "done" ? "text-ink-faint" : "text-branch-red")}
        />
      )}
    </div>
  );
}

export type ApprovalState = "pending" | "allowed" | "denied";

export type ApprovalCardProps = Omit<HTMLAttributes<HTMLDivElement>, "title"> & {
  /** What the agent asks to do, as a question or a sentence. */
  title: ReactNode;
  /** The exact command or path the approval covers. */
  command?: string | undefined;
  state?: ApprovalState | undefined;
  /** The decision in words, shown once decided. */
  stateLabel?: string | undefined;
  allowLabel?: string | undefined;
  denyLabel?: string | undefined;
  onAllow?: (() => void) | undefined;
  onDeny?: (() => void) | undefined;
  /** More choices beside allow and deny, e.g. "Always allow". */
  children?: ReactNode;
};

/**
 * An agent waiting for permission. The question is the person's to answer, so
 * it is amber. Once answered the buttons go and focus moves to the card.
 */
export function ApprovalCard({
  title,
  command,
  state = "pending",
  stateLabel,
  allowLabel,
  denyLabel,
  onAllow,
  onDeny,
  className,
  children,
  ...rest
}: ApprovalCardProps) {
  const pending = state === "pending";
  const card = useFocusOnSettle<HTMLDivElement>(!pending);
  return (
    <div
      ref={card}
      tabIndex={-1}
      className={cn(
        "grid gap-2 rounded-panel border p-3 focus-visible:rounded-panel",
        pending ? "border-master/60 bg-master-wash" : "border-line bg-room-850",
        className,
      )}
      data-state={state}
      {...rest}
    >
      <div className="flex items-start gap-2">
        <Icon name={pending ? "lock" : state === "allowed" ? "accept" : "reject"} className={cn("mt-px size-4", pending ? "text-master" : "text-ink-muted")} />
        <p className="type-ui min-w-0 flex-1 text-ink">{title}</p>
        {!pending && stateLabel !== undefined ? <Badge tone={state === "allowed" ? "green" : "red"}>{stateLabel}</Badge> : null}
      </div>
      {command !== undefined ? (
        <code dir="ltr" className="type-code block overflow-x-auto rounded-control bg-room-950 px-2 py-1.5 text-xs whitespace-nowrap text-ink-muted rtl:text-right">
          {command}
        </code>
      ) : null}
      {pending ? (
        <div className="flex flex-wrap justify-end gap-2">
          {children}
          {denyLabel !== undefined ? (
            <Button variant="ghost" size="sm" onClick={onDeny}>
              {denyLabel}
            </Button>
          ) : null}
          {allowLabel !== undefined ? (
            <Button size="sm" onClick={onAllow}>
              {allowLabel}
            </Button>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

export type ComposerProps = Omit<FormHTMLAttributes<HTMLFormElement>, "children"> & {
  /** Names the text box for screen readers. */
  label: string;
  placeholder?: string | undefined;
  /** Names the send button. */
  sendLabel: string;
  /** The form field name of the text box. */
  name?: string | undefined;
  disabled?: boolean | undefined;
};

/** Enter sends; with Shift it starts a new line. A key pressed while composing a character is left alone. */
function sendOnEnter(event: KeyboardEvent<HTMLTextAreaElement>) {
  if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
  event.preventDefault();
  event.currentTarget.form?.requestSubmit();
}

/** The box a person writes to an agent in. Enter sends the message, Shift and Enter start a new line. */
export function Composer({ label, placeholder, sendLabel, name = "message", disabled, className, ...rest }: ComposerProps) {
  return (
    <form
      className={cn(
        "flex items-end gap-2 rounded-panel border border-line bg-room-950 p-1.5 ps-3 focus-within:border-master",
        className,
      )}
      {...rest}
    >
      <textarea
        name={name}
        rows={1}
        aria-label={label}
        placeholder={placeholder}
        disabled={disabled}
        enterKeyHint="send"
        onKeyDown={sendOnEnter}
        className="field-sizing-content max-h-32 min-h-8 flex-1 resize-none bg-transparent py-1.5 text-sm text-ink outline-none placeholder:text-ink-faint pointer-coarse:min-h-10 pointer-coarse:py-2.5"
      />
      <button
        type="submit"
        aria-label={sendLabel}
        disabled={disabled}
        className={cn(
          "grid size-8 shrink-0 place-items-center rounded-control bg-room-600 text-ink transition-colors duration-quick hover:bg-ink hover:text-room-950 disabled:opacity-45",
          TOUCH_SIZE,
        )}
      >
        <Icon name="arrow-up" className="size-4" strokeWidth={2} />
      </button>
    </form>
  );
}
