import { EmptyState } from "./EmptyState";
import { InspectorRail } from "./InspectorRail";
import { ServerHeader } from "./ServerHeader";
import { Sidebar } from "./Sidebar";
import { useBeebStore, type ActiveView } from "../store/useBeebStore";

const FOCUS_RING =
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary";

const VIEW_LABELS: Record<ActiveView, string> = {
  console: "Console",
  players: "Players",
  mods: "Mods & Plugins",
  backups: "Backups",
  settings: "Server Settings",
  "new-server": "New Server",
};

function ViewPlaceholder({ view }: { view: ActiveView }) {
  return (
    <section className="flex flex-1 items-center justify-center rounded-md border border-dashed border-outline-variant bg-surface-container-lowest p-section">
      <div className="flex max-w-sm flex-col items-center gap-gutter-sm text-center">
        <span
          className="material-symbols-outlined text-headline-lg text-on-surface-variant"
          aria-hidden="true"
        >
          construction
        </span>
        <h2 className="font-display text-title-lg text-on-surface">{VIEW_LABELS[view]}</h2>
        <p className="font-body text-body-md text-on-surface-variant">
          This view is wired up next. The shared shell, header, and Live Status rail are already
          live.
        </p>
      </div>
    </section>
  );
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

  const activeServer = servers.find((server) => server.id === activeServerId) ?? null;
  const showServerChrome = activeServer !== null && activeView !== "new-server";
  const showEmpty = activeView !== "new-server" && servers.length === 0;
  const gridCols = showServerChrome
    ? inspectorCollapsed
      ? "grid-cols-[260px_minmax(0,1fr)_48px]"
      : "grid-cols-[260px_minmax(0,1fr)_300px]"
    : "grid-cols-[260px_minmax(0,1fr)]";

  return (
    <div className={`grid h-screen overflow-hidden bg-surface text-on-surface ${gridCols}`}>
      <Sidebar />
      <main className="flex min-h-0 min-w-0 flex-col gap-gutter-lg overflow-y-auto p-page-margin">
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
            <ViewPlaceholder view={activeView} />
          </>
        ) : showEmpty ? (
          <EmptyState />
        ) : (
          <ViewPlaceholder view={activeView} />
        )}
      </main>
      {showServerChrome && activeServer && (
        <InspectorRail key={activeServer.id} server={activeServer} />
      )}
    </div>
  );
}
