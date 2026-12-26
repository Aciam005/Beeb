import { useEffect, useRef, type ReactNode } from "react";

export const FOCUS_RING =
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary";

const BASE_BUTTON = `inline-flex items-center justify-center gap-gutter-sm rounded px-gutter-lg py-gutter-sm font-body text-label-lg transition-colors duration-[var(--motion-state)] ease-state active:translate-y-px disabled:pointer-events-none disabled:opacity-60 ${FOCUS_RING}`;

export const PRIMARY_BUTTON = `${BASE_BUTTON} border-b-2 border-primary-container bg-primary text-on-primary hover:bg-primary-container`;
export const SECONDARY_BUTTON = `${BASE_BUTTON} border border-outline-variant border-b-2 bg-surface-container-lowest text-on-surface hover:bg-surface-container-low`;
export const DESTRUCTIVE_BUTTON = `${BASE_BUTTON} border border-error/30 bg-error-container text-on-error-container hover:bg-error hover:text-on-error`;

export const INPUT_CLASS =
  "w-full rounded border border-outline-variant bg-surface-container-lowest px-gutter-md py-gutter-sm font-body text-body-md text-on-surface placeholder:text-on-surface-variant/70 focus:border-primary focus:outline-none focus:ring-1 focus:ring-primary disabled:opacity-60";

export const CARD = "rounded-md border border-outline-variant bg-surface-container-lowest";

export const ICON_BUTTON = `inline-flex h-8 w-8 shrink-0 items-center justify-center rounded border border-outline-variant bg-surface-container-lowest text-on-surface-variant transition-colors duration-[var(--motion-state)] ease-state hover:bg-surface-container hover:text-on-surface disabled:pointer-events-none disabled:opacity-50 ${FOCUS_RING}`;

export const TAB_BUTTON = `rounded-full px-gutter-md py-gutter-xs font-body text-label-md transition-colors duration-[var(--motion-state)] ease-state disabled:pointer-events-none disabled:opacity-60 ${FOCUS_RING}`;

export function tabClass(active: boolean): string {
  return `${TAB_BUTTON} ${
    active
      ? "bg-surface-variant text-primary"
      : "text-on-surface-variant hover:bg-surface-container hover:text-on-surface"
  }`;
}

export function ConfirmDialog({
  title,
  message,
  confirmLabel,
  busy = false,
  destructive = true,
  onConfirm,
  onClose,
}: {
  title: string;
  message: ReactNode;
  confirmLabel: string;
  busy?: boolean;
  destructive?: boolean;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const dialogRef = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (dialog && !dialog.open) {
      dialog.showModal();
    }
    return () => {
      if (dialog?.open) {
        dialog.close();
      }
    };
  }, []);

  return (
    <dialog
      ref={dialogRef}
      aria-label={title}
      onCancel={(event) => {
        event.preventDefault();
        if (!busy) {
          onClose();
        }
      }}
      onClick={(event) => {
        if (event.target === dialogRef.current && !busy) {
          onClose();
        }
      }}
      className="m-auto w-[min(28rem,calc(100vw-2rem))] overflow-hidden rounded-lg border border-outline-variant bg-surface-container-lowest p-0 text-on-surface backdrop:bg-black/50"
    >
      <div className="flex items-center gap-gutter-sm border-b border-outline-variant px-gutter-lg py-gutter-md">
        <span className="material-symbols-outlined text-title-lg text-primary" aria-hidden="true">
          help
        </span>
        <h2 className="font-display text-title-lg text-on-surface">{title}</h2>
      </div>
      <div className="flex flex-col gap-gutter-md p-gutter-lg">
        <div className="font-body text-body-md text-on-surface-variant">{message}</div>
        <div className="flex flex-wrap items-center justify-end gap-gutter-sm pt-gutter-xs">
          <button type="button" onClick={onClose} disabled={busy} className={SECONDARY_BUTTON}>
            Cancel
          </button>
          <button
            type="button"
            onClick={onConfirm}
            disabled={busy}
            className={destructive ? DESTRUCTIVE_BUTTON : PRIMARY_BUTTON}
          >
            {busy ? "Working…" : confirmLabel}
          </button>
        </div>
      </div>
    </dialog>
  );
}

export function Toast({
  message,
  tone = "success",
  onDismiss,
}: {
  message: string;
  tone?: "success" | "error";
  onDismiss: () => void;
}) {
  const dismissRef = useRef(onDismiss);
  dismissRef.current = onDismiss;

  useEffect(() => {
    const timer = window.setTimeout(() => dismissRef.current(), 3000);
    return () => window.clearTimeout(timer);
  }, [message]);

  return (
    <div
      role="status"
      className={`fixed bottom-gutter-xl right-gutter-xl z-50 flex max-w-sm items-center gap-gutter-sm rounded-md border px-gutter-md py-gutter-sm font-body text-body-md shadow-lg ${
        tone === "success"
          ? "border-secondary/30 bg-secondary-container text-on-secondary-container"
          : "border-error/30 bg-error-container text-on-error-container"
      }`}
    >
      <span className="material-symbols-outlined text-title-lg" aria-hidden="true">
        {tone === "success" ? "check_circle" : "error"}
      </span>
      <span>{message}</span>
    </div>
  );
}
