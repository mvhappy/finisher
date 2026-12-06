import type { HTMLAttributes, ReactNode } from "react";
import { cn } from "../lib/cn.ts";

export type TerminalLine =
  | { kind: "command"; text: string }
  /** The rest of a command that was broken over two lines. */
  | { kind: "continued"; text: string }
  | { kind: "output"; text: string }
  | { kind: "comment"; text: string };

export type TerminalProps = Omit<HTMLAttributes<HTMLElement>, "children" | "title"> & {
  /** Shown in the bar above the lines: a path or a session name. */
  title?: string | undefined;
  lines?: readonly TerminalLine[] | undefined;
  children?: ReactNode;
};

/** A shell session: commands, their output, and comments. */
export function Terminal({ title, lines, className, children, ...rest }: TerminalProps) {
  return (
    <figure
      className={cn("overflow-hidden rounded-panel border border-line bg-room-950 shadow-panel", className)}
      {...rest}
    >
      {title !== undefined ? (
        <figcaption className="type-code flex h-9 items-center border-b border-line-soft px-4 text-xs text-ink-faint">
          {title}
        </figcaption>
      ) : null}
      <pre dir="ltr" className="type-code overflow-x-auto p-4 text-[0.8125rem] leading-[1.7]">
        <code className="block min-w-max [font-size:inherit]">
          {lines?.map((line, index) => (
            <span
              key={index}
              className={cn(
                "block",
                line.kind === "command" && "text-ink before:me-2 before:text-master before:content-['$']",
                line.kind === "continued" && "ps-[3.5ch] text-ink",
                line.kind === "output" && "text-ink-muted",
                line.kind === "comment" && "text-ink-faint",
              )}
              data-line={line.kind}
            >
              {line.text.length > 0 ? line.text : " "}
            </span>
          ))}
          {children}
        </code>
      </pre>
    </figure>
  );
}
