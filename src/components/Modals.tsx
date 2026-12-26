import { useEffect, useRef, useState, type ReactNode } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import * as api from "../lib/tauri";
import {
  backupKindLabel,
  backupPhaseLabel,
  formatBytes,
  formatDateTime,
  isActiveStatus,
} from "../lib/format";
import { useBeebStore } from "../store/useBeebStore";
import type { BackupPhase, BackupSnapshot, RestoreResult, ServerEntry } from "../types/beeb";

const FOCUS_RING =
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary";

const BASE_BUTTON = `inline-flex items-center justify-center gap-gutter-sm rounded px-gutter-lg py-gutter-sm font-body text-label-lg transition-colors duration-[var(--motion-state)] ease-state active:translate-y-px disabled:pointer-events-none disabled:opacity-60 ${FOCUS_RING}`;
const PRIMARY_BUTTON = `${BASE_BUTTON} border-b-2 border-primary-container bg-primary text-on-primary hover:bg-primary-container`;
const SECONDARY_BUTTON = `${BASE_BUTTON} border border-outline-variant border-b-2 bg-surface-container-lowest text-on-surface hover:bg-surface-container-low`;
const DESTRUCTIVE_BUTTON = `${BASE_BUTTON} border border-error/30 bg-error-container text-on-error-container hover:bg-error hover:text-on-error`;

const TEXT_INPUT =
  "w-full rounded border border-outline-variant bg-surface-container-lowest px-gutter-md py-gutter-sm font-body text-body-md text-on-surface placeholder:text-on-surface-variant/70 focus:border-primary focus:outline-none focus:ring-1 focus:ring-primary";

function Modal({
  title,
  icon,
  onClose,
  busy = false,
  children,
}: {
  title: string;
  icon: string;
  onClose: () => void;
  busy?: boolean;
  children: ReactNode;
}) {
  const dialogRef = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) {
      return;
    }
    if (!dialog.open) {
      dialog.showModal();
    }
    return () => {
      if (dialog.open) {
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
          {icon}
        </span>
        <h2 className="font-display text-title-lg text-on-surface">{title}</h2>
      </div>
      <div className="flex max-h-[80vh] flex-col gap-gutter-md overflow-y-auto p-gutter-lg">
        {children}
      </div>
    </dialog>
  );
}

export function EulaModal({
  serverId,
  serverName,
  onClose,
}: {
  serverId: string;
  serverName: string;
  onClose: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function handleAccept() {
    setBusy(true);
    setError(null);
    try {
      await api.acceptEula(serverId);
      await api.startServer(serverId);
      onClose();
    } catch (err) {
      setError(api.beebErrorMessage(err));
      setBusy(false);
    }
  }

  return (
    <Modal title="Accept Minecraft EULA" icon="description" onClose={onClose} busy={busy}>
      <p className="font-body text-body-md text-on-surface-variant">
        Starting <span className="font-body text-label-md text-on-surface">{serverName}</span>{" "}
        requires accepting the{" "}
        <button
          type="button"
          onClick={() => {
            void openUrl("https://aka.ms/MinecraftEULA").catch(() => {});
          }}
          className={`inline font-body text-label-md text-primary underline underline-offset-2 ${FOCUS_RING}`}
        >
          Minecraft End-User License Agreement
        </button>
        .
      </p>
      <p className="font-body text-body-md text-on-surface-variant">
        Beeb will write <span className="font-mono text-mono-sm">eula=true</span> to{" "}
        <span className="font-mono text-mono-sm">eula.txt</span> and start the server.
      </p>
      {error && (
        <p role="alert" className="font-body text-label-sm text-error">
          {error}
        </p>
      )}
      <div className="flex flex-wrap items-center justify-end gap-gutter-sm pt-gutter-xs">
        <button type="button" onClick={onClose} disabled={busy} className={SECONDARY_BUTTON}>
          Cancel
        </button>
        <button
          type="button"
          onClick={() => void handleAccept()}
          disabled={busy}
          className={PRIMARY_BUTTON}
        >
          {busy ? "Starting…" : "Accept & Start Server"}
        </button>
      </div>
    </Modal>
  );
}

export function RemoveServerModal({
  server,
  onClose,
}: {
  server: ServerEntry;
  onClose: () => void;
}) {
  const removeServerLocal = useBeebStore((state) => state.removeServerLocal);
  const [deleteFiles, setDeleteFiles] = useState(false);
  const [confirmName, setConfirmName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const canConfirm = !busy && (!deleteFiles || confirmName === server.name);

  async function handleConfirm() {
    if (!canConfirm) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.removeServer(server.id, deleteFiles);
      removeServerLocal(server.id);
      onClose();
    } catch (err) {
      setError(api.beebErrorMessage(err));
      setBusy(false);
    }
  }

  return (
    <Modal title="Remove server" icon="delete" onClose={onClose} busy={busy}>
      <p className="font-body text-body-md text-on-surface-variant">
        Remove <span className="font-body text-label-md text-on-surface">{server.name}</span> from
        Beeb. By default this only unlinks it from your server list — nothing on disk is deleted.
      </p>

      <label className="flex items-start gap-gutter-sm rounded border border-outline-variant bg-surface-container-low p-gutter-md">
        <input
          type="checkbox"
          checked={deleteFiles}
          disabled={busy}
          onChange={(event) => {
            setDeleteFiles(event.target.checked);
            if (!event.target.checked) {
              setConfirmName("");
            }
            setError(null);
          }}
          className="mt-1 accent-error"
        />
        <span className="flex flex-col gap-gutter-xs">
          <span className="font-body text-label-md text-on-surface">
            Also delete server files from disk
          </span>
          <span className="font-body text-body-md text-on-surface-variant">
            Permanently removes the server folder and everything inside it.
          </span>
        </span>
      </label>

      {deleteFiles ? (
        <>
          <p
            role="alert"
            className="rounded border border-error/30 bg-error-container p-gutter-md font-body text-body-md text-on-error-container"
          >
            This cannot be undone. The server folder{" "}
            <span className="break-all font-mono text-mono-sm">{server.root_dir}</span> will be
            deleted.
          </p>
          <label className="flex flex-col gap-gutter-xs">
            <span className="font-body text-label-md text-on-surface">
              Type <span className="font-mono text-mono-sm">{server.name}</span> to confirm
              deletion
            </span>
            <input
              type="text"
              value={confirmName}
              onChange={(event) => setConfirmName(event.target.value)}
              disabled={busy}
              autoComplete="off"
              spellCheck={false}
              placeholder={server.name}
              className={TEXT_INPUT}
            />
          </label>
        </>
      ) : (
        <p className="font-body text-body-md text-on-surface-variant">
          Server folder:{" "}
          <span className="break-all font-mono text-mono-sm text-on-surface">
            {server.root_dir}
          </span>
        </p>
      )}

      {error && (
        <p role="alert" className="font-body text-label-sm text-error">
          {error}
        </p>
      )}

      <div className="flex flex-wrap items-center justify-end gap-gutter-sm pt-gutter-xs">
        <button type="button" onClick={onClose} disabled={busy} className={SECONDARY_BUTTON}>
          Cancel
        </button>
        <button
          type="button"
          onClick={() => void handleConfirm()}
          disabled={!canConfirm}
          className={DESTRUCTIVE_BUTTON}
        >
          {busy ? "Removing…" : deleteFiles ? "Delete Server & Files" : "Remove from Beeb"}
        </button>
      </div>
    </Modal>
  );
}

export function RestoreBackupModal({
  serverId,
  backup,
  onClose,
  onRestored,
}: {
  serverId: string;
  backup: BackupSnapshot;
  onClose: () => void;
  onRestored?: () => void;
}) {
  const status = useBeebStore((state) => state.statuses[serverId] ?? "stopped");
  const isRunning = isActiveStatus(status);
  const [busy, setBusy] = useState(false);
  const [phase, setPhase] = useState<BackupPhase | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<RestoreResult | null>(null);

  async function handleRestore() {
    setBusy(true);
    setError(null);
    setResult(null);
    setPhase("preparing");
    let unlisten: UnlistenFn | null = null;
    try {
      unlisten = await api.onBackupProgress((event) => {
        if (event.server_id === serverId && event.operation === "restore") {
          setPhase(event.phase);
        }
      });
      const restoreResult = await api.restoreBackup(serverId, backup.file_name);
      setResult(restoreResult);
      setPhase("completed");
      onRestored?.();
    } catch (err) {
      setError(api.beebErrorMessage(err));
      setPhase(null);
    } finally {
      if (unlisten) {
        unlisten();
      }
      setBusy(false);
    }
  }

  if (result) {
    return (
      <Modal title="Backup restored" icon="inventory_2" onClose={onClose}>
        <p className="flex items-center gap-gutter-sm font-body text-label-lg text-secondary">
          <span className="material-symbols-outlined text-title-lg" aria-hidden="true">
            check_circle
          </span>
          <span>Backup restored</span>
        </p>
        <dl className="grid grid-cols-[auto_1fr] gap-x-gutter-md gap-y-gutter-xs font-body text-body-md">
          <dt className="text-on-surface-variant">Safety copy</dt>
          <dd className="break-all font-mono text-mono-sm text-on-surface">
            {result.safety_backup ?? "None"}
          </dd>
          <dt className="text-on-surface-variant">Server</dt>
          <dd className="text-on-surface">
            {result.restarted
              ? "Restarted"
              : result.was_running
                ? "Not restarted"
                : "Stayed stopped"}
          </dd>
        </dl>
        {result.restart_error && (
          <p
            role="alert"
            className="rounded border border-error/30 bg-error-container p-gutter-md font-body text-body-md text-on-error-container"
          >
            World restored, but restarting the server failed: {result.restart_error}
          </p>
        )}
        <div className="flex justify-end pt-gutter-xs">
          <button type="button" onClick={onClose} className={PRIMARY_BUTTON}>
            Close
          </button>
        </div>
      </Modal>
    );
  }

  return (
    <Modal title="Restore backup" icon="settings_backup_restore" onClose={onClose} busy={busy}>
      <div className="flex flex-col gap-gutter-xs rounded border border-outline-variant bg-surface-container-low p-gutter-md">
        <div className="flex flex-wrap items-center gap-gutter-sm">
          <span className="break-all font-mono text-mono-sm text-on-surface">
            {backup.file_name}
          </span>
          <span className="inline-flex items-center rounded-full bg-surface-variant px-gutter-sm py-gutter-xs font-body text-label-sm text-on-surface-variant">
            {backupKindLabel(backup.kind)}
          </span>
        </div>
        <span className="font-mono text-mono-sm tabular-nums text-on-surface-variant">
          {formatDateTime(backup.created_at)} · {formatBytes(backup.size_bytes)}
        </span>
      </div>

      <ol className="flex list-decimal flex-col gap-gutter-xs pl-gutter-lg font-body text-body-md text-on-surface-variant">
        <li>
          {isRunning
            ? "The running server is stopped gracefully before the restore."
            : "The server is currently stopped and stays stopped."}
        </li>
        <li>A pre-restore safety copy of the current world is created first.</li>
        <li>The world folders are replaced from this archive.</li>
        <li>The server is restarted automatically only if it was running.</li>
      </ol>

      {busy && (
        <div
          role="status"
          className="flex items-center gap-gutter-sm rounded border border-outline-variant bg-surface-container-low p-gutter-md"
        >
          <span className="material-symbols-outlined text-title-lg text-primary" aria-hidden="true">
            hourglass_top
          </span>
          <span className="font-body text-body-md text-on-surface">
            {backupPhaseLabel(phase ?? "preparing")}
          </span>
        </div>
      )}

      {error && (
        <p role="alert" className="font-body text-label-sm text-error">
          {error}
        </p>
      )}

      <div className="flex flex-wrap items-center justify-end gap-gutter-sm pt-gutter-xs">
        <button type="button" onClick={onClose} disabled={busy} className={SECONDARY_BUTTON}>
          Cancel
        </button>
        <button
          type="button"
          onClick={() => void handleRestore()}
          disabled={busy}
          className={PRIMARY_BUTTON}
        >
          {busy ? "Restoring…" : "Restore Backup"}
        </button>
      </div>
    </Modal>
  );
}
