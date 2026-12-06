import { Toast as Base } from "@base-ui/react/toast";
import type { ReactNode } from "react";
import { cn } from "../lib/cn.ts";
import { hueStyle, type Hue } from "../lib/hue.ts";
import { TOUCH_AREA } from "../lib/styles.ts";
import { Icon } from "./Icon.tsx";

/** What a toast reports. It picks the colour of the marker on its edge. */
export type ToastTone = "neutral" | "ok" | "warn" | "danger" | "info";

const TONE_HUE: Record<Exclude<ToastTone, "neutral">, Hue> = {
  ok: "green",
  warn: "master",
  danger: "red",
  info: "cyan",
};

/** Adds, updates and closes toasts from inside a `ToastProvider`. Pass a tone as `type`. */
export const useToast = Base.useToastManager;

/** A manager for adding toasts from outside React; hand it to `ToastProvider`. */
export const createToastManager = Base.createToastManager;

export type ToastProviderProps = Base.Provider.Props & {
  /** Names the region the toasts appear in, e.g. "Notifications". */
  label: string;
  /** Name of each toast's close button. */
  closeLabel: string;
  /** Classes for the corner the stack sits in. */
  className?: string | undefined;
  children?: ReactNode;
};

/**
 * Holds the toast stack. A new toast wipes in at the bottom and the others
 * ripple up to make room.
 */
export function ToastProvider({ label, closeLabel, className, children, ...rest }: ToastProviderProps) {
  return (
    <Base.Provider {...rest}>
      {children}
      <Base.Portal>
        <Base.Viewport
          aria-label={label}
          className={cn(
            "fixed end-4 bottom-[max(1rem,env(safe-area-inset-bottom))] z-(--z-toast) w-[min(22rem,calc(100vw-2rem))] outline-none",
            className,
          )}
        >
          <ToastList closeLabel={closeLabel} />
        </Base.Viewport>
      </Base.Portal>
    </Base.Provider>
  );
}

function ToastList({ closeLabel }: { closeLabel: string }) {
  const { toasts } = Base.useToastManager();
  return toasts.map((toast) => {
    const tone = toast.type !== undefined && toast.type in TONE_HUE ? (toast.type as keyof typeof TONE_HUE) : undefined;
    return (
      <Base.Root
        key={toast.id}
        toast={toast}
        className="toast-stack rounded-panel border border-line bg-room-800 text-ink shadow-panel select-none focus-visible:rounded-panel"
        style={tone === undefined ? undefined : hueStyle(TONE_HUE[tone])}
      >
        <Base.Content className="flex items-start gap-3 p-3 ps-4">
          {tone !== undefined ? (
            <span aria-hidden="true" className="absolute inset-y-3 start-0 w-[3px] rounded-e-full bg-(--hue)" />
          ) : null}
          <div className="grid min-w-0 flex-1 gap-0.5">
            <Base.Title className="type-ui text-ink" />
            <Base.Description className="text-sm text-ink-muted" />
            <Base.Action className="type-ui mt-1.5 justify-self-start rounded-control text-master underline underline-offset-4 hover:text-master-bright" />
          </div>
          <Base.Close
            aria-label={closeLabel}
            className={cn(
              "-me-1 -mt-1 grid size-7 shrink-0 place-items-center rounded-control text-ink-muted transition-colors duration-quick hover:bg-room-600 hover:text-ink",
              TOUCH_AREA,
            )}
          >
            <Icon name="close" className="size-4" />
          </Base.Close>
        </Base.Content>
      </Base.Root>
    );
  });
}
