import { useEffect, useRef, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { openPath } from "@tauri-apps/plugin-opener";
import * as api from "../lib/tauri";
import {
  backupPhaseLabel,
  formatBytes,
  formatGiB,
  formatRelativeTime,
  statusHexClass,
  statusLabel,
  statusTextClass,
} from "../lib/format";
import { useBeebStore } from "../store/useBeebStore";
import type { BackupPhase, BackupSnapshot, ServerEntry } from "../types/beeb";
import { Hexagon } from "./Hexagon";

const FOCUS_RING =
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary";

const ICON_BUTTON = `inline-flex h-8 w-8 items-center justify-center rounded border border-outline-variant bg-surface-container-lowest text-on-surface-variant transition-colors duration-[var(--motion-state)] ease-state hover:bg-surface-container hover:text-on-surface ${FOCUS_RING}`;

const ACTION_BUTTON = `inline-flex items-center justify-center gap-gutter-xs rounded border border-outline-variant bg-surface-container-low px-gutter-md py-gutter-xs font-body text-label-md text-on-surface transition-colors duration-[var(--motion-state)] ease-state hover:bg-surface-container disabled:pointer-events-none disabled:opacity-60 ${FOCUS_RING}`;

const CARD = "flex flex-col gap-gutter-xs rounded-md border border-outline-variant bg-surface-container-lowest p-gutter-md";
const WIDE_CARD = "flex flex-col gap-gutter-sm rounded-md border border-outline-variant bg-surface-container-lowest p-gutter-lg";

function newestBackup(list: BackupSnapshot[]): BackupSnapshot | null {
  return list.reduce<BackupSnapshot | null>((latest, item) => {
    if (!latest) {
      return item;
    }
    return Date.parse(item.created_at) > Date.parse(latest.created_at) ? item : latest;
  }, null);
}

export function InspectorRail({ server }: { server: ServerEntry }) {
  const status = useBeebStore((state) => state.statuses[server.id] ?? "stopped");
  const telemetry = useBeebStore((state) => state.telemetry[server.id]);
  const inspectorCollapsed = useBeebStore((state) => state.inspectorCollapsed);
  const toggleInspector = useBeebStore((state) => state.toggleInspector);

  const [port, setPort] = useState<number | null>(null);
  const [maxPlayers, setMaxPlayers] = useState<number | null>(null);
  const [latestBackup, setLatestBackup] = useState<BackupSnapshot | null>(null);
  const [backupLoaded, setBackupLoaded] = useState(false);
  const [backupRunning, setBackupRunning] = useState(false);
  const [backupPhase, setBackupPhase] = useState<BackupPhase | null>(null);
  const [backupError, setBackupError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const activeServerIdRef = useRef(server.id);

  useEffect(() => {
    let cancelled = false;
    activeServerIdRef.current = server.id;
    setPort(null);
    setMaxPlayers(null);
    setCopied(false);
    setActionError(null);
    api
      .getSimpleProperties(server.id)
      .then((properties) => {
        if (!cancelled) {
          setPort(properties.server_port);
          setMaxPlayers(properties.max_players);
        }
      })
      .catch(() => {
        // Keep "--" fallbacks; the server.properties file may be unreadable.
      });
    return () => {
      cancelled = true;
    };
  }, [server.id]);

  useEffect(() => {
    let cancelled = false;
    setLatestBackup(null);
    setBackupLoaded(false);
    setBackupError(null);
    setBackupRunning(false);
    setBackupPhase(null);
    api
      .listBackups(server.id)
      .then((list) => {
        if (!cancelled) {
          setLatestBackup(newestBackup(list));
          setBackupLoaded(true);
        }
      })
      .catch((error) => {
        if (!cancelled) {
          setBackupError(api.beebErrorMessage(error));
          setBackupLoaded(true);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [server.id]);

  async function createSnapshot() {
    const targetId = server.id;
    setBackupError(null);
    setBackupRunning(true);
    setBackupPhase("preparing");
    let unlisten: UnlistenFn | null = null;
    try {
      unlisten = await api.onBackupProgress((event) => {
        if (
          event.server_id === targetId &&
          event.operation === "backup" &&
          activeServerIdRef.current === targetId
        ) {
          setBackupPhase(event.phase);
        }
      });
      const snapshot = await api.createBackup(targetId);
      if (activeServerIdRef.current === targetId) {
        setLatestBackup(snapshot);
        setBackupLoaded(true);
      }
    } catch (error) {
      if (activeServerIdRef.current === targetId) {
        setBackupError(api.beebErrorMessage(error));
      }
    } finally {
      if (unlisten) {
        unlisten();
      }
      if (activeServerIdRef.current === targetId) {
        setBackupRunning(false);
        setBackupPhase(null);
      }
    }
  }

  async function handleCopyIp() {
    if (port === null) {
      return;
    }
    setActionError(null);
    try {
      await writeText(`127.0.0.1:${port}`);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch (error) {
      setActionError(api.beebErrorMessage(error));
    }
  }

  async function handleOpenFolder() {
    setActionError(null);
    try {
      await openPath(server.root_dir);
    } catch (error) {
      setActionError(api.beebErrorMessage(error));
    }
  }

  if (inspectorCollapsed) {
    return (
      <aside
        id="inspector-rail"
        className="flex min-h-0 flex-col items-center gap-gutter-lg border-l border-outline-variant bg-surface-container-low p-gutter-xs"
      >
        <button
          type="button"
          onClick={() => void toggleInspector()}
          aria-label="Expand Live Status panel"
          aria-expanded={false}
          aria-controls="inspector-rail"
          title="Expand Live Status"
          className={ICON_BUTTON}
        >
          <span className="material-symbols-outlined text-title-md" aria-hidden="true">
            right_panel_open
          </span>
        </button>
        <Hexagon
          className={`h-4 w-4 ${statusHexClass(status)}`}
          outline={status === "stopped"}
        />
      </aside>
    );
  }

  const online = status === "online";
  const snapshot = online ? telemetry : undefined;
  const tps = snapshot?.tps ?? null;
  const overloaded = snapshot?.overloaded ?? false;
  const tpsPercent =
    tps !== null ? Math.max(0, Math.min(100, Math.round((tps / 20) * 100))) : null;
  const cpu = snapshot?.cpu_percent ?? null;
  const memoryBytes = snapshot?.memory_bytes ?? null;
  const capacityBytes = server.memory_gb * 1024 ** 3;
  const memoryPercent =
    memoryBytes !== null && capacityBytes > 0
      ? Math.max(0, Math.min(100, Math.round((memoryBytes / capacityBytes) * 100)))
      : null;
  const playersOnline = snapshot?.players_online ?? null;
  const playerNames = snapshot?.player_names ?? [];
  const playersDenominator = snapshot?.max_players ?? maxPlayers;
  const playersBadge =
    playersOnline !== null ? `${playersOnline}/${playersDenominator ?? "--"}` : "--";
  const address = port !== null ? `127.0.0.1:${port}` : "127.0.0.1:--";
  const memoryPercentClass =
    memoryPercent !== null && memoryPercent >= 90 ? "text-error" : "text-secondary";

  return (
    <aside
      id="inspector-rail"
      className="flex min-h-0 flex-col gap-gutter-lg overflow-y-auto border-l border-outline-variant bg-surface-container-low p-gutter-lg"
    >
      <div className="flex items-center justify-between gap-gutter-sm">
        <button
          type="button"
          onClick={() => void toggleInspector()}
          aria-label="Collapse Live Status panel"
          aria-expanded={true}
          aria-controls="inspector-rail"
          title="Collapse Live Status"
          className={ICON_BUTTON}
        >
          <span className="material-symbols-outlined text-title-md" aria-hidden="true">
            right_panel_close
          </span>
        </button>
        <div className="flex items-center gap-gutter-sm">
          <h2 className="font-display text-title-lg text-on-surface">Live Status</h2>
          <span className={`font-mono text-mono-sm tabular-nums ${statusTextClass(status)}`}>
            {statusLabel(status)}
          </span>
        </div>
      </div>

      <div className="grid grid-cols-2 gap-gutter-md">
        <article className={CARD}>
          <header className="flex items-center justify-between gap-gutter-xs">
            <h3 className="font-body text-label-sm text-on-surface-variant">TPS</h3>
            <Hexagon
              className={`h-3.5 w-3.5 ${
                overloaded
                  ? "text-error"
                  : tps !== null && tps >= 18
                    ? "text-secondary"
                    : "text-outline"
              }`}
              outline={tps === null && !overloaded}
            />
          </header>
          <div className="flex flex-wrap items-baseline gap-gutter-xs">
            <p className="font-display text-headline-md tabular-nums text-on-surface">
              {tps !== null ? tps.toFixed(1) : "--"}
            </p>
            {overloaded ? (
              <span className="font-mono text-mono-sm text-error">Overloaded</span>
            ) : tpsPercent !== null ? (
              <span className="font-mono text-mono-sm tabular-nums text-secondary">
                {tpsPercent}%
              </span>
            ) : null}
          </div>
        </article>

        <article className={CARD}>
          <header className="flex items-center justify-between gap-gutter-xs">
            <h3 className="font-body text-label-sm text-on-surface-variant">CPU</h3>
            <span className="font-mono text-mono-sm tabular-nums text-on-surface-variant">
              {snapshot && snapshot.logical_cores > 0 ? `${snapshot.logical_cores} cores` : "--"}
            </span>
          </header>
          <div className="flex items-baseline gap-gutter-xs">
            <p className="font-display text-headline-md tabular-nums text-on-surface">
              {cpu !== null ? `${Math.round(cpu)}%` : "--"}
            </p>
          </div>
        </article>
      </div>

      <article className={WIDE_CARD}>
        <header className="flex items-center justify-between gap-gutter-sm">
          <h3 className="font-body text-label-md text-on-surface-variant">Memory Usage</h3>
          <span className={`font-mono text-mono-sm tabular-nums ${memoryPercentClass}`}>
            {memoryPercent !== null ? `${memoryPercent}%` : "--"}
          </span>
        </header>
        <div className="flex items-baseline gap-gutter-xs">
          <p className="font-display text-headline-md tabular-nums text-on-surface">
            {memoryBytes !== null ? `${formatGiB(memoryBytes)} GB` : "--"}
          </p>
          <span className="font-body text-body-md tabular-nums text-on-surface-variant">
            / {server.memory_gb.toFixed(1)} GB
          </span>
        </div>
        <div className="h-2 w-full overflow-hidden rounded-full bg-surface-container">
          <div
            className="h-full rounded-full bg-primary"
            style={{ width: `${memoryPercent ?? 0}%` }}
          />
        </div>
      </article>

      <article className={WIDE_CARD}>
        <header className="flex items-center justify-between gap-gutter-sm">
          <h3 className="font-body text-label-md text-on-surface-variant">Online Players</h3>
          <span className="inline-flex items-center justify-center rounded-full bg-surface-container-high px-gutter-sm py-gutter-xs font-mono text-mono-sm tabular-nums text-on-surface">
            {playersBadge}
          </span>
        </header>
        {playerNames.length > 0 ? (
          <ul className="flex flex-col gap-gutter-xs">
            {playerNames.map((name) => (
              <li key={name} className="font-body text-body-md text-on-surface">
                {name}
              </li>
            ))}
          </ul>
        ) : (
          <p className="font-body text-body-md text-on-surface-variant">
            {online ? "No players online" : "--"}
          </p>
        )}
      </article>

      <article className={WIDE_CARD}>
        <header className="flex flex-col gap-gutter-xs">
          <h3 className="font-display text-title-md text-on-surface">Local Connection</h3>
          <p className="font-mono text-mono-md tabular-nums text-on-surface">{address}</p>
        </header>
        <footer className="flex flex-wrap items-center gap-gutter-sm pt-gutter-xs">
          <button
            type="button"
            onClick={() => void handleCopyIp()}
            disabled={port === null}
            className={ACTION_BUTTON}
          >
            <span className="material-symbols-outlined text-body-lg" aria-hidden="true">
              content_copy
            </span>
            <span>{copied ? "Copied!" : "Copy IP"}</span>
          </button>
          <button type="button" onClick={() => void handleOpenFolder()} className={ACTION_BUTTON}>
            <span className="material-symbols-outlined text-body-lg" aria-hidden="true">
              folder_open
            </span>
            <span>Open Folder</span>
          </button>
        </footer>
        {actionError && (
          <p role="alert" className="font-body text-label-sm text-error">
            {actionError}
          </p>
        )}
      </article>

      <article className={WIDE_CARD}>
        <header className="flex flex-col gap-gutter-xs">
          <h3 className="font-display text-title-md text-on-surface">World Backup</h3>
          <p
            className="font-body text-body-md text-on-surface-variant"
            role={backupRunning ? "status" : undefined}
          >
            {backupRunning && backupPhase
              ? backupPhaseLabel(backupPhase)
              : latestBackup
                ? `Last snapshot: ${formatRelativeTime(latestBackup.created_at)} (${formatBytes(latestBackup.size_bytes)})`
                : backupLoaded
                  ? "No snapshots yet"
                  : "Loading snapshots…"}
          </p>
        </header>
        <footer className="flex items-center gap-gutter-sm pt-gutter-xs">
          <button
            type="button"
            onClick={() => void createSnapshot()}
            disabled={backupRunning}
            className={ACTION_BUTTON}
          >
            {backupRunning ? "Creating Snapshot…" : "Create Snapshot"}
          </button>
        </footer>
        {backupError && (
          <p role="alert" className="font-body text-label-sm text-error">
            {backupError}
          </p>
        )}
      </article>
    </aside>
  );
}
