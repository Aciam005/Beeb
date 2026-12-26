import { EmptyState } from "./EmptyState";
import { InspectorRail } from "./InspectorRail";
import { ServerHeader } from "./ServerHeader";
import { Sidebar } from "./Sidebar";
import { useBeebStore, type ServerView } from "../store/useBeebStore";
import type { ServerEntry } from "../types/beeb";
import { ConsoleView } from "../views/ConsoleView";
import { NewServerView } from "../views/NewServerView";
import { PlayersView } from "../views/PlayersView";
import { ModsView } from "../views/ModsView";
import { BackupsView } from "../views/BackupsView";
import { SettingsView } from "../views/SettingsView";

const FOCUS_RING =
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary";

function ServerViewContent({ view, server }: { view: ServerView; server: ServerEntry }) {
  switch (view) {
    case "console":
      return <ConsoleView server={server} />;
    case "players":
      return <PlayersView server={server} />;
    case "mods":
      return <ModsView server={server} />;
    case "backups":
      return <BackupsView server={server} />;
    case "settings":
      return <SettingsView server={server} />;
  }
}

export function AppShell() {
  const initialized = useBeebStore((state) => state.initialized);
  const servers = useBeebStore((state) => state.servers);
  const activeServerId = useBeebStore((state) => state.activeServerId);
  const activeView = useBeebStore((state) => state.activeView);
  const inspectorCollapsed = useBeebStore((state) => state.inspectorCollapsed);
  const initError = useBeebStore((state) => state.initError);
  const clearInitError = useBeebStore((state) => state.clearInitError);

  if (!initialized) {
    return (
      <div className="flex h-screen items-center justify-center bg-surface font-body text-body-md text-on-surface-variant">
        Loading Beeb…
      </div>
    );
  }

  if (activeView === "new-server") {
    return <NewServerView />;
  }

  const activeServer = servers.find((server) => server.id === activeServerId) ?? null;
  const showServerChrome = activeServer !== null;
  const showEmpty = servers.length === 0;
  const gridCols = showServerChrome
    ? inspectorCollapsed
      ? "grid-cols-[260px_minmax(0,1fr)_48px]"
      : "grid-cols-[260px_minmax(0,1fr)_300px]"
    : "grid-cols-[260px_minmax(0,1fr)]";

  return (
    <div className={`grid h-screen overflow-hidden bg-surface text-on-surface ${gridCols}`}>
      <Sidebar />
      <main
        className={`flex min-h-0 min-w-0 flex-col gap-gutter-lg p-page-margin ${
          activeView === "console" && showServerChrome ? "overflow-hidden" : "overflow-y-auto"
        }`}
      >
        {initError && (
          <div
            role="alert"
            className="flex items-center justify-between gap-gutter-sm rounded border border-error/30 bg-error-container px-gutter-md py-gutter-sm font-body text-body-md text-on-error-container"
          >
            <span>{initError}</span>
            <button
              type="button"
              onClick={clearInitError}
              aria-label="Dismiss error"
              className={`inline-flex h-7 w-7 shrink-0 items-center justify-center rounded text-on-error-container hover:bg-error/10 ${FOCUS_RING}`}
            >
              <span className="material-symbols-outlined text-title-md" aria-hidden="true">
                close
              </span>
            </button>
          </div>
        )}

        {showServerChrome && activeServer ? (
          <>
            <ServerHeader key={activeServer.id} server={activeServer} />
            <ServerViewContent
              key={`${activeServer.id}:${activeView}`}
              view={activeView as ServerView}
              server={activeServer}
            />
          </>
        ) : showEmpty ? (
          <EmptyState />
        ) : (
          <div className="flex flex-1 items-center justify-center font-body text-body-md text-on-surface-variant">
            Select or add a server to continue.
          </div>
        )}
      </main>
      {showServerChrome && activeServer && (
        <InspectorRail key={activeServer.id} server={activeServer} />
      )}
    </div>
  );
}
