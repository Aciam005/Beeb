import { useEffect, useState } from "react";
import * as api from "../lib/tauri";
import {
  backupKindLabel,
  backupPhaseLabel,
  formatBytes,
  formatDateTime,
  formatRelativeTime,
} from "../lib/format";
import { useBeebStore } from "../store/useBeebStore";
import type { BackupKind, BackupOperation, BackupPhase, BackupSnapshot, ServerEntry } from "../types/beeb";
import { ConfirmDialog, CARD, ICON_BUTTON, INPUT_CLASS, PRIMARY_BUTTON, SECONDARY_BUTTON } from "../components/ui";
import { RestoreBackupModal } from "../components/Modals";

interface ActiveProgress {
  operation: BackupOperation;
  phase: BackupPhase;
  fraction: number | null;
}

function parsePositiveInteger(value: string, max: number): number | null {
  const trimmed = value.trim();
  if (!/^\d+$/.test(trimmed)) {
    return null;
  }
  const parsed = Number(trimmed);
  return Number.isSafeInteger(parsed) && parsed >= 1 && parsed <= max ? parsed : null;
}

function sortSnapshots(list: BackupSnapshot[]): BackupSnapshot[] {
  return [...list].sort(
    (left, right) =>
      Date.parse(right.created_at) - Date.parse(left.created_at) ||
      right.file_name.localeCompare(left.file_name),
  );
}

function kindBadgeClass(kind: BackupKind): string {
  switch (kind) {
    case "auto":
      return "bg-secondary-container text-on-secondary-container";
    case "manual":
      return "bg-primary-container text-on-primary-container";
    case "pre_restore":
      return "bg-error-container text-on-error-container";
  }
}

export function BackupsView({ server }: { server: ServerEntry }) {
  const status = useBeebStore((state) => state.statuses[server.id] ?? "stopped");
  const replaceServerLocal = useBeebStore((state) => state.replaceServerLocal);

  const [snapshots, setSnapshots] = useState<BackupSnapshot[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [retry, setRetry] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<"create" | "delete" | null>(null);
  const [progress, setProgress] = useState<ActiveProgress | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<BackupSnapshot | null>(null);
  const [restoreTarget, setRestoreTarget] = useState<BackupSnapshot | null>(null);

  const [editingPolicy, setEditingPolicy] = useState(false);
  const [policyEnabled, setPolicyEnabled] = useState(server.backup_policy.enabled);
  const [policyInterval, setPolicyInterval] = useState(String(server.backup_policy.interval_hours));
  const [policyRetention, setPolicyRetention] = useState(String(server.backup_policy.retention_count));
  const [policyPending, setPolicyPending] = useState(false);
  const [policyError, setPolicyError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoaded(false);
    setLoadError(null);
    api
      .listBackups(server.id)
      .then((list) => {
        if (!cancelled) {
          setSnapshots(sortSnapshots(list));
          setLoaded(true);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setLoadError(api.beebErrorMessage(err));
          setLoaded(true);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [retry, server.id]);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | null = null;
    api
      .onBackupProgress((event) => {
        if (event.server_id !== server.id) {
          return;
        }
        if (event.phase === "completed" || event.phase === "failed") {
          setProgress(null);
          api
            .listBackups(server.id)
            .then((list) => {
              if (!cancelled) {
                setSnapshots(sortSnapshots(list));
                setLoaded(true);
                setLoadError(null);
              }
            })
            .catch(() => {});
        } else {
          setProgress({
            operation: event.operation,
            phase: event.phase,
            fraction: event.fraction,
          });
        }
      })
      .then((stop) => {
        if (cancelled) {
          stop();
        } else {
          unlisten = stop;
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [server.id]);

  function startEditPolicy() {
    setPolicyEnabled(server.backup_policy.enabled);
    setPolicyInterval(String(server.backup_policy.interval_hours));
    setPolicyRetention(String(server.backup_policy.retention_count));
    setPolicyError(null);
    setEditingPolicy(true);
  }

  async function savePolicy() {
    const interval = parsePositiveInteger(policyInterval, 4_294_967_295);
    const retention = parsePositiveInteger(policyRetention, 4_294_967_295);
    if (interval === null) {
      setPolicyError("Interval must be a whole number of at least 1 hour.");
      return;
    }
    if (retention === null) {
      setPolicyError("Retention must be a whole number of at least 1 snapshot.");
      return;
    }
    setPolicyPending(true);
    setPolicyError(null);
    try {
      const updated = await api.updateBackupPolicy(server.id, {
        enabled: policyEnabled,
        interval_hours: interval,
        retention_count: retention,
      });
      replaceServerLocal(updated);
      setEditingPolicy(false);
    } catch (err) {
      setPolicyError(api.beebErrorMessage(err));
    } finally {
      setPolicyPending(false);
    }
  }

  async function createSnapshot() {
    if (busy || progress || status === "starting" || status === "stopping") {
      return;
    }
    setBusy("create");
    setError(null);
    try {
      const snapshot = await api.createBackup(server.id);
      setSnapshots((current) =>
        sortSnapshots([snapshot, ...current.filter((item) => item.file_name !== snapshot.file_name)]),
      );
      setLoaded(true);
    } catch (err) {
      setError(api.beebErrorMessage(err));
    } finally {
      setBusy(null);
      setProgress(null);
    }
  }

  async function deleteSnapshot(snapshot: BackupSnapshot) {
    if (busy || progress) {
      return;
    }
    setBusy("delete");
    setError(null);
    try {
      await api.deleteBackup(server.id, snapshot.file_name);
      setSnapshots((current) => current.filter((item) => item.file_name !== snapshot.file_name));
    } catch (err) {
      setError(api.beebErrorMessage(err));
    } finally {
      setBusy(null);
    }
  }

  const storageUsed = snapshots.reduce((total, item) => total + item.size_bytes, 0);
  const latest = snapshots[0] ?? null;
  const operationBlocked = busy !== null || progress !== null || status === "starting" || status === "stopping";
  const backupPath = `${server.root_dir.replace(/[\\/]+$/, "")}/backups`;

  return (
    <section className="flex flex-col gap-gutter-md">
      <div className="flex flex-wrap items-start justify-between gap-gutter-md">
        <div className="flex min-w-0 flex-col gap-gutter-xs">
          <h2 className="font-display text-title-lg text-on-surface">Backup &amp; Restore</h2>
          <span className="break-all font-mono text-mono-sm text-on-surface-variant">{backupPath}</span>
        </div>
        <button
          type="button"
          onClick={() => void createSnapshot()}
          disabled={operationBlocked || !loaded}
          className={PRIMARY_BUTTON}
        >
          <span className="material-symbols-outlined text-body-lg" aria-hidden="true">
            add_circle
          </span>
          <span>
            {busy === "create"
              ? "Creating Snapshot…"
              : progress?.operation === "backup"
                ? "Backing Up…"
                : "Create Snapshot"}
          </span>
        </button>
      </div>

      {error && (
        <p role="alert" className="rounded border border-error/30 bg-error-container px-gutter-md py-gutter-sm font-body text-body-md text-on-error-container">
          {error}
        </p>
      )}

      {loadError && (
        <div role="alert" className="flex flex-wrap items-center justify-between gap-gutter-sm rounded border border-error/30 bg-error-container px-gutter-md py-gutter-sm font-body text-body-md text-on-error-container">
          <span>{loadError}</span>
          <button
            type="button"
            onClick={() => setRetry((value) => value + 1)}
            className="rounded border border-error/30 px-gutter-sm py-gutter-xs font-body text-label-md hover:bg-error/10"
          >
            Retry
          </button>
        </div>
      )}

      <div className="grid gap-gutter-md lg:grid-cols-3">
        <article className={`${CARD} flex flex-col gap-gutter-sm p-gutter-lg`}>
          <header className="flex items-center justify-between gap-gutter-sm">
            <h3 className="font-body text-label-md text-on-surface-variant">Auto-Backup</h3>
            {!editingPolicy && (
              <span
                className={`inline-flex items-center gap-gutter-xs rounded-full px-gutter-sm py-gutter-xs font-body text-label-sm ${
                  server.backup_policy.enabled
                    ? "bg-secondary-container text-on-secondary-container"
                    : "bg-surface-container-high text-on-surface-variant"
                }`}
              >
                {server.backup_policy.enabled ? "Active" : "Paused"}
              </span>
            )}
          </header>

          {editingPolicy ? (
            <div className="flex flex-col gap-gutter-sm">
              <label className="flex items-center gap-gutter-sm font-body text-body-md text-on-surface">
                <input
                  type="checkbox"
                  checked={policyEnabled}
                  disabled={policyPending}
                  onChange={(event) => setPolicyEnabled(event.target.checked)}
                  className="accent-primary"
                />
                <span>Automatic backups enabled</span>
              </label>
              <div className="grid grid-cols-2 gap-gutter-sm">
                <label className="flex flex-col gap-gutter-xs">
                  <span className="font-body text-label-sm text-on-surface-variant">Every (hours)</span>
                  <input
                    type="number"
                    min={1}
                    step={1}
                    value={policyInterval}
                    disabled={policyPending}
                    onChange={(event) => setPolicyInterval(event.target.value)}
                    className={`${INPUT_CLASS} font-mono text-mono-sm tabular-nums`}
                  />
                </label>
                <label className="flex flex-col gap-gutter-xs">
                  <span className="font-body text-label-sm text-on-surface-variant">Keep Auto</span>
                  <input
                    type="number"
                    min={1}
                    step={1}
                    value={policyRetention}
                    disabled={policyPending}
                    onChange={(event) => setPolicyRetention(event.target.value)}
                    className={`${INPUT_CLASS} font-mono text-mono-sm tabular-nums`}
                  />
                </label>
              </div>
              {policyError && (
                <p role="alert" className="font-body text-label-sm text-error">
                  {policyError}
                </p>
              )}
              <div className="flex flex-wrap items-center gap-gutter-sm">
                <button
                  type="button"
                  onClick={() => void savePolicy()}
                  disabled={policyPending}
                  className={PRIMARY_BUTTON}
                >
                  {policyPending ? "Saving…" : "Save Policy"}
                </button>
                <button
                  type="button"
                  onClick={() => setEditingPolicy(false)}
                  disabled={policyPending}
                  className={SECONDARY_BUTTON}
                >
                  Cancel
                </button>
              </div>
            </div>
          ) : (
            <>
              <p className="font-display text-title-lg text-on-surface">
                Every {server.backup_policy.interval_hours} hour
                {server.backup_policy.interval_hours === 1 ? "" : "s"}
              </p>
              <p className="font-body text-body-md text-on-surface-variant">
                Keeps the last {server.backup_policy.retention_count} Auto snapshot
                {server.backup_policy.retention_count === 1 ? "" : "s"}. Manual and Pre-Restore snapshots are never pruned.
              </p>
              {policyError && (
                <p role="alert" className="font-body text-label-sm text-error">
                  {policyError}
                </p>
              )}
              <div className="pt-gutter-xs">
                <button type="button" onClick={startEditPolicy} className={SECONDARY_BUTTON}>
                  Edit Policy
                </button>
              </div>
            </>
          )}
        </article>

        <article className={`${CARD} flex flex-col gap-gutter-sm p-gutter-lg`}>
          <header className="flex items-center justify-between gap-gutter-sm">
            <h3 className="font-body text-label-md text-on-surface-variant">Storage Used</h3>
            <span className="font-mono text-mono-sm tabular-nums text-on-surface-variant">
              {snapshots.length} file{snapshots.length === 1 ? "" : "s"}
            </span>
          </header>
          <p className="font-display text-headline-md tabular-nums text-on-surface">
            {loaded && !loadError ? formatBytes(storageUsed) : "--"}
          </p>
          <p className="font-body text-body-md text-on-surface-variant">
            Compressed .tar.gz archives with metadata sidecars
          </p>
        </article>

        <article className={`${CARD} flex flex-col gap-gutter-sm p-gutter-lg`}>
          <header className="flex items-center justify-between gap-gutter-sm">
            <h3 className="font-body text-label-md text-on-surface-variant">Latest Snapshot</h3>
            {latest && (
              <span className={`inline-flex items-center rounded-full px-gutter-sm py-gutter-xs font-body text-label-sm ${kindBadgeClass(latest.kind)}`}>
                {backupKindLabel(latest.kind)}
              </span>
            )}
          </header>
          <p className="font-display text-title-lg text-on-surface">
            {loadError && !latest
              ? "Unavailable"
              : latest
                ? formatRelativeTime(latest.created_at)
                : loaded
                  ? "No snapshots yet"
                  : "Loading…"}
          </p>
          <p className="font-body text-body-md text-on-surface-variant">
            {latest
              ? `${formatBytes(latest.size_bytes)} · ${latest.folders.length > 0 ? latest.folders.join(", ") : "World folders"}`
              : loadError
                ? "Could not read the backups folder."
                : "Create a snapshot to protect your world."}
          </p>
        </article>
      </div>

      {progress && (
        <div role="status" className={`${CARD} flex flex-col gap-gutter-sm p-gutter-md`}>
          <div className="flex items-center gap-gutter-sm">
            <span className="material-symbols-outlined text-title-lg text-primary" aria-hidden="true">
              hourglass_top
            </span>
            <span className="font-body text-label-md text-on-surface">
              {progress.operation === "backup" ? "Backup" : "Restore"}: {backupPhaseLabel(progress.phase)}
            </span>
          </div>
          <div className="h-2 w-full overflow-hidden rounded-full bg-surface-container">
            <div
              className={`h-full rounded-full bg-primary ${progress.fraction === null ? "animate-pulse" : ""}`}
              style={{
                width:
                  progress.fraction === null
                    ? "35%"
                    : `${Math.max(0, Math.min(100, Math.round(progress.fraction * 100)))}%`,
              }}
            />
          </div>
        </div>
      )}

      <div className="overflow-x-auto rounded-md border border-outline-variant bg-surface-container-lowest">
        <table className="w-full min-w-[720px] border-collapse text-left">
          <thead>
            <tr className="border-b border-outline-variant font-body text-label-sm uppercase tracking-wider text-on-surface-variant">
              <th scope="col" className="px-gutter-lg py-gutter-md">Snapshot Archive</th>
              <th scope="col" className="px-gutter-lg py-gutter-md">Type</th>
              <th scope="col" className="px-gutter-lg py-gutter-md">Size</th>
              <th scope="col" className="px-gutter-lg py-gutter-md text-right">Actions</th>
            </tr>
          </thead>
          <tbody>
            {!loaded ? (
              <tr>
                <td colSpan={4} className="px-gutter-lg py-section text-center font-body text-body-md text-on-surface-variant">
                  Loading snapshots…
                </td>
              </tr>
            ) : snapshots.length === 0 ? (
              <tr>
                <td colSpan={4} className="px-gutter-lg py-section text-center font-body text-body-md text-on-surface-variant">
                  {loadError
                    ? "Snapshots could not be loaded. Use Retry above."
                    : "No snapshots yet. Use Create Snapshot to save only the world folders."}
                </td>
              </tr>
            ) : (
              snapshots.map((snapshot) => (
                <tr key={snapshot.file_name} className="border-b border-outline-variant last:border-b-0">
                  <td className="max-w-md px-gutter-lg py-gutter-md">
                    <div className="flex min-w-0 flex-col gap-gutter-xs">
                      <span className="break-all font-mono text-mono-sm text-on-surface" title={snapshot.file_name}>
                        {snapshot.file_name}
                      </span>
                      <span className="font-body text-label-sm text-on-surface-variant">
                        {formatDateTime(snapshot.created_at)} · {formatRelativeTime(snapshot.created_at)}
                      </span>
                    </div>
                  </td>
                  <td className="px-gutter-lg py-gutter-md">
                    <span className={`inline-flex items-center rounded-full px-gutter-sm py-gutter-xs font-body text-label-sm ${kindBadgeClass(snapshot.kind)}`}>
                      {backupKindLabel(snapshot.kind)}
                    </span>
                  </td>
                  <td className="px-gutter-lg py-gutter-md font-mono text-mono-sm tabular-nums text-on-surface-variant">
                    {formatBytes(snapshot.size_bytes)}
                  </td>
                  <td className="px-gutter-lg py-gutter-md">
                    <div className="flex items-center justify-end gap-gutter-sm">
                      <button
                        type="button"
                        onClick={() => setRestoreTarget(snapshot)}
                        disabled={operationBlocked}
                        className="rounded border border-outline-variant bg-surface-container-lowest px-gutter-md py-gutter-xs font-body text-label-md text-on-surface transition-colors duration-[var(--motion-state)] ease-state hover:bg-surface-container disabled:pointer-events-none disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary"
                      >
                        Restore
                      </button>
                      <button
                        type="button"
                        onClick={() => setDeleteTarget(snapshot)}
                        disabled={operationBlocked}
                        aria-label={`Delete snapshot ${snapshot.file_name}`}
                        title="Delete snapshot"
                        className={ICON_BUTTON}
                      >
                        <span className="material-symbols-outlined text-body-lg" aria-hidden="true">
                          delete
                        </span>
                      </button>
                    </div>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>

      <div className="flex items-start gap-gutter-sm rounded-md border border-error/30 bg-error-container px-gutter-lg py-gutter-md font-body text-body-md text-on-error-container">
        <span className="material-symbols-outlined text-title-lg" aria-hidden="true">
          info
        </span>
        <p>
          Restoring a snapshot safely stops the server if it is running, saves a safety copy of the current world, replaces the world folders, and restarts the server only if it was running.
        </p>
      </div>

      {deleteTarget && (
        <ConfirmDialog
          title="Delete snapshot"
          message={
            <>
              Permanently delete <span className="break-all font-mono text-mono-sm text-on-surface">{deleteTarget.file_name}</span> and its metadata? This cannot be undone.
            </>
          }
          confirmLabel="Delete Snapshot"
          busy={busy !== null}
          onConfirm={() => {
            const target = deleteTarget;
            setDeleteTarget(null);
            void deleteSnapshot(target);
          }}
          onClose={() => setDeleteTarget(null)}
        />
      )}

      {restoreTarget && (
        <RestoreBackupModal
          serverId={server.id}
          backup={restoreTarget}
          onClose={() => setRestoreTarget(null)}
          onRestored={() => {
            api
              .listBackups(server.id)
              .then((list) => {
                setSnapshots(sortSnapshots(list));
                setLoaded(true);
              })
              .catch(() => {});
          }}
        />
      )}
    </section>
  );
}
