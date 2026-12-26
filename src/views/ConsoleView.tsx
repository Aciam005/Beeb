import { useEffect, useLayoutEffect, useRef, useState, type FormEvent, type KeyboardEvent } from "react";
import * as api from "../lib/tauri";
import { EMPTY_CONSOLE_LINES, useBeebStore } from "../store/useBeebStore";
import type { ConsoleLevel, ConsoleLine, ServerEntry } from "../types/beeb";
import { SECONDARY_BUTTON } from "../components/ui";

const LEVEL_TEXT: Record<ConsoleLevel, string> = {
  info: "text-secondary",
  warn: "text-primary",
  error: "text-error",
  cmd: "text-tertiary",
};

const LEVEL_TAG: Record<ConsoleLevel, string> = {
  info: "[INFO]",
  warn: "[WARN]",
  error: "[ERROR]",
  cmd: "[CMD]",
};

type LoadState = "idle" | "loading" | "loaded" | "error";

export function ConsoleView({ server }: { server: ServerEntry }) {
  const status = useBeebStore((state) => state.statuses[server.id] ?? "stopped");
  const liveLines = useBeebStore(
    (state) => state.consoleLines[server.id] ?? EMPTY_CONSOLE_LINES,
  );
  const hydrateConsoleIfEmpty = useBeebStore((state) => state.hydrateConsoleIfEmpty);
  const clearConsole = useBeebStore((state) => state.clearConsole);

  const active = status === "starting" || status === "online" || status === "stopping";

  const [offlineLines, setOfflineLines] = useState<ConsoleLine[]>([]);
  const [offlineState, setOfflineState] = useState<LoadState>("idle");
  const [offlineError, setOfflineError] = useState<string | null>(null);
  const [offlineSuppressed, setOfflineSuppressed] = useState(false);
  const [offlineRetry, setOfflineRetry] = useState(0);
  const [liveError, setLiveError] = useState<string | null>(null);

  const liveChecked = useRef(false);
  const wasActive = useRef(active);

  useEffect(() => {
    if (active && !wasActive.current) {
      liveChecked.current = false;
      setLiveError(null);
    }
    wasActive.current = active;
  }, [active]);

  useEffect(() => {
    if (active && liveLines.length > 0) {
      setLiveError(null);
    }
  }, [active, liveLines.length]);

  useEffect(() => {
    if (!active || liveChecked.current || liveLines.length > 0) {
      return;
    }
    liveChecked.current = true;
    let cancelled = false;
    api
      .getConsoleTail(server.id, 2000)
      .then((lines) => {
        if (!cancelled) {
          hydrateConsoleIfEmpty(server.id, lines);
        }
      })
      .catch((error) => {
        if (!cancelled) {
          setLiveError(api.beebErrorMessage(error));
        }
      });
    return () => {
      cancelled = true;
    };
  }, [active, hydrateConsoleIfEmpty, liveLines.length, server.id]);

  useEffect(() => {
    if (active) {
      setOfflineLines([]);
      setOfflineError(null);
      setOfflineState("idle");
      setOfflineSuppressed(false);
    }
  }, [active, server.id]);

  useEffect(() => {
    if (active || offlineSuppressed) {
      return;
    }
    let cancelled = false;
    setOfflineState("loading");
    setOfflineError(null);
    api
      .readLatestLog(server.id, 2000)
      .then((lines) => {
        if (!cancelled) {
          setOfflineLines(lines);
          setOfflineState("loaded");
        }
      })
      .catch((error) => {
        if (!cancelled) {
          setOfflineError(api.beebErrorMessage(error));
          setOfflineState("error");
        }
      });
    return () => {
      cancelled = true;
    };
  }, [active, offlineRetry, offlineSuppressed, server.id]);

  const displayed = active ? liveLines : offlineLines;
  const loading = active ? liveLines.length === 0 && !liveError : offlineState === "loading";
  const error = active ? liveError : offlineError;

  const scrollRef = useRef<HTMLDivElement>(null);
  const [stick, setStick] = useState(true);

  useLayoutEffect(() => {
    if (!stick) {
      return;
    }
    const element = scrollRef.current;
    if (element) {
      element.scrollTop = element.scrollHeight;
    }
  }, [displayed, stick]);

  useEffect(() => {
    setStick(true);
  }, [active, server.id]);

  function handleScroll() {
    const element = scrollRef.current;
    if (!element) {
      return;
    }
    const distance = element.scrollHeight - element.scrollTop - element.clientHeight;
    setStick(distance <= 24);
  }

  const [command, setCommand] = useState("");
  const [history, setHistory] = useState<string[]>([]);
  const [historyIndex, setHistoryIndex] = useState<number | null>(null);
  const draftRef = useRef("");
  const [sending, setSending] = useState(false);
  const [commandError, setCommandError] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  function handleInputKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === "ArrowUp") {
      if (history.length === 0) {
        return;
      }
      event.preventDefault();
      if (historyIndex === null) {
        draftRef.current = command;
        const next = history.length - 1;
        setHistoryIndex(next);
        setCommand(history[next]);
      } else {
        const next = Math.max(0, historyIndex - 1);
        setHistoryIndex(next);
        setCommand(history[next]);
      }
    } else if (event.key === "ArrowDown") {
      if (historyIndex === null) {
        return;
      }
      event.preventDefault();
      if (historyIndex >= history.length - 1) {
        setHistoryIndex(null);
        setCommand(draftRef.current);
      } else {
        const next = historyIndex + 1;
        setHistoryIndex(next);
        setCommand(history[next]);
      }
    }
  }

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    const value = command.trim();
    if (!value || status !== "online" || sending) {
      return;
    }
    setSending(true);
    setCommandError(null);
    try {
      await api.sendCommand(server.id, value);
      setHistory((current) =>
        current[current.length - 1] === value ? current : [...current, value],
      );
      setHistoryIndex(null);
      draftRef.current = "";
      setCommand("");
      inputRef.current?.focus();
    } catch (err) {
      setCommandError(api.beebErrorMessage(err));
    } finally {
      setSending(false);
    }
  }

  function handleClear() {
    if (active) {
      clearConsole(server.id);
      setLiveError(null);
    } else {
      setOfflineSuppressed(true);
      setOfflineLines([]);
      setOfflineError(null);
      setOfflineState("loaded");
    }
    setStick(true);
  }

  const placeholder =
    status === "online"
      ? "Type a server command (e.g. say Hello, whitelist add, save-all)"
      : status === "starting"
        ? "Server is starting…"
        : status === "stopping"
          ? "Server is stopping…"
          : "Start server to send commands…";

  let emptyMessage: string | null = null;
  if (displayed.length === 0) {
    if (loading) {
      emptyMessage = active ? "Waiting for console output…" : "Loading latest.log…";
    } else if (error) {
      emptyMessage = null;
    } else if (active) {
      emptyMessage = "No console output yet.";
    } else if (offlineState === "loaded") {
      emptyMessage = offlineSuppressed
        ? "Console cleared."
        : "No latest.log output found for the last session.";
    }
  }

  return (
    <section className="flex min-h-0 flex-1 flex-col gap-gutter-md">
      <div className="flex flex-wrap items-center justify-between gap-gutter-sm">
        <div className="flex min-w-0 items-baseline gap-gutter-sm">
          <h2 className="font-display text-title-lg text-on-surface">Live Console</h2>
          <span className="truncate font-mono text-mono-sm text-on-surface-variant">
            {active ? "live output" : "latest.log"}
          </span>
        </div>
        <button
          type="button"
          onClick={handleClear}
          disabled={displayed.length === 0 && !error}
          className="inline-flex items-center gap-gutter-xs rounded border border-outline-variant bg-surface-container-lowest px-gutter-md py-gutter-xs font-body text-label-md text-on-surface transition-colors duration-[var(--motion-state)] ease-state hover:bg-surface-container disabled:pointer-events-none disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary"
        >
          <span className="material-symbols-outlined text-body-lg" aria-hidden="true">
            delete_sweep
          </span>
          <span>Clear</span>
        </button>
      </div>

      {error && (
        <div
          role="alert"
          className="flex flex-wrap items-center justify-between gap-gutter-sm rounded border border-error/30 bg-error-container px-gutter-md py-gutter-sm font-body text-body-md text-on-error-container"
        >
          <span>{error}</span>
          {!active && (
            <button
              type="button"
              onClick={() => setOfflineRetry((value) => value + 1)}
              className="rounded border border-error/30 px-gutter-sm py-gutter-xs font-body text-label-md hover:bg-error/10"
            >
              Retry
            </button>
          )}
        </div>
      )}

      <div className="relative min-h-0 flex-1">
        <div
          ref={scrollRef}
          onScroll={handleScroll}
          role="log"
          aria-label={active ? "Live server console" : "Latest server log"}
          className="h-full overflow-y-auto rounded-md border border-outline-variant bg-surface-container-lowest p-gutter-lg font-mono text-mono-md text-on-surface"
        >
          {displayed.length === 0 ? (
            <div className="flex h-full min-h-48 flex-col items-center justify-center gap-gutter-sm text-center">
              <span
                className="material-symbols-outlined text-headline-lg text-on-surface-variant"
                aria-hidden="true"
              >
                {loading ? "hourglass_top" : "terminal"}
              </span>
              {emptyMessage && (
                <p className="max-w-sm font-body text-body-md text-on-surface-variant">
                  {emptyMessage}
                </p>
              )}
            </div>
          ) : (
            <div className="flex flex-col gap-0.5">
              {displayed.map((line, index) => {
                const levelClass = LEVEL_TEXT[line.level];
                return (
                  <div
                    key={index}
                    className="grid grid-cols-[auto_auto_minmax(0,1fr)] items-start gap-x-gutter-sm"
                  >
                    <span className={`tabular-nums ${levelClass}`}>
                      [{line.timestamp ?? "--:--:--"}]
                    </span>
                    <span className={`font-bold ${levelClass}`}>{LEVEL_TAG[line.level]}</span>
                    <span className="whitespace-pre-wrap break-words text-on-surface">
                      {line.message}
                    </span>
                  </div>
                );
              })}
            </div>
          )}
        </div>
        {!stick && displayed.length > 0 && (
          <button
            type="button"
            onClick={() => setStick(true)}
            className="absolute bottom-gutter-md right-gutter-md inline-flex items-center gap-gutter-xs rounded-full border border-outline-variant bg-surface-container-lowest px-gutter-md py-gutter-xs font-body text-label-md text-on-surface shadow-md hover:bg-surface-container focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary"
          >
            <span className="material-symbols-outlined text-body-lg" aria-hidden="true">
              arrow_downward
            </span>
            Jump to latest
          </button>
        )}
      </div>

      {commandError && (
        <p role="alert" className="font-body text-label-sm text-error">
          {commandError}
        </p>
      )}

      <form onSubmit={(event) => void handleSubmit(event)} className="flex items-center gap-gutter-sm">
        <div className="relative min-w-0 flex-1">
          <span
            className="pointer-events-none absolute left-gutter-md top-1/2 -translate-y-1/2 font-mono text-mono-md text-primary"
            aria-hidden="true"
          >
            &gt;
          </span>
          <input
            ref={inputRef}
            type="text"
            value={command}
            onChange={(event) => setCommand(event.target.value)}
            onKeyDown={handleInputKeyDown}
            disabled={status !== "online" || sending}
            placeholder={placeholder}
            aria-label="Server command"
            autoComplete="off"
            spellCheck={false}
            className="w-full rounded border border-outline-variant bg-surface-container-lowest py-gutter-sm pl-8 pr-gutter-md font-mono text-mono-md text-on-surface placeholder:font-body placeholder:text-on-surface-variant/70 focus:border-primary focus:outline-none focus:ring-1 focus:ring-primary disabled:bg-surface-container disabled:opacity-70"
          />
        </div>
        <button
          type="submit"
          disabled={status !== "online" || sending || command.trim().length === 0}
          className={SECONDARY_BUTTON}
        >
          {sending ? "Sending…" : "Send Command"}
        </button>
      </form>
    </section>
  );
}
