import { Dialog as Base } from "@base-ui/react/dialog";
import { cn } from "../lib/cn.ts";
import { TOUCH_SIZE, type WithClassName } from "../lib/styles.ts";
import { Icon } from "./Icon.tsx";

export type DialogProps = Base.Root.Props;

/** A modal sheet. Compose with `DialogTrigger` and `DialogContent`. */
export function Dialog(props: DialogProps) {
  return <Base.Root {...props} />;
}

export type DialogTriggerProps = WithClassName<Base.Trigger.Props>;

/** Opens the dialog. Pass `render={<Button />}` to use a styled button. */
export function DialogTrigger(props: DialogTriggerProps) {
  return <Base.Trigger {...props} />;
}

export type DialogContentProps = WithClassName<Base.Popup.Props> & {
  /** Name of the corner close button. Leave out to draw no corner button. */
  closeLabel?: string | undefined;
};

/**
 * The sheet itself, above a dimmed room. It opens like a gate and cuts closed.
 * On a phone it sits at the bottom of the screen, where a thumb reaches its
 * buttons; on anything wider it is centred.
 */
export function DialogContent({ className, children, closeLabel, ...rest }: DialogContentProps) {
  return (
    <Base.Portal>
      <Base.Backdrop className="fixed inset-0 z-(--z-overlay) bg-room-950/80" />
      <Base.Popup
        className={cn(
          "gate-wipe fixed left-1/2 z-(--z-overlay) grid w-[min(30rem,calc(100vw-2rem))] -translate-x-1/2 gap-4",
          "max-sm:bottom-[max(1rem,env(safe-area-inset-bottom))] sm:top-1/2 sm:-translate-y-1/2",
          "max-h-[calc(100dvh-2rem)] overflow-y-auto rounded-sheet border border-line bg-room-850 p-5 text-ink shadow-sheet outline-none sm:p-6",
          className,
        )}
        {...rest}
      >
        {children}
        {closeLabel !== undefined ? (
          <Base.Close
            aria-label={closeLabel}
            className={cn(
              "absolute end-3 top-3 grid size-8 place-items-center rounded-control text-ink-muted transition-colors duration-quick hover:bg-room-700 hover:text-ink",
              TOUCH_SIZE,
              "pointer-coarse:end-2 pointer-coarse:top-2",
            )}
          >
            <Icon name="close" />
          </Base.Close>
        ) : null}
      </Base.Popup>
    </Base.Portal>
  );
}

export type DialogTitleProps = WithClassName<Base.Title.Props>;

export function DialogTitle({ className, ...rest }: DialogTitleProps) {
  return <Base.Title className={cn("type-subhead pe-10 text-ink", className)} {...rest} />;
}

export type DialogDescriptionProps = WithClassName<Base.Description.Props>;

export function DialogDescription({ className, ...rest }: DialogDescriptionProps) {
  return <Base.Description className={cn("text-sm text-ink-muted", className)} {...rest} />;
}

export type DialogCloseProps = WithClassName<Base.Close.Props>;

/** Closes the dialog. Pass `render={<Button />}` to use a styled button. */
export function DialogClose(props: DialogCloseProps) {
  return <Base.Close {...props} />;
}
