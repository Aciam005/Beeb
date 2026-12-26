import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import * as api from "../lib/tauri";
import { chooseAutoJava, javaMismatchWarning, loadJavaInstallations } from "../lib/java";
import { loaderLabel } from "../lib/format";
import { useBeebStore } from "../store/useBeebStore";
import type { DetectedServerInfo, JavaInstallation, ServerEntry } from "../types/beeb";
import { Sidebar } from "../components/Sidebar";
import {
  CARD,
  FOCUS_RING,
  ICON_BUTTON,
  INPUT_CLASS,
  PRIMARY_BUTTON,
  SECONDARY_BUTTON,
} from "../components/ui";

type DetectionState =
  | { state: "idle" }
  | { state: "loading" }
  | { state: "valid"; info: DetectedServerInfo }
  | { state: "error"; message: string };

function Badge({ tone, children }: { tone: "neutral" | "primary" | "success" | "error"; children: string }) {
  const classes = {
    neutral: "bg-surface-container-high text-on-surface-variant",
    primary: "bg-primary-container text-on-primary-container",
    success: "bg-secondary-container text-on-secondary-container",
    error: "bg-error-container text-on-error-container",
  }[tone];
  return (
    <span className={`inline-flex items-center rounded-full px-gutter-sm py-gutter-xs font-body text-label-sm ${classes}`}>
      {children}
    </span>
  );
}

export function NewServerView() {
  const servers = useBeebStore((state) => state.servers);
  const activeServerId = useBeebStore((state) => state.activeServerId);
  const addServerLocal = useBeebStore((state) => state.addServerLocal);
  const selectServer = useBeebStore((state) => state.selectServer);
  const inspectorCollapsed = useBeebStore((state) => state.inspectorCollapsed);
  const toggleInspector = useBeebStore((state) => state.toggleInspector);
  const initError = useBeebStore((state) => state.initError);
  const clearInitError = useBeebStore((state) => state.clearInitError);

  const [name, setName] = useState("");
  const [path, setPath] = useState("");
  const [detection, setDetection] = useState<DetectionState>({ state: "idle" });
  const [browseError, setBrowseError] = useState<string | null>(null);
  const [addError, setAddError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [installations, setInstallations] = useState<JavaInstallation[] | null>(null);

  const nameRef = useRef("");
  const nameTouchedRef = useRef(false);
  const lastSuggestedRef = useRef<string | null>(null);
  const detectionSeq = useRef(0);

  useEffect(() => {
    let cancelled = false;
    loadJavaInstallations().then((list) => {
      if (!cancelled) {
        setInstallations(list);
      }
    });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    const trimmed = path.trim();
    const seq = ++detectionSeq.current;
    if (!trimmed) {
      setDetection({ state: "idle" });
      return;
    }
    setDetection({ state: "loading" });
    setAddError(null);
    const timer = window.setTimeout(() => {
      api
        .detectServer(trimmed)
        .then((info) => {
          if (seq !== detectionSeq.current) {
            return;
          }
          setDetection({ state: "valid", info });
          const currentName = nameRef.current;
          if (
            !nameTouchedRef.current ||
            currentName.trim() === "" ||
            currentName === lastSuggestedRef.current
          ) {
            lastSuggestedRef.current = info.suggested_name;
            nameRef.current = info.suggested_name;
            setName(info.suggested_name);
          }
        })
        .catch((error) => {
          if (seq !== detectionSeq.current) {
            return;
          }
          setDetection({ state: "error", message: api.beebErrorMessage(error) });
        });
    }, 300);
    return () => {
      window.clearTimeout(timer);
    };
  }, [path]);

  function handleNameChange(value: string) {
    nameTouchedRef.current = true;
    nameRef.current = value;
    setName(value);
    setAddError(null);
  }

  async function handleBrowse() {
    setBrowseError(null);
    try {
      const selected = await open({
        title: "Select server launch file",
        multiple: false,
        directory: false,
        filters: [{ name: "Supported launch files", extensions: ["jar", "txt", "bat", "sh"] }],
      });
      if (typeof selected === "string") {
        setPath(selected);
        setAddError(null);
      }
    } catch (error) {
      setBrowseError(api.beebErrorMessage(error));
    }
  }

  async function handleAdd() {
    if (detection.state !== "valid" || name.trim() === "" || adding) {
      return;
    }
    setAdding(true);
    setAddError(null);
    const info = detection.info;
    const entry: ServerEntry = {
      id: "",
      name: name.trim(),
      root_dir: info.root_dir,
      launch_target: info.launch_target,
      loader: info.loader,
      mc_version: info.mc_version,
      java_path_override: null,
      memory_gb: 2,
      gc_preset: "aikar_g1gc",
      custom_jvm_flags: [],
      backup_policy: { enabled: true, interval_hours: 6, retention_count: 10 },
      rcon_telemetry_enabled: false,
      last_started_at: null,
      last_stopped_at: null,
    };
    try {
      const created = await api.addServer(entry);
      addServerLocal(created);
    } catch (error) {
      setAddError(api.beebErrorMessage(error));
      setAdding(false);
    }
  }

  function handleCancel() {
    if (activeServerId) {
      selectServer(activeServerId, "console");
    }
  }

  const validInfo = detection.state === "valid" ? detection.info : null;
  const javaUsed = validInfo !== null && validInfo.launch_target.type !== "custom_script";
  const chosenJava = validInfo && javaUsed ? chooseAutoJava(installations ?? [], validInfo.mc_version) : null;
  const mismatch =
    validInfo && chosenJava ? javaMismatchWarning(validInfo.mc_version, chosenJava.major) : null;

  const gridCols = inspectorCollapsed
    ? "grid-cols-[260px_minmax(0,1fr)_48px]"
    : "grid-cols-[260px_minmax(0,1fr)_300px]";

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

        <header className="flex flex-col gap-gutter-xs">
          <h1 className="font-display text-headline-lg text-on-surface">New Server</h1>
          <p className="font-mono text-mono-sm text-on-surface-variant">
            Pick the .jar, args file, or startup script for an existing server.
          </p>
        </header>

        <form
          onSubmit={(event) => {
            event.preventDefault();
            void handleAdd();
          }}
          className={`${CARD} flex flex-col gap-gutter-lg p-gutter-lg`}
        >
          <label className="flex flex-col gap-gutter-xs">
            <span className="font-body text-label-md text-on-surface">Server Name</span>
            <input
              type="text"
              value={name}
              onChange={(event) => handleNameChange(event.target.value)}
              placeholder="My Minecraft Server"
              autoComplete="off"
              className={INPUT_CLASS}
            />
          </label>

          <div className="flex flex-col gap-gutter-xs">
            <label htmlFor="launch-file-path" className="font-body text-label-md text-on-surface">
              Path to launch file
            </label>
            <div className="flex items-center gap-gutter-sm">
              <div className="relative min-w-0 flex-1">
                <span
                  className="pointer-events-none absolute left-gutter-md top-1/2 -translate-y-1/2 material-symbols-outlined text-body-lg text-on-surface-variant"
                  aria-hidden="true"
                >
                  deployed_code
                </span>
                <input
                  id="launch-file-path"
                  type="text"
                  value={path}
                  onChange={(event) => {
                    setPath(event.target.value);
                    setAddError(null);
                  }}
                  placeholder="server.jar, win_args.txt, unix_args.txt, run.bat, or run.sh"
                  autoComplete="off"
                  spellCheck={false}
                  className={`${INPUT_CLASS} pl-9 font-mono text-mono-sm`}
                />
              </div>
              <button type="button" onClick={() => void handleBrowse()} className={SECONDARY_BUTTON}>
                <span className="material-symbols-outlined text-body-lg" aria-hidden="true">
                  folder_open
                </span>
                <span>Browse</span>
              </button>
            </div>
            <p className="font-body text-body-md text-on-surface-variant">
              Select <span className="font-mono text-mono-sm">.jar</span>, Forge/NeoForge{" "}
              <span className="font-mono text-mono-sm">win_args.txt</span> or{" "}
              <span className="font-mono text-mono-sm">unix_args.txt</span>, or a{" "}
              <span className="font-mono text-mono-sm">.bat</span>/
              <span className="font-mono text-mono-sm">.sh</span> startup script.
            </p>
            {browseError && (
              <p role="alert" className="font-body text-label-sm text-error">
                {browseError}
              </p>
            )}
          </div>

          {addError && (
            <p role="alert" className="rounded border border-error/30 bg-error-container p-gutter-md font-body text-body-md text-on-error-container">
              {addError}
            </p>
          )}

          <div className="flex flex-wrap items-center justify-end gap-gutter-sm">
            <button
              type="button"
              onClick={handleCancel}
              disabled={adding || servers.length === 0}
              title={servers.length === 0 ? "Add a server to leave this screen" : undefined}
              className={SECONDARY_BUTTON}
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={detection.state !== "valid" || name.trim() === "" || adding}
              className={PRIMARY_BUTTON}
            >
              <span className="material-symbols-outlined text-body-lg" aria-hidden="true">
                add
              </span>
              <span>{adding ? "Adding…" : "Add Server"}</span>
            </button>
          </div>
        </form>
      </main>

      {inspectorCollapsed ? (
        <aside className="flex min-h-0 flex-col items-center gap-gutter-lg border-l border-outline-variant bg-surface-container-low p-gutter-xs">
          <button
            type="button"
            onClick={() => void toggleInspector()}
            aria-label="Expand server preview"
            aria-expanded={false}
            title="Expand server preview"
            className={ICON_BUTTON}
          >
            <span className="material-symbols-outlined text-title-md" aria-hidden="true">
              right_panel_open
            </span>
          </button>
        </aside>
      ) : (
        <aside className="flex min-h-0 flex-col gap-gutter-lg overflow-y-auto border-l border-outline-variant bg-surface-container-low p-gutter-lg">
          <div className="flex items-center justify-between gap-gutter-sm">
            <button
              type="button"
              onClick={() => void toggleInspector()}
              aria-label="Collapse server preview"
              aria-expanded={true}
              title="Collapse server preview"
              className={ICON_BUTTON}
            >
              <span className="material-symbols-outlined text-title-md" aria-hidden="true">
                right_panel_close
              </span>
            </button>
            <h2 className="font-display text-title-lg text-on-surface">Server Preview</h2>
          </div>

          <article className={`${CARD} flex flex-col gap-gutter-md p-gutter-md`}>
            <header className="flex flex-wrap items-center justify-between gap-gutter-sm">
              <h3 className="font-body text-label-md text-on-surface-variant">Selected File</h3>
              {detection.state === "valid" && <Badge tone="success">Valid</Badge>}
              {detection.state === "loading" && <Badge tone="primary">Checking…</Badge>}
              {detection.state === "error" && <Badge tone="error">Invalid</Badge>}
              {detection.state === "idle" && <Badge tone="neutral">Awaiting path</Badge>}
            </header>

            <p className="break-all font-mono text-mono-sm text-on-surface">
              {path.trim() || "No launch file selected yet."}
            </p>

            {detection.state === "error" && (
              <p role="alert" className="rounded border border-error/30 bg-error-container p-gutter-sm font-body text-body-md text-on-error-container">
                {detection.message}
              </p>
            )}

            {validInfo && (
              <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-gutter-md gap-y-gutter-sm border-t border-outline-variant pt-gutter-md font-body text-body-md">
                <dt className="text-on-surface-variant">Loader</dt>
                <dd className="text-on-surface">{loaderLabel(validInfo.loader)}</dd>
                <dt className="text-on-surface-variant">Minecraft</dt>
                <dd className="font-mono text-mono-sm text-on-surface">
                  {validInfo.mc_version ?? "Unknown version"}
                </dd>
                <dt className="text-on-surface-variant">Port</dt>
                <dd className="font-mono text-mono-sm tabular-nums text-on-surface">
                  {validInfo.server_port}
                </dd>
                <dt className="text-on-surface-variant">EULA</dt>
                <dd className="text-on-surface">
                  {validInfo.eula_accepted ? "Accepted" : "Prompted on first start"}
                </dd>
                <dt className="text-on-surface-variant">Root folder</dt>
                <dd className="break-all font-mono text-mono-sm text-on-surface">
                  {validInfo.root_dir}
                </dd>
              </dl>
            )}

            {validInfo && javaUsed && (
              <div className="flex flex-col gap-gutter-xs border-t border-outline-variant pt-gutter-md font-body text-body-md">
                <span className="font-body text-label-md text-on-surface-variant">Java Runtime</span>
                {installations === null ? (
                  <span className="text-on-surface-variant">Detecting Java runtimes…</span>
                ) : chosenJava ? (
                  <span className="break-all text-on-surface">
                    Auto: Java {chosenJava.version}
                    {chosenJava.vendor ? ` · ${chosenJava.vendor}` : ""}
                  </span>
                ) : (
                  <span role="alert" className="rounded border border-error/30 bg-error-container p-gutter-sm text-body-md text-on-error-container">
                    No Java runtime was found. You can still add the server, but it will not start until Java is available or selected in Server Settings.
                  </span>
                )}
                {mismatch && (
                  <p role="alert" className="rounded border border-primary/30 bg-surface-variant p-gutter-sm font-body text-body-md text-on-surface">
                    {mismatch}
                  </p>
                )}
              </div>
            )}

            {validInfo && !javaUsed && (
              <p className="border-t border-outline-variant pt-gutter-md font-body text-body-md text-on-surface-variant">
                Custom scripts launch directly; Beeb does not add Java or JVM flags.
              </p>
            )}
          </article>
        </aside>
      )}
    </div>
  );
}
