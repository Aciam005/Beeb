import { useEffect, useState } from "react";
import mascot from "../assets/mascot.png";
import { Hexagon } from "./Hexagon";
import { modFolderLabel, statusHexClass } from "../lib/format";
import { useBeebStore, type ServerView } from "../store/useBeebStore";
import type { ServerEntry, Theme } from "../types/beeb";

const THEMES: Array<{ value: Theme; label: string; icon: string }> = [
  { value: "light", label: "Light", icon: "light_mode" },
  { value: "dark", label: "Dark", icon: "dark_mode" },
  { value: "system", label: "System", icon: "brightness_auto" },
];

const FOCUS_RING =
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary";

export function Sidebar() {
  const servers = useBeebStore((state) => state.servers);
  const statuses = useBeebStore((state) => state.statuses);
  const telemetry = useBeebStore((state) => state.telemetry);
  const activeServerId = useBeebStore((state) => state.activeServerId);
  const activeView = useBeebStore((state) => state.activeView);
  const theme = useBeebStore((state) => state.theme);
  const selectServer = useBeebStore((state) => state.selectServer);
  const setActiveView = useBeebStore((state) => state.setActiveView);
  const setTheme = useBeebStore((state) => state.setTheme);

  const [expanded, setExpanded] = useState<Record<string, boolean>>(() =>
    activeServerId ? { [activeServerId]: true } : {},
  );

  useEffect(() => {
    if (!activeServerId) {
      return;
    }
    setExpanded((current) =>
      current[activeServerId] ? current : { ...current, [activeServerId]: true },
    );
  }, [activeServerId]);

  function handleFolderClick(serverId: string) {
    if (serverId !== activeServerId) {
      setExpanded((current) => ({ ...current, [serverId]: true }));
      selectServer(serverId, "console");
      return;
    }
    setExpanded((current) => ({
      ...current,
      [serverId]: !(current[serverId] ?? false),
    }));
  }

  function linksFor(server: ServerEntry): Array<{
    view: ServerView;
    label: string;
    icon: string;
    count?: string;
  }> {
    const links: Array<{
      view: ServerView;
      label: string;
      icon: string;
      count?: string;
    }> = [
      { view: "console", label: "Console", icon: "terminal" },
      { view: "players", label: "Players", icon: "group" },
    ];
    if (statuses[server.id] === "online") {
      const snapshot = telemetry[server.id];
      if (snapshot && snapshot.players_online !== null) {
        links[1].count = `${snapshot.players_online}/${snapshot.max_players ?? "--"}`;
      }
    }
    const folderLabel = modFolderLabel(server.loader);
    if (folderLabel) {
      links.push({ view: "mods", label: folderLabel, icon: "extension" });
    }
    links.push({ view: "backups", label: "Backups", icon: "inventory_2" });
    links.push({ view: "settings", label: "Server Settings", icon: "tune" });
    return links;
  }

  return (
    <aside className="flex min-h-0 flex-col gap-gutter-lg border-r border-outline-variant bg-surface-container-low p-gutter-lg">
      <header className="flex items-center gap-gutter-sm border-b border-outline-variant pb-gutter-md">
        <div className="flex h-10 w-10 shrink-0 items-center justify-center overflow-hidden rounded-md border border-outline-variant bg-comb-tint">
          <img
            src={mascot}
            alt="Beeb mascot"
            className="h-10 w-10 object-contain mix-blend-multiply"
          />
        </div>
        <div className="flex min-w-0 flex-col">
          <span className="font-display text-title-lg leading-tight text-on-surface">Beeb</span>
          <span className="font-mono text-mono-sm text-on-surface-variant">Local Hive 0.1</span>
        </div>
      </header>

      <button
        type="button"
        onClick={() => setActiveView("new-server")}
        className={`inline-flex w-full items-center justify-center gap-gutter-sm rounded border-b-2 border-primary-container bg-primary px-gutter-md py-gutter-sm font-body text-label-lg text-on-primary transition-colors duration-[var(--motion-state)] ease-state hover:bg-primary-container active:translate-y-px ${FOCUS_RING}`}
      >
        <span className="material-symbols-outlined text-title-lg" aria-hidden="true">
          add
        </span>
        <span>New Server</span>
      </button>

      <nav
        aria-label="Server folders"
        className="flex min-h-0 flex-1 flex-col gap-gutter-sm overflow-y-auto pr-gutter-xs"
      >
        <div className="flex items-center justify-between px-gutter-xs">
          <span className="font-body text-label-sm uppercase tracking-wider text-on-surface-variant">
            Server Folders
          </span>
          <span className="font-mono text-mono-sm tabular-nums text-on-surface-variant">
            {servers.length}
          </span>
        </div>

        {servers.length === 0 && (
          <p className="px-gutter-xs py-gutter-sm font-body text-body-md text-on-surface-variant">
            No servers yet.
          </p>
        )}

        {servers.map((server) => {
          const isExpanded = expanded[server.id] ?? false;
          const isSelected = server.id === activeServerId;
          const status = statuses[server.id] ?? "stopped";
          return (
            <div key={server.id} className="flex flex-col gap-gutter-xs">
              <button
                type="button"
                onClick={() => handleFolderClick(server.id)}
                aria-expanded={isExpanded}
                className={`flex w-full items-center justify-between gap-gutter-sm rounded border px-gutter-sm py-gutter-sm text-left transition-colors duration-[var(--motion-state)] ease-state ${FOCUS_RING} ${
                  isSelected
                    ? "border-outline-variant bg-surface-container-lowest"
                    : "border-transparent bg-surface-container-low hover:border-outline-variant hover:bg-surface-container"
                }`}
              >
                <span className="flex min-w-0 items-center gap-gutter-sm">
                  <Hexagon
                    className={`h-4 w-4 shrink-0 ${statusHexClass(status)}`}
                    outline={status === "stopped"}
                  />
                  <span
                    className={`material-symbols-outlined shrink-0 text-title-lg ${
                      isSelected ? "text-primary" : "text-on-surface-variant"
                    }`}
                    aria-hidden="true"
                  >
                    {isExpanded ? "folder_open" : "folder"}
                  </span>
                  <span className="truncate font-body text-label-lg text-on-surface">
                    {server.name}
                  </span>
                </span>
                <span
                  className="material-symbols-outlined shrink-0 text-body-lg text-on-surface-variant"
                  aria-hidden="true"
                >
                  {isExpanded ? "expand_more" : "chevron_right"}
                </span>
              </button>

              {isExpanded && (
                <div className="ml-gutter-md flex flex-col gap-gutter-xs border-l border-outline-variant pl-gutter-lg">
                  {linksFor(server).map((link) => {
                    const isActive = isSelected && activeView === link.view;
                    return (
                      <button
                        key={link.view}
                        type="button"
                        onClick={() => selectServer(server.id, link.view)}
                        aria-current={isActive ? "page" : undefined}
                        className={`flex items-center justify-between gap-gutter-sm rounded px-gutter-sm py-gutter-xs text-left transition-colors duration-[var(--motion-state)] ease-state ${FOCUS_RING} ${
                          isActive
                            ? "bg-surface-variant font-body text-label-md text-primary"
                            : "font-body text-body-md text-on-surface-variant hover:bg-surface-container hover:text-on-surface"
                        }`}
                      >
                        <span className="flex items-center gap-gutter-sm">
                          <span
                            className="material-symbols-outlined text-title-md"
                            aria-hidden="true"
                          >
                            {link.icon}
                          </span>
                          <span>{link.label}</span>
                        </span>
                        {link.count && (
                          <span className="font-mono text-mono-sm tabular-nums">{link.count}</span>
                        )}
                        {isActive && !link.count && (
                          <span className="h-1.5 w-1.5 rounded-full bg-primary" aria-hidden="true" />
                        )}
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
          );
        })}
      </nav>

      <footer className="border-t border-outline-variant pt-gutter-md">
        <span className="font-body text-label-sm text-on-surface-variant">Theme</span>
        <div
          role="group"
          aria-label="Theme"
          className="mt-gutter-sm grid grid-cols-3 gap-gutter-xs rounded border border-outline-variant bg-surface-container-lowest p-gutter-xs"
        >
          {THEMES.map((option) => {
            const isActive = theme === option.value;
            return (
              <button
                key={option.value}
                type="button"
                aria-pressed={isActive}
                onClick={() => void setTheme(option.value)}
                className={`flex items-center justify-center gap-gutter-xs rounded-sm px-gutter-xs py-gutter-xs font-body text-label-sm transition-colors duration-[var(--motion-state)] ease-state ${FOCUS_RING} ${
                  isActive
                    ? "bg-surface-variant text-primary"
                    : "text-on-surface-variant hover:bg-surface-container hover:text-on-surface"
                }`}
              >
                <span className="material-symbols-outlined text-title-md" aria-hidden="true">
                  {option.icon}
                </span>
                <span>{option.label}</span>
              </button>
            );
          })}
        </div>
      </footer>
    </aside>
  );
}
