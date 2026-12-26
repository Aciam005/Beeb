import { create } from "zustand";
import type {
  AppSettings,
  ConsoleLine,
  ServerEntry,
  ServerStatus,
  TelemetrySnapshot,
  Theme,
} from "../types/beeb";
import * as api from "../lib/tauri";
import { modFolderLabel } from "../lib/format";

export const CONSOLE_BUFFER_LIMIT = 2000;
export const EMPTY_CONSOLE_LINES: ConsoleLine[] = [];

export type ServerView = "console" | "players" | "mods" | "backups" | "settings";
export type ActiveView = ServerView | "new-server";

interface BeebState {
  servers: ServerEntry[];
  activeServerId: string | null;
  activeView: ActiveView;
  statuses: Record<string, ServerStatus>;
  telemetry: Record<string, TelemetrySnapshot>;
  consoleLines: Record<string, ConsoleLine[]>;
  modsDirty: Record<string, boolean>;
  theme: Theme;
  inspectorCollapsed: boolean;
  minimizeToTray: boolean;
  initialized: boolean;
  initError: string | null;

  initialize: () => Promise<void>;
  clearInitError: () => void;
  selectServer: (serverId: string, view?: ServerView) => void;
  setActiveView: (view: ActiveView) => void;
  setServerStatus: (serverId: string, status: ServerStatus) => void;
  setTelemetry: (snapshot: TelemetrySnapshot) => void;
  appendConsole: (serverId: string, lines: ConsoleLine[]) => void;
  setConsoleLines: (serverId: string, lines: ConsoleLine[]) => void;
  hydrateConsoleIfEmpty: (serverId: string, lines: ConsoleLine[]) => void;
  clearConsole: (serverId: string) => void;
  markModsChanged: (serverId: string) => void;
  addServerLocal: (server: ServerEntry) => void;
  replaceServerLocal: (server: ServerEntry) => void;
  removeServerLocal: (serverId: string) => void;
  setTheme: (theme: Theme) => Promise<void>;
  toggleInspector: () => Promise<void>;
}

const darkMedia = window.matchMedia("(prefers-color-scheme: dark)");
let mediaListenerInstalled = false;
let initPromise: Promise<void> | null = null;
const unlisteners: Array<() => void> = [];

function applyTheme(theme: Theme) {
  const dark = theme === "dark" || (theme === "system" && darkMedia.matches);
  document.documentElement.classList.toggle("dark", dark);
}

function installSystemThemeListener() {
  if (mediaListenerInstalled) {
    return;
  }
  mediaListenerInstalled = true;
  darkMedia.addEventListener("change", () => {
    if (useBeebStore.getState().theme === "system") {
      applyTheme("system");
    }
  });
}

function settingsFromState(state: Pick<
  BeebState,
  "theme" | "inspectorCollapsed" | "minimizeToTray"
>): AppSettings {
  return {
    theme: state.theme,
    inspector_collapsed: state.inspectorCollapsed,
    minimize_to_tray: state.minimizeToTray,
  };
}

function omitKey<T>(record: Record<string, T>, key: string): Record<string, T> {
  const copy = { ...record };
  delete copy[key];
  return copy;
}

function boundLines(lines: ConsoleLine[]): ConsoleLine[] {
  return lines.length > CONSOLE_BUFFER_LIMIT
    ? lines.slice(lines.length - CONSOLE_BUFFER_LIMIT)
    : lines;
}

export const useBeebStore = create<BeebState>((set, get) => ({
  servers: [],
  activeServerId: null,
  activeView: "console",
  statuses: {},
  telemetry: {},
  consoleLines: {},
  modsDirty: {},
  theme: "system",
  inspectorCollapsed: false,
  minimizeToTray: true,
  initialized: false,
  initError: null,

  initialize: () => {
    if (initPromise) {
      return initPromise;
    }
    initPromise = (async () => {
      try {
        const settings = await api.getSettings();
        set({
          theme: settings.theme,
          inspectorCollapsed: settings.inspector_collapsed,
          minimizeToTray: settings.minimize_to_tray,
        });
        applyTheme(settings.theme);
        installSystemThemeListener();

        // Subscribe before the initial reads so no status transitions are missed.
        if (unlisteners.length === 0) {
          const registered = await Promise.all([
            api.onServerStatus((event) =>
              get().setServerStatus(event.server_id, event.status),
            ),
            api.onServerConsole((event) => get().appendConsole(event.server_id, event.lines)),
            api.onServerTelemetry((snapshot) => get().setTelemetry(snapshot)),
          ]);
          unlisteners.push(...registered);
        }

        const [servers, statusList] = await Promise.all([
          api.listServers(),
          api.listServerStatuses(),
        ]);
        const fetchedStatuses: Record<string, ServerStatus> = {};
        for (const server of servers) {
          fetchedStatuses[server.id] = "stopped";
        }
        for (const event of statusList) {
          fetchedStatuses[event.server_id] = event.status;
        }

        set((state) => {
          // Events received while the initial reads were in flight are newer.
          const statuses = { ...fetchedStatuses };
          for (const [id, status] of Object.entries(state.statuses)) {
            if (servers.some((server) => server.id === id)) {
              statuses[id] = status;
            }
          }
          const current = state.activeServerId;
          const activeServerId =
            current && servers.some((server) => server.id === current)
              ? current
              : (servers[0]?.id ?? null);
          return {
            servers,
            statuses,
            activeServerId,
            initialized: true,
            initError: null,
          };
        });
      } catch (error) {
        set({ initError: api.beebErrorMessage(error), initialized: true });
      }
    })();
    return initPromise;
  },

  clearInitError: () => set({ initError: null }),

  selectServer: (serverId, view) => {
    const server = get().servers.find((entry) => entry.id === serverId);
    if (!server) {
      return;
    }
    const currentView = get().activeView;
    let nextView: ActiveView;
    if (view) {
      nextView = view;
    } else if (serverId === get().activeServerId && currentView !== "new-server") {
      nextView = currentView;
    } else {
      nextView = "console";
    }
    if (nextView === "mods" && modFolderLabel(server.loader) === null) {
      nextView = "console";
    }
    set({ activeServerId: serverId, activeView: nextView });
  },

  setActiveView: (view) => {
    if (view === "mods") {
      const server = get().servers.find((entry) => entry.id === get().activeServerId);
      if (!server || modFolderLabel(server.loader) === null) {
        return;
      }
    }
    const current = get().activeServerId;
    if (view !== "new-server" && !current) {
      const first = get().servers[0];
      if (!first) {
        set({ activeView: "new-server" });
        return;
      }
      const nextView =
        view === "mods" && modFolderLabel(first.loader) === null ? "console" : view;
      set({ activeServerId: first.id, activeView: nextView });
      return;
    }
    set({ activeView: view });
  },

  setServerStatus: (serverId, status) => {
    set((state) => {
      const wasStarting = state.statuses[serverId] === "starting";
      const clearModsDirty =
        status === "starting" || status === "stopped" || status === "crashed";
      return {
        statuses: { ...state.statuses, [serverId]: status },
        consoleLines:
          status === "starting" && !wasStarting
            ? omitKey(state.consoleLines, serverId)
            : state.consoleLines,
        modsDirty: clearModsDirty ? omitKey(state.modsDirty, serverId) : state.modsDirty,
      };
    });
  },

  setTelemetry: (snapshot) => {
    set((state) => ({
      telemetry: { ...state.telemetry, [snapshot.server_id]: snapshot },
    }));
  },

  appendConsole: (serverId, lines) => {
    if (lines.length === 0) {
      return;
    }
    set((state) => {
      const existing = state.consoleLines[serverId] ?? EMPTY_CONSOLE_LINES;
      return {
        consoleLines: {
          ...state.consoleLines,
          [serverId]: boundLines(existing.concat(lines)),
        },
      };
    });
  },

  setConsoleLines: (serverId, lines) => {
    set((state) => ({
      consoleLines: {
        ...state.consoleLines,
        [serverId]: boundLines(lines),
      },
    }));
  },

  hydrateConsoleIfEmpty: (serverId, lines) => {
    set((state) => {
      if ((state.consoleLines[serverId]?.length ?? 0) > 0) {
        return {};
      }
      return {
        consoleLines: {
          ...state.consoleLines,
          [serverId]: boundLines(lines),
        },
      };
    });
  },

  clearConsole: (serverId) => {
    set((state) => ({
      consoleLines: { ...state.consoleLines, [serverId]: [] },
    }));
  },

  markModsChanged: (serverId) => {
    set((state) => ({
      modsDirty: { ...state.modsDirty, [serverId]: true },
    }));
  },

  addServerLocal: (server) => {
    set((state) => ({
      servers: [...state.servers, server],
      activeServerId: server.id,
      activeView: "console",
      statuses: { ...state.statuses, [server.id]: state.statuses[server.id] ?? "stopped" },
    }));
  },

  replaceServerLocal: (server) => {
    set((state) => ({
      servers: state.servers.map((entry) => (entry.id === server.id ? server : entry)),
    }));
  },

  removeServerLocal: (serverId) => {
    set((state) => {
      const servers = state.servers.filter((server) => server.id !== serverId);
      let activeServerId = state.activeServerId;
      let activeView = state.activeView;
      if (activeServerId === serverId) {
        const next = servers[0] ?? null;
        activeServerId = next?.id ?? null;
        if (!next) {
          activeView = activeView === "new-server" ? "new-server" : "console";
        } else if (activeView === "mods" && modFolderLabel(next.loader) === null) {
          activeView = "console";
        }
      }
      return {
        servers,
        activeServerId,
        activeView,
        statuses: omitKey(state.statuses, serverId),
        telemetry: omitKey(state.telemetry, serverId),
        consoleLines: omitKey(state.consoleLines, serverId),
        modsDirty: omitKey(state.modsDirty, serverId),
      };
    });
  },

  setTheme: async (theme) => {
    const previous = get().theme;
    set({ theme });
    applyTheme(theme);
    try {
      await api.saveSettings(settingsFromState(get()));
    } catch (error) {
      set({ theme: previous, initError: api.beebErrorMessage(error) });
      applyTheme(previous);
    }
  },

  toggleInspector: async () => {
    const previous = get().inspectorCollapsed;
    set({ inspectorCollapsed: !previous });
    try {
      await api.saveSettings(settingsFromState(get()));
    } catch (error) {
      set({ inspectorCollapsed: previous, initError: api.beebErrorMessage(error) });
    }
  },
}));
