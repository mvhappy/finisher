import { useId, type InputHTMLAttributes, type ReactNode } from "react";
import { cn } from "../lib/cn.ts";

export type InputProps = Omit<InputHTMLAttributes<HTMLInputElement>, "size"> & {
  size?: "md" | "lg" | undefined;
  invalid?: boolean | undefined;
};

/** A single-line text input. */
export function Input({ size = "md", invalid = false, className, ...rest }: InputProps) {
  return (
    <input
      className={cn(
        "w-full rounded-control border bg-field px-3 text-ink placeholder:text-ink-faint",
        "transition-colors duration-quick ease-out hover:border-line-strong",
        "focus-visible:border-focus focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-focus/30",
        // An invalid field stays red while it has focus: that is when its error is being read.
        "aria-invalid:focus-visible:border-branch-red aria-invalid:focus-visible:ring-branch-red/30",
        // A field that cannot be edited is flat: no well to type into.
        "read-only:bg-field-readonly read-only:text-ink-readonly read-only:hover:border-line disabled:cursor-not-allowed",
        size === "md" ? "h-(--control-md) text-sm" : "h-(--control-lg) text-base",
        invalid ? "border-branch-red" : "border-line",
        className,
      )}
      aria-invalid={invalid ? true : undefined}
      {...rest}
    />
  );
}

export type FieldProps = Omit<InputProps, "id"> & {
  label: string;
  /** Help shown under the input, in `hint` so it reads on any surface a field sits on. */
  hint?: ReactNode;
  /** An error for this field. Replaces the hint and marks the input invalid. */
  error?: ReactNode;
  /** Hides the label visually; it stays available to screen readers. */
  hideLabel?: boolean | undefined;
  id?: string | undefined;
};

/** An input with its label, help text and error wired together. */
export function Field({ label, hint, error, hideLabel = false, id, className, ...input }: FieldProps) {
  const generated = useId();
  const inputId = id ?? generated;
  const noteId = `${inputId}-note`;
  const hasError = error !== undefined && error !== null && error !== false;
  const note = hasError ? error : hint;
  return (
    <div className={cn("grid gap-1.5", className)}>
      <label htmlFor={inputId} className={cn("type-label text-ink-muted", hideLabel && "sr-only")}>
        {label}
      </label>
      <Input
        id={inputId}
        invalid={hasError}
        aria-describedby={note !== undefined && note !== null && note !== false ? noteId : undefined}
        {...input}
      />
      {note !== undefined && note !== null && note !== false ? (
        <p id={noteId} className={cn("text-xs", hasError ? "text-branch-red" : "text-hint")}>
          {note}
        </p>
      ) : null}
    </div>
  );
}
