import { useEffect, useRef, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { openPath } from "@tauri-apps/plugin-opener";
import * as api from "../lib/tauri";
import { formatBytes, isActiveStatus, modFolderLabel } from "../lib/format";
import { useBeebStore } from "../store/useBeebStore";
import type { ModEntry, ModFolder, ModListing, ServerEntry, ServerLoader } from "../types/beeb";
import { ConfirmDialog, ICON_BUTTON, INPUT_CLASS, PRIMARY_BUTTON, SECONDARY_BUTTON, tabClass } from "../components/ui";
import { Hexagon } from "../components/Hexagon";

type Filter = "all" | "enabled" | "disabled";

function fallbackFolder(loader: ServerLoader): ModFolder {
  return modFolderLabel(loader) === "Plugins" ? "plugins" : "mods";
}

function folderLabel(kind: ModFolder): string {
  return kind === "plugins" ? "Plugins" : "Mods";
}

export function ModsView({ server }: { server: ServerEntry }) {
  const status = useBeebStore((state) => state.statuses[server.id] ?? "stopped");
  const dirty = useBeebStore((state) => state.modsDirty[server.id] ?? false);
  const markModsChanged = useBeebStore((state) => state.markModsChanged);

  const [listing, setListing] = useState<ModListing | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [retry, setRetry] = useState(0);
  const [pending, setPending] = useState<string | null>(null);
  const [filter, setFilter] = useState<Filter>("all");
  const [search, setSearch] = useState("");
  const [deleteTarget, setDeleteTarget] = useState<ModEntry | null>(null);
  const [dragging, setDragging] = useState(false);
  const requestSeq = useRef(0);
  const installPathsRef = useRef<(paths: string[]) => void>(() => {});

  useEffect(() => {
    let cancelled = false;
    const seq = ++requestSeq.current;
    setLoading(true);
    setError(null);
    setListing(null);
    (async () => {
      try {
        let result = await api.listMods(server.id, null);
        if (result.selected === null) {
          result = await api.listMods(server.id, fallbackFolder(server.loader));
        }
        if (!cancelled && seq === requestSeq.current) {
          setListing(result);
        }
      } catch (err) {
        if (!cancelled && seq === requestSeq.current) {
          setError(api.beebErrorMessage(err));
        }
      } finally {
        if (!cancelled && seq === requestSeq.current) {
          setLoading(false);
        }
      }
    })();
    return () => {
      cancelled = true;
      requestSeq.current += 1;
    };
  }, [retry, server.id, server.loader]);

  async function switchFolder(kind: ModFolder) {
    if (pending || loading || listing?.selected === kind) {
      return;
    }
    const seq = ++requestSeq.current;
    setLoading(true);
    setError(null);
    try {
      const result = await api.listMods(server.id, kind);
      if (seq === requestSeq.current) {
        setListing(result);
        setSearch("");
      }
    } catch (err) {
      if (seq === requestSeq.current) {
        setError(api.beebErrorMessage(err));
      }
    } finally {
      if (seq === requestSeq.current) {
        setLoading(false);
      }
    }
  }

  async function mutate(key: string, work: (folder: ModFolder) => Promise<ModListing>): Promise<boolean> {
    const folder = listing?.selected;
    if (!folder) {
      setError("No mods or plugins folder is selected.");
      return false;
    }
    if (pending) {
      return false;
    }
    setPending(key);
    setError(null);
    try {
      const result = await work(folder);
      setListing(result);
      const latestStatus = useBeebStore.getState().statuses[server.id] ?? "stopped";
      if (isActiveStatus(latestStatus)) {
        markModsChanged(server.id);
      }
      return true;
    } catch (err) {
      setError(api.beebErrorMessage(err));
      return false;
    } finally {
      setPending(null);
    }
  }

  async function installPaths(paths: string[]) {
    if (paths.length === 0) {
      return;
    }
    if (paths.some((path) => !path.toLowerCase().endsWith(".jar"))) {
      setError("Only .jar files can be installed. Nothing was copied.");
      return;
    }
    await mutate("install", (folder) => api.installModFiles(server.id, folder, paths));
  }
  installPathsRef.current = (paths) => {
    void installPaths(paths);
  };

  useEffect(() => {
    let cancelled = false;
    let unlisten: UnlistenFn | null = null;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type === "enter") {
          setDragging(true);
        } else if (event.payload.type === "leave") {
          setDragging(false);
        } else if (event.payload.type === "drop") {
          setDragging(false);
          installPathsRef.current(event.payload.paths);
        }
      })
      .then((stop) => {
        if (cancelled) {
          stop();
        } else {
          unlisten = stop;
        }
      })
      .catch(() => {
        // Native file dragging is unavailable; the Install .jar picker still works.
      });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [server.id]);

  async function handlePickFiles() {
    if (!listing?.selected || pending) {
      return;
    }
    try {
      const selected = await open({
        title: "Install mod or plugin JARs",
        multiple: true,
        directory: false,
        filters: [{ name: "Java archives", extensions: ["jar"] }],
      });
      if (selected && selected.length > 0) {
        await installPaths(selected);
      }
    } catch (err) {
      setError(api.beebErrorMessage(err));
    }
  }

  async function handleOpenFolder() {
    const folder = listing?.folders.find((item) => item.kind === listing.selected);
    if (!folder?.exists) {
      return;
    }
    setError(null);
    try {
      await openPath(folder.path);
    } catch (err) {
      setError(api.beebErrorMessage(err));
    }
  }

  const entries = listing?.entries ?? [];
  const selected = listing?.selected ?? null;
  const selectedInfo = listing?.folders.find((item) => item.kind === selected) ?? null;
  const enabledCount = entries.filter((entry) => entry.enabled).length;
  const disabledCount = entries.length - enabledCount;

  const query = search.trim().toLowerCase();
  const visible = entries.filter((entry) => {
    if (filter === "enabled" && !entry.enabled) {
      return false;
    }
    if (filter === "disabled" && entry.enabled) {
      return false;
    }
    if (!query) {
      return true;
    }
    return (
      entry.display_name.toLowerCase().includes(query) ||
      entry.file_name.toLowerCase().includes(query) ||
      (entry.version?.toLowerCase().includes(query) ?? false)
    );
  });

  const filters: Array<{ id: Filter; label: string; count: number }> = [
    { id: "all", label: "All", count: entries.length },
    { id: "enabled", label: "Enabled", count: enabledCount },
    { id: "disabled", label: "Disabled", count: disabledCount },
  ];

  const heading =
    selected === "plugins" ? "Plugins" : selected === "mods" ? "Mods" : "Mods & Plugins";

  return (
    <section className="flex flex-col gap-gutter-md">
      <div className="flex flex-wrap items-start justify-between gap-gutter-md">
        <div className="flex min-w-0 flex-col gap-gutter-xs">
          <div className="flex flex-wrap items-baseline gap-gutter-sm">
            <h2 className="font-display text-title-lg text-on-surface">{heading}</h2>
            {selectedInfo && (
              <span className="break-all font-mono text-mono-sm text-on-surface-variant">
                {selectedInfo.path}
                {!selectedInfo.exists ? " (not created yet)" : ""}
              </span>
            )}
          </div>
          {listing && listing.folders.length > 1 && (
            <div role="group" aria-label="Mod folder" className="inline-flex w-fit items-center gap-gutter-xs rounded-full border border-outline-variant bg-surface-container-lowest p-gutter-xs">
              {listing.folders.map((folder) => (
                <button
                  key={folder.kind}
                  type="button"
                  aria-pressed={selected === folder.kind}
                  onClick={() => void switchFolder(folder.kind)}
                  disabled={pending !== null || loading}
                  className={tabClass(selected === folder.kind)}
                >
                  {folderLabel(folder.kind)}
                  {!folder.exists ? " (new)" : ""}
                </button>
              ))}
            </div>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-gutter-sm">
          <button
            type="button"
            onClick={() => void handleOpenFolder()}
            disabled={!selectedInfo?.exists || loading}
            className={SECONDARY_BUTTON}
          >
            <span className="material-symbols-outlined text-body-lg" aria-hidden="true">
              folder_open
            </span>
            <span>Open Folder</span>
          </button>
          <button
            type="button"
            onClick={() => void handlePickFiles()}
            disabled={!selected || pending !== null || loading}
            className={PRIMARY_BUTTON}
          >
            <span className="material-symbols-outlined text-body-lg" aria-hidden="true">
              upload_file
            </span>
            <span>{pending === "install" ? "Installing…" : "Install .jar"}</span>
          </button>
        </div>
      </div>

      {dirty && (
        <div
          role="status"
          className="flex items-center gap-gutter-sm rounded border border-primary/30 bg-surface-variant px-gutter-md py-gutter-sm font-body text-body-md text-on-surface"
        >
          <span className="material-symbols-outlined text-title-lg text-primary" aria-hidden="true">
            restart_alt
          </span>
          <span>Restart server to apply changes.</span>
        </div>
      )}

      {error && (
        <div role="alert" className="flex flex-wrap items-center justify-between gap-gutter-sm rounded border border-error/30 bg-error-container px-gutter-md py-gutter-sm font-body text-body-md text-on-error-container">
          <span>{error}</span>
          {!listing && (
            <button
              type="button"
              onClick={() => setRetry((value) => value + 1)}
              className="rounded border border-error/30 px-gutter-sm py-gutter-xs font-body text-label-md hover:bg-error/10"
            >
              Retry
            </button>
          )}
        </div>
      )}

      <div className="flex flex-wrap items-center justify-between gap-gutter-sm">
        <div role="group" aria-label="Mod filters" className="inline-flex flex-wrap items-center gap-gutter-xs rounded-full border border-outline-variant bg-surface-container-lowest p-gutter-xs">
          {filters.map((item) => (
            <button
              key={item.id}
              type="button"
              aria-pressed={filter === item.id}
              onClick={() => setFilter(item.id)}
              className={tabClass(filter === item.id)}
            >
              {item.label} ({item.count})
            </button>
          ))}
        </div>
        <div className="relative">
          <span
            className="pointer-events-none absolute left-gutter-sm top-1/2 -translate-y-1/2 material-symbols-outlined text-body-lg text-on-surface-variant"
            aria-hidden="true"
          >
            search
          </span>
          <input
            type="search"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            placeholder="Filter mods..."
            aria-label="Filter mods and plugins"
            className={`${INPUT_CLASS} w-56 pl-8`}
          />
        </div>
      </div>

      <div className="overflow-x-auto rounded-md border border-outline-variant bg-surface-container-lowest">
        <table className="w-full min-w-[640px] border-collapse text-left">
          <thead>
            <tr className="border-b border-outline-variant font-body text-label-sm uppercase tracking-wider text-on-surface-variant">
              <th scope="col" className="px-gutter-lg py-gutter-md">Mod / Plugin</th>
              <th scope="col" className="px-gutter-lg py-gutter-md">Size</th>
              <th scope="col" className="px-gutter-lg py-gutter-md">Status</th>
              <th scope="col" className="px-gutter-lg py-gutter-md text-right">Actions</th>
            </tr>
          </thead>
          <tbody>
            {loading && !listing ? (
              <tr>
                <td colSpan={4} className="px-gutter-lg py-section text-center font-body text-body-md text-on-surface-variant">
                  Scanning folder…
                </td>
              </tr>
            ) : !selected ? (
              <tr>
                <td colSpan={4} className="px-gutter-lg py-section text-center font-body text-body-md text-on-surface-variant">
                  {error
                    ? "Could not scan the mods folder. Use Retry above."
                    : "This server loader does not use a managed mods or plugins folder."}
                </td>
              </tr>
            ) : visible.length === 0 ? (
              <tr>
                <td colSpan={4} className="px-gutter-lg py-section text-center font-body text-body-md text-on-surface-variant">
                  {entries.length === 0
                    ? `No ${heading.toLowerCase()} installed yet. Use Install .jar or drop .jar files here.`
                    : "No mods or plugins match the current filter."}
                </td>
              </tr>
            ) : (
              visible.map((entry) => {
                const toggleKey = `toggle:${entry.file_name}`;
                return (
                  <tr key={entry.file_name} className="border-b border-outline-variant last:border-b-0">
                    <td className="px-gutter-lg py-gutter-md">
                      <div className="flex items-center gap-gutter-md">
                        <div className="relative flex h-8 w-8 shrink-0 items-center justify-center" aria-hidden="true">
                          <Hexagon
                            className={`absolute inset-0 h-8 w-8 ${entry.enabled ? "text-secondary-container" : "text-surface-container-high"}`}
                          />
                          <span
                            className={`relative material-symbols-outlined text-body-lg ${entry.enabled ? "text-on-secondary-container" : "text-on-surface-variant"}`}
                          >
                            extension
                          </span>
                        </div>
                        <div className="flex min-w-0 flex-col gap-gutter-xs">
                          <span className="flex flex-wrap items-baseline gap-gutter-xs font-body text-label-lg text-on-surface">
                            <span>{entry.display_name}</span>
                            {entry.version && (
                              <span className="font-mono text-mono-sm font-normal text-on-surface-variant">
                                v{entry.version.replace(/^v/i, "")}
                              </span>
                            )}
                          </span>
                          <span className="break-all font-mono text-mono-sm text-on-surface-variant">
                            {entry.file_name}
                          </span>
                        </div>
                      </div>
                    </td>
                    <td className="px-gutter-lg py-gutter-md font-mono text-mono-sm tabular-nums text-on-surface-variant">
                      {formatBytes(entry.size_bytes)}
                    </td>
                    <td className="px-gutter-lg py-gutter-md">
                      <span
                        className={`inline-flex items-center rounded-full px-gutter-sm py-gutter-xs font-body text-label-sm ${
                          entry.enabled
                            ? "bg-secondary-container text-on-secondary-container"
                            : "bg-primary-container text-on-primary-container"
                        }`}
                      >
                        {entry.enabled ? "Enabled" : "Disabled"}
                      </span>
                    </td>
                    <td className="px-gutter-lg py-gutter-md">
                      <div className="flex items-center justify-end gap-gutter-sm">
                        <button
                          type="button"
                          onClick={() =>
                            void mutate(toggleKey, (folder) =>
                              api.toggleMod(server.id, folder, entry.file_name),
                            )
                          }
                          disabled={pending !== null || loading}
                          className="rounded border border-outline-variant bg-surface-container-lowest px-gutter-md py-gutter-xs font-body text-label-md text-on-surface transition-colors duration-[var(--motion-state)] ease-state hover:bg-surface-container disabled:pointer-events-none disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary"
                        >
                          {pending === toggleKey
                            ? entry.enabled
                              ? "Disabling…"
                              : "Enabling…"
                            : entry.enabled
                              ? "Disable"
                              : "Enable"}
                        </button>
                        <button
                          type="button"
                          onClick={() => setDeleteTarget(entry)}
                          disabled={pending !== null || loading}
                          aria-label={`Delete ${entry.display_name}`}
                          title="Delete"
                          className={ICON_BUTTON}
                        >
                          <span className="material-symbols-outlined text-body-lg" aria-hidden="true">
                            delete
                          </span>
                        </button>
                      </div>
                    </td>
                  </tr>
                );
              })
            )}
          </tbody>
        </table>
      </div>

      {status === "online" && (
        <p className="font-body text-body-md text-on-surface-variant">
          Changes made while the server is running take effect after a restart. Some files may be locked by the running server.
        </p>
      )}

      {deleteTarget && (
        <ConfirmDialog
          title="Delete mod file"
          message={
            <>
              Permanently delete <span className="font-mono text-mono-sm text-on-surface">{deleteTarget.file_name}</span> from{" "}
              <span className="font-mono text-mono-sm text-on-surface">{selectedInfo?.path}</span>? This cannot be undone.
            </>
          }
          confirmLabel="Delete File"
          busy={pending !== null}
          onConfirm={() => {
            const target = deleteTarget;
            setDeleteTarget(null);
            void mutate(`delete:${target.file_name}`, (folder) =>
              api.deleteMod(server.id, folder, target.file_name),
            );
          }}
          onClose={() => setDeleteTarget(null)}
        />
      )}

      {dragging && (
        <div className="pointer-events-none fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-section">
          <div className="flex max-w-md flex-col items-center gap-gutter-sm rounded-lg border-2 border-dashed border-primary bg-surface-container-lowest p-section text-center shadow-xl">
            <span className="material-symbols-outlined text-display-lg text-primary" aria-hidden="true">
              upload_file
            </span>
            <p className="font-display text-title-lg text-on-surface">Drop .jar files to install</p>
            <p className="font-body text-body-md text-on-surface-variant">
              {selectedInfo ? `Into ${selectedInfo.path}` : "Select a mods or plugins folder first."}
            </p>
          </div>
        </div>
      )}
    </section>
  );
}
