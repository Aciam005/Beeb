import { useEffect, useState } from "react";
import * as api from "../lib/tauri";
import {
  formatUptime,
  gcPresetShortLabel,
  loaderLabel,
  statusBadgeClass,
  statusLabel,
} from "../lib/format";
import { useBeebStore } from "../store/useBeebStore";
import type { JavaInstallation, ServerEntry } from "../types/beeb";
import { EulaModal } from "./Modals";

const FOCUS_RING =
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary";

const BASE_BUTTON = `inline-flex items-center justify-center gap-gutter-sm rounded px-gutter-lg py-gutter-sm font-body text-label-lg transition-colors duration-[var(--motion-state)] ease-state active:translate-y-px disabled:pointer-events-none disabled:opacity-60 ${FOCUS_RING}`;
const PRIMARY_BUTTON = `${BASE_BUTTON} border-b-2 border-primary-container bg-primary text-on-primary hover:bg-primary-container`;
const SECONDARY_BUTTON = `${BASE_BUTTON} border border-outline-variant border-b-2 bg-surface-container-lowest text-on-surface hover:bg-surface-container-low`;
const DESTRUCTIVE_BUTTON = `${BASE_BUTTON} border border-error/30 bg-error-container text-on-error-container hover:bg-error hover:text-on-error`;

let javaCache: Promise<JavaInstallation[]> | null = null;

function loadJavaInstallations(): Promise<JavaInstallation[]> {
  javaCache ??= api.discoverJava().catch(() => {
    javaCache = null;
    return [];
  });
  return javaCache;
}

function recommendedJavaMajor(mcVersion: string | null): number | null {
  if (!mcVersion) {
    return null;
  }
  const match = /^1\.(\d+)(?:\.(\d+))?/.exec(mcVersion.trim());
  if (!match) {
    return null;
  }
  const minor = Number(match[1]);
  const patch = Number(match[2] ?? 0);
  if (minor > 20 || (minor === 20 && patch >= 5)) {
    return 21;
  }
  if (minor >= 18) {
    return 17;
  }
  if (minor === 17) {
    return 16;
  }
  return 8;
}

type PowerAction = "start" | "restart" | "stop" | "kill";

export function ServerHeader({ server }: { server: ServerEntry }) {
  const status = useBeebStore((state) => state.statuses[server.id] ?? "stopped");
  const telemetry = useBeebStore((state) => state.telemetry[server.id]);
  const [pending, setPending] = useState<PowerAction | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [eulaOpen, setEulaOpen] = useState(false);
  const [javaLabel, setJavaLabel] = useState("Java --");

  useEffect(() => {
    let cancelled = false;
    setJavaLabel("Java --");
    async function resolveJava() {
      try {
        if (server.java_path_override) {
          const installation = await api.probeJava(server.java_path_override);
          if (!cancelled) {
            setJavaLabel(installation ? `Java ${installation.version}` : "Java --");
          }
          return;
        }
        const installations = await loadJavaInstallations();
        if (installations.length === 0) {
          return;
        }
        const recommended = recommendedJavaMajor(server.mc_version);
        const match =
          recommended !== null
            ? installations.find((installation) => installation.major === recommended)
            : undefined;
        const chosen = match ?? installations[0];
        if (!cancelled) {
          setJavaLabel(`Java ${chosen.version}`);
        }
      } catch {
        if (!cancelled) {
          setJavaLabel("Java --");
        }
      }
    }
    void resolveJava();
    return () => {
      cancelled = true;
    };
  }, [server.java_path_override, server.mc_version]);

  useEffect(() => {
    setError(null);
  }, [server.id]);

  async function runAction(action: PowerAction) {
    setError(null);
    setPending(action);
    try {
      switch (action) {
        case "start":
          await api.startServer(server.id);
          break;
        case "restart":
          await api.restartServer(server.id);
          break;
        case "stop":
          await api.stopServer(server.id);
          break;
        case "kill":
          await api.killServer(server.id);
          break;
      }
    } catch (err) {
      if (action === "start" && api.isBeebError(err) && err.kind === "eula_not_accepted") {
        setEulaOpen(true);
      } else if (
        (action === "stop" || action === "kill") &&
        api.isBeebError(err) &&
        err.kind === "server_not_running"
      ) {
        // The process exited before the command landed; status events already reflect it.
      } else {
        setError(api.beebErrorMessage(err));
      }
    } finally {
      setPending((current) => (current === action ? null : current));
    }
  }

  const onlineSnapshot = status === "online" ? telemetry : undefined;
  const uptime = onlineSnapshot ? formatUptime(onlineSnapshot.uptime_seconds) : "--";
  const subtitle = `Uptime: ${uptime} · ${javaLabel} (${gcPresetShortLabel(server.gc_preset)})`;
  const showStart = status === "stopped" || status === "crashed";
  const showRestart = status === "online";
  const showStop = status === "online" || status === "starting";
  const isStopping = status === "stopping";
  const anyPending = pending !== null;

  const emblemFill =
    status === "online"
      ? "text-secondary-container"
      : status === "starting" || status === "stopping"
        ? "text-primary-container"
        : status === "crashed"
          ? "text-error-container"
          : "text-surface-container-high";
  const emblemIcon =
    status === "online"
      ? "text-on-secondary-container"
      : status === "starting" || status === "stopping"
        ? "text-on-primary-container"
        : status === "crashed"
          ? "text-on-error-container"
          : "text-on-surface-variant";

  return (
    <header className="flex flex-col gap-gutter-sm border-b border-outline-variant pb-gutter-lg">
      <div className="flex flex-wrap items-center justify-between gap-gutter-md">
        <div className="flex min-w-0 items-center gap-gutter-md">
          <div
            className="relative flex h-11 w-11 shrink-0 items-center justify-center"
            aria-hidden="true"
          >
            <svg viewBox="0 0 44 44" className="absolute inset-0 h-11 w-11">
              <path
                d="M22 2L39.32 12V32L22 42L4.68 32V12L22 2Z"
                className={emblemFill}
                fill="currentColor"
              />
              <path
                d="M22 2L39.32 12V32L22 42L4.68 32V12L22 2Z"
                className="text-outline-variant"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.5"
              />
            </svg>
            <span
              className={`material-symbols-outlined relative text-title-lg ${emblemIcon}`}
              aria-hidden="true"
            >
              dns
            </span>
          </div>

          <div className="flex min-w-0 flex-col gap-gutter-xs">
            <div className="flex flex-wrap items-center gap-gutter-sm">
              <h1 className="truncate font-display text-headline-lg text-on-surface">
                {server.name}
              </h1>
              <span
                role="status"
                className={`inline-flex items-center rounded-full px-gutter-sm py-gutter-xs font-body text-label-sm ${statusBadgeClass(status)}`}
              >
                {statusLabel(status)}
              </span>
              <span
                role="status"
                className="inline-flex items-center rounded-full bg-surface-variant px-gutter-sm py-gutter-xs font-body text-label-sm text-on-surface-variant"
              >
                {loaderLabel(server.loader)}
                {server.mc_version ? ` ${server.mc_version}` : ""}
              </span>
            </div>
            <p className="truncate font-mono text-mono-sm tabular-nums text-on-surface-variant">
              {subtitle}
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-gutter-sm">
          {showStart && (
            <button
              type="button"
              onClick={() => void runAction("start")}
              disabled={anyPending}
              className={PRIMARY_BUTTON}
            >
              {pending === "start" ? "Starting…" : "Start Server"}
            </button>
          )}
          {showRestart && (
            <button
              type="button"
              onClick={() => void runAction("restart")}
              disabled={anyPending}
              className={SECONDARY_BUTTON}
            >
              {pending === "restart" ? "Restarting…" : "Restart"}
            </button>
          )}
          {showStop && (
            <button
              type="button"
              onClick={() => void runAction("stop")}
              disabled={anyPending}
              className={DESTRUCTIVE_BUTTON}
            >
              {pending === "stop" ? "Stopping…" : "Stop Server"}
            </button>
          )}
          {isStopping && (
            <>
              <button type="button" disabled className={DESTRUCTIVE_BUTTON}>
                Stopping…
              </button>
              <button
                type="button"
                onClick={() => void runAction("kill")}
                disabled={pending === "kill"}
                className={DESTRUCTIVE_BUTTON}
              >
                {pending === "kill" ? "Killing…" : "Force Kill"}
              </button>
            </>
          )}
        </div>
      </div>

      {error && (
        <p role="alert" className="font-body text-label-sm text-error">
          {error}
        </p>
      )}

      {eulaOpen && (
        <EulaModal
          serverId={server.id}
          serverName={server.name}
          onClose={() => setEulaOpen(false)}
        />
      )}
    </header>
  );
}
