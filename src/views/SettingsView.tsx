import { useEffect, useState, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import * as api from "../lib/tauri";
import { chooseAutoJava, javaMismatchWarning, loadJavaInstallations } from "../lib/java";
import { useBeebStore } from "../store/useBeebStore";
import type {
  GcPreset,
  JavaInstallation,
  ServerEntry,
  SimpleServerProperties,
} from "../types/beeb";
import {
  ConfirmDialog,
  CARD,
  DESTRUCTIVE_BUTTON,
  FOCUS_RING,
  INPUT_CLASS,
  PRIMARY_BUTTON,
  SECONDARY_BUTTON,
  Toast,
} from "../components/ui";
import { RemoveServerModal } from "../components/Modals";

interface SimpleDraft {
  motd: string;
  server_port: string;
  max_players: string;
  gamemode: string;
  difficulty: string;
  view_distance: string;
  level_seed: string;
  white_list: boolean;
  online_mode: boolean;
  pvp: boolean;
  enable_command_block: boolean;
  level_name: string;
  enable_rcon: boolean;
  rcon_port: string;
}

interface EntryDraft {
  java_path_override: string | null;
  memory_gb: string;
  gc_preset: GcPreset;
  flags: string;
  rcon_telemetry_enabled: boolean;
}

type SimpleErrors = Partial<Record<keyof SimpleDraft, string>>;

const GAMEMODES = [
  { value: "survival", label: "Survival" },
  { value: "creative", label: "Creative" },
  { value: "adventure", label: "Adventure" },
  { value: "spectator", label: "Spectator" },
];

const DIFFICULTIES = [
  { value: "peaceful", label: "Peaceful" },
  { value: "easy", label: "Easy" },
  { value: "normal", label: "Normal" },
  { value: "hard", label: "Hard" },
];

const GC_PRESETS: Array<{ value: GcPreset; label: string }> = [
  { value: "aikar_g1gc", label: "G1GC (Aikar's Flags)" },
  { value: "generational_zgc", label: "Generational ZGC (Java 21+)" },
  { value: "default_jvm", label: "Default JVM" },
];

function toSimpleDraft(properties: SimpleServerProperties): SimpleDraft {
  return {
    motd: properties.motd,
    server_port: String(properties.server_port),
    max_players: String(properties.max_players),
    gamemode: properties.gamemode,
    difficulty: properties.difficulty,
    view_distance: String(properties.view_distance),
    level_seed: properties.level_seed,
    white_list: properties.white_list,
    online_mode: properties.online_mode,
    pvp: properties.pvp,
    enable_command_block: properties.enable_command_block,
    level_name: properties.level_name,
    enable_rcon: properties.enable_rcon,
    rcon_port: String(properties.rcon_port),
  };
}

function parseInteger(value: string, min: number, max: number): number | null {
  const trimmed = value.trim();
  if (!/^\d+$/.test(trimmed)) {
    return null;
  }
  const parsed = Number(trimmed);
  return Number.isSafeInteger(parsed) && parsed >= min && parsed <= max ? parsed : null;
}

function parseSimpleDraft(draft: SimpleDraft): {
  value: SimpleServerProperties | null;
  errors: SimpleErrors;
} {
  const errors: SimpleErrors = {};
  const serverPort = parseInteger(draft.server_port, 1, 65535);
  if (serverPort === null) {
    errors.server_port = "Port must be a whole number between 1 and 65535.";
  }
  const maxPlayers = parseInteger(draft.max_players, 1, 4_294_967_295);
  if (maxPlayers === null) {
    errors.max_players = "Max players must be a whole number of at least 1.";
  }
  const viewDistance = parseInteger(draft.view_distance, 3, 32);
  if (viewDistance === null) {
    errors.view_distance = "View distance must be a whole number between 3 and 32.";
  }
  const rconPort = parseInteger(draft.rcon_port, 1, 65535);
  if (rconPort === null) {
    errors.rcon_port = "RCON port must be a whole number between 1 and 65535.";
  }
  if (!GAMEMODES.some((item) => item.value === draft.gamemode)) {
    errors.gamemode = "Choose a valid gamemode.";
  }
  if (!DIFFICULTIES.some((item) => item.value === draft.difficulty)) {
    errors.difficulty = "Choose a valid difficulty.";
  }
  if (draft.motd.includes("\0")) {
    errors.motd = "MOTD cannot contain NUL characters.";
  }
  if (Object.keys(errors).length > 0) {
    return { value: null, errors };
  }
  return {
    errors,
    value: {
      motd: draft.motd,
      server_port: serverPort!,
      max_players: maxPlayers!,
      gamemode: draft.gamemode,
      difficulty: draft.difficulty,
      view_distance: viewDistance!,
      level_seed: draft.level_seed,
      white_list: draft.white_list,
      online_mode: draft.online_mode,
      pvp: draft.pvp,
      enable_command_block: draft.enable_command_block,
      level_name: draft.level_name,
      enable_rcon: draft.enable_rcon,
      rcon_port: rconPort!,
    },
  };
}

function toEntryDraft(server: ServerEntry): EntryDraft {
  return {
    java_path_override: server.java_path_override,
    memory_gb: String(server.memory_gb),
    gc_preset: server.gc_preset,
    flags: server.custom_jvm_flags.join("\n"),
    rcon_telemetry_enabled: server.rcon_telemetry_enabled,
  };
}

function flagsFromText(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
}

function entryKey(draft: EntryDraft): string {
  return JSON.stringify({
    java_path_override: draft.java_path_override,
    memory_gb: draft.memory_gb.trim(),
    gc_preset: draft.gc_preset,
    flags: flagsFromText(draft.flags),
    rcon_telemetry_enabled: draft.rcon_telemetry_enabled,
  });
}

function Field({
  label,
  error,
  hint,
  children,
  className = "",
}: {
  label: string;
  error?: string;
  hint?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <label className={`flex flex-col gap-gutter-xs ${className}`}>
      <span className="font-body text-label-md text-on-surface">{label}</span>
      {children}
      {hint && <span className="font-body text-body-md text-on-surface-variant">{hint}</span>}
      {error && (
        <span role="alert" className="font-body text-label-sm text-error">
          {error}
        </span>
      )}
    </label>
  );
}

function CheckCard({
  checked,
  onChange,
  disabled,
  title,
  description,
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  title: string;
  description: string;
}) {
  return (
    <label className="flex cursor-pointer items-start justify-between gap-gutter-md rounded border border-outline-variant bg-surface-container-low p-gutter-md has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-60">
      <span className="flex flex-col gap-gutter-xs">
        <span className="font-body text-label-md text-on-surface">{title}</span>
        <span className="font-body text-body-md text-on-surface-variant">{description}</span>
      </span>
      <input
        type="checkbox"
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.target.checked)}
        className="mt-1 h-4 w-4 shrink-0 accent-primary"
      />
    </label>
  );
}

export function SettingsView({ server }: { server: ServerEntry }) {
  const replaceServerLocal = useBeebStore((state) => state.replaceServerLocal);
  const isCustomScript = server.launch_target.type === "custom_script";

  const [simpleLoaded, setSimpleLoaded] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [retry, setRetry] = useState(0);
  const [baseline, setBaseline] = useState<SimpleServerProperties | null>(null);
  const [draft, setDraft] = useState<SimpleDraft | null>(null);
  const [entryBaseline, setEntryBaseline] = useState<EntryDraft | null>(null);
  const [entryDraft, setEntryDraft] = useState<EntryDraft | null>(null);

  const [advanced, setAdvanced] = useState(false);
  const [rawBaseline, setRawBaseline] = useState("");
  const [rawDraft, setRawDraft] = useState("");
  const [rawLoaded, setRawLoaded] = useState(false);
  const [rawLoading, setRawLoading] = useState(false);
  const [switching, setSwitching] = useState(false);
  const [pendingMode, setPendingMode] = useState<boolean | null>(null);

  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const [removeOpen, setRemoveOpen] = useState(false);

  const [installations, setInstallations] = useState<JavaInstallation[]>([]);
  const [javaLoaded, setJavaLoaded] = useState(false);
  const [extras, setExtras] = useState<JavaInstallation[]>([]);
  const [overrideProbe, setOverrideProbe] = useState(false);
  const [javaPending, setJavaPending] = useState(false);
  const [javaError, setJavaError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setSimpleLoaded(false);
    setLoadError(null);
    setError(null);
    setAdvanced(false);
    setRawLoaded(false);
    setRawDraft("");
    setRawBaseline("");
    api
      .getSimpleProperties(server.id)
      .then((properties) => {
        if (cancelled) {
          return;
        }
        setBaseline(properties);
        setDraft(toSimpleDraft(properties));
        const entry = toEntryDraft(server);
        setEntryBaseline(entry);
        setEntryDraft(entry);
        setSimpleLoaded(true);
      })
      .catch((err) => {
        if (!cancelled) {
          setLoadError(api.beebErrorMessage(err));
        }
      });
    return () => {
      cancelled = true;
    };
    // The entry baseline is intentionally captured when loading a server, not on every store update.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [retry, server.id]);

  useEffect(() => {
    let cancelled = false;
    loadJavaInstallations().then((list) => {
      if (!cancelled) {
        setInstallations(list);
        setJavaLoaded(true);
      }
    });
    return () => {
      cancelled = true;
    };
  }, [server.id]);

  function addExtraRuntime(info: JavaInstallation) {
    setExtras((current) =>
      current.some((item) => item.path.toLowerCase() === info.path.toLowerCase())
        ? current
        : [...current, info],
    );
  }

  useEffect(() => {
    const override = server.java_path_override;
    if (!override) {
      setOverrideProbe(false);
      return;
    }
    let cancelled = false;
    setOverrideProbe(true);
    api
      .probeJava(override)
      .then((info) => {
        if (!cancelled && info) {
          addExtraRuntime(info);
        }
      })
      .catch(() => {})
      .finally(() => {
        if (!cancelled) {
          setOverrideProbe(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [server.id, server.java_path_override]);

  async function refreshSimpleFromDisk(): Promise<boolean> {
    try {
      const properties = await api.getSimpleProperties(server.id);
      setBaseline(properties);
      setDraft(toSimpleDraft(properties));
      return true;
    } catch (err) {
      setError(api.beebErrorMessage(err));
      return false;
    }
  }

  async function loadRawAndSwitch(): Promise<boolean> {
    setRawLoading(true);
    setError(null);
    try {
      const raw = await api.getRawProperties(server.id);
      setRawBaseline(raw);
      setRawDraft(raw);
      setRawLoaded(true);
      return true;
    } catch (err) {
      setError(api.beebErrorMessage(err));
      return false;
    } finally {
      setRawLoading(false);
    }
  }

  async function performSwitch(targetAdvanced: boolean, discard: boolean) {
    setPendingMode(null);
    setSwitching(true);
    setError(null);
    try {
      if (targetAdvanced) {
        if (discard) {
          if (baseline) {
            setDraft(toSimpleDraft(baseline));
          }
          setEntryDraft(entryBaseline);
          setEntryBaseline(entryBaseline);
        }
        if (await loadRawAndSwitch()) {
          setAdvanced(true);
        }
      } else {
        if (discard) {
          setRawDraft(rawBaseline);
        }
        if (await refreshSimpleFromDisk()) {
          setAdvanced(false);
        }
      }
    } finally {
      setSwitching(false);
    }
  }

  function requestMode(targetAdvanced: boolean) {
    if (switching || saving || rawLoading || targetAdvanced === advanced) {
      return;
    }
    const modeDirty = targetAdvanced
      ? (baseline !== null && draft !== null && !simpleEqualDraft(draft, baseline)) ||
        (entryBaseline !== null && entryDraft !== null && entryKey(entryDraft) !== entryKey(entryBaseline))
      : rawLoaded && rawDraft !== rawBaseline;
    if (modeDirty) {
      setPendingMode(targetAdvanced);
    } else {
      void performSwitch(targetAdvanced, false);
    }
  }

  function simpleEqualDraft(current: SimpleDraft, persisted: SimpleServerProperties): boolean {
    const parsed = parseSimpleDraft(current);
    return parsed.value !== null && JSON.stringify(parsed.value) === JSON.stringify(persisted);
  }

  const parsed = draft ? parseSimpleDraft(draft) : null;
  const simpleDirty =
    baseline !== null && draft !== null && (parsed?.value ? !simpleEqualDraft(draft, baseline) : true);
  const entryDirty =
    entryBaseline !== null &&
    entryDraft !== null &&
    entryKey(entryBaseline) !== entryKey(entryDraft);
  const rawDirty = rawLoaded && rawDraft !== rawBaseline;
  const dirty = advanced ? rawDirty : simpleDirty || entryDirty;

  const runtimeOptions: JavaInstallation[] = [];
  for (const item of [...installations, ...extras]) {
    if (!runtimeOptions.some((existing) => existing.path.toLowerCase() === item.path.toLowerCase())) {
      runtimeOptions.push(item);
    }
  }

  const overridePath = entryDraft?.java_path_override ?? null;
  const effectiveJava = overridePath
    ? (runtimeOptions.find(
        (item) => item.path.toLowerCase() === overridePath.toLowerCase(),
      ) ?? null)
    : chooseAutoJava(installations, server.mc_version);
  const overrideMissing =
    Boolean(overridePath) && !effectiveJava && javaLoaded && !overrideProbe;

  const entryErrors: string[] = [];
  const memoryValue = entryDraft
    ? parseInteger(entryDraft.memory_gb, 1, 4_294_967_295)
    : null;
  if (entryDraft && !isCustomScript && memoryValue === null) {
    entryErrors.push("Maximum RAM must be a whole number of at least 1 GB.");
  }
  if (
    entryDraft &&
    !isCustomScript &&
    entryDraft.gc_preset === "generational_zgc" &&
    effectiveJava !== null &&
    effectiveJava.major < 21
  ) {
    entryErrors.push(
      `Generational ZGC requires Java 21 or newer, but Java ${effectiveJava.major} is selected.`,
    );
  }

  const mismatch =
    !isCustomScript && effectiveJava
      ? javaMismatchWarning(server.mc_version, effectiveJava.major)
      : null;

  const simpleInvalid = !advanced && (parsed === null || parsed.value === null || entryErrors.length > 0);
  const canSave = advanced
    ? rawLoaded && rawDirty && !saving
    : simpleLoaded && dirty && !simpleInvalid && !saving;

  function updateDraft(patch: Partial<SimpleDraft>) {
    setDraft((current) => (current ? { ...current, ...patch } : current));
  }

  function updateEntry(patch: Partial<EntryDraft>) {
    setEntryDraft((current) => (current ? { ...current, ...patch } : current));
  }

  async function handleReset() {
    if (advanced) {
      setRawDraft(rawBaseline);
    } else {
      if (baseline) {
        setDraft(toSimpleDraft(baseline));
      }
      setEntryDraft(entryBaseline);
      setError(null);
    }
  }

  async function handleSaveSimple() {
    if (!draft || !parsed?.value || entryErrors.length > 0 || !entryDraft || !entryBaseline) {
      return;
    }
    setSaving(true);
    setError(null);
    const propertiesToSave = parsed.value;
    const shouldSaveEntry = entryDirty;
    const entrySnapshot = entryDraft;
    let propertiesSaved: SimpleServerProperties | null = null;
    try {
      propertiesSaved = await api.saveSimpleProperties(server.id, propertiesToSave);
      setBaseline(propertiesSaved);
      setDraft(toSimpleDraft(propertiesSaved));
      setRawLoaded(false);
      if (shouldSaveEntry) {
        const fresh = (await api.listServers()).find((item) => item.id === server.id);
        if (!fresh) {
          throw new Error("The server is no longer registered.");
        }
        const memory = parseInteger(entrySnapshot.memory_gb, 1, 4_294_967_295);
        if (memory === null) {
          throw new Error("Maximum RAM must be a whole number of at least 1 GB.");
        }
        const updated = await api.updateServer({
          ...fresh,
          java_path_override: entrySnapshot.java_path_override,
          memory_gb: memory,
          gc_preset: entrySnapshot.gc_preset,
          custom_jvm_flags: flagsFromText(entrySnapshot.flags),
          rcon_telemetry_enabled: entrySnapshot.rcon_telemetry_enabled,
        });
        replaceServerLocal(updated);
        const nextEntry = toEntryDraft(updated);
        setEntryBaseline(nextEntry);
        setEntryDraft(nextEntry);
      }
      setToast("Settings saved.");
    } catch (err) {
      if (propertiesSaved) {
        setError(
          `World settings were saved, but JVM & memory settings failed: ${api.beebErrorMessage(err)}`,
        );
      } else {
        setError(api.beebErrorMessage(err));
      }
    } finally {
      setSaving(false);
    }
  }

  async function handleSaveRaw() {
    if (!rawLoaded || !rawDirty) {
      return;
    }
    setSaving(true);
    setError(null);
    try {
      await api.saveRawProperties(server.id, rawDraft);
      setRawBaseline(rawDraft);
      if (await refreshSimpleFromDisk()) {
        setToast("server.properties saved.");
      }
    } catch (err) {
      setError(api.beebErrorMessage(err));
    } finally {
      setSaving(false);
    }
  }

  async function handleBrowseJava() {
    if (javaPending || saving) {
      return;
    }
    setJavaError(null);
    try {
      const selected = await open({
        title: "Select Java executable",
        multiple: false,
        directory: false,
      });
      if (typeof selected !== "string") {
        return;
      }
      setJavaPending(true);
      try {
        const info = await api.probeJava(selected);
        if (!info) {
          setJavaError("That file is not a usable Java executable.");
        } else {
          addExtraRuntime(info);
          updateEntry({ java_path_override: info.path });
        }
      } catch (err) {
        setJavaError(api.beebErrorMessage(err));
      } finally {
        setJavaPending(false);
      }
    } catch (err) {
      setJavaError(api.beebErrorMessage(err));
    }
  }

  function handleBrowseSelection(value: string) {
    setJavaError(null);
    if (value === "__auto__") {
      updateEntry({ java_path_override: null });
    } else {
      updateEntry({ java_path_override: value });
    }
  }

  const modeToggleClass = `inline-flex items-center justify-center gap-gutter-xs rounded border px-gutter-md py-gutter-sm font-body text-label-lg transition-colors duration-[var(--motion-state)] ease-state disabled:pointer-events-none disabled:opacity-60 ${FOCUS_RING} ${
    advanced
      ? "border-primary/40 bg-surface-variant text-primary"
      : "border-outline-variant bg-surface-container-lowest text-on-surface hover:bg-surface-container-low"
  }`;

  return (
    <section className="flex flex-col gap-gutter-lg">
      <div className="flex flex-wrap items-center justify-between gap-gutter-md">
        <h2 className="font-display text-title-lg text-on-surface">Server Configuration</h2>
        <div className="flex flex-wrap items-center gap-gutter-sm">
          <span
            role="status"
            className={`inline-flex items-center gap-gutter-xs font-body text-label-sm ${
              dirty ? "text-primary" : "text-on-surface-variant"
            }`}
          >
            <span
              className={`h-1.5 w-1.5 rounded-full ${dirty ? "bg-primary" : "bg-outline"}`}
              aria-hidden="true"
            />
            {dirty ? "Unsaved changes" : "All changes saved"}
          </span>
          <button
            type="button"
            aria-pressed={advanced}
            onClick={() => requestMode(!advanced)}
            disabled={!simpleLoaded || switching || saving || rawLoading}
            className={modeToggleClass}
          >
            <span className="material-symbols-outlined text-body-lg" aria-hidden="true">
              code
            </span>
            <span>{advanced ? "Simple" : "Advanced"}</span>
          </button>
          <button
            type="button"
            onClick={() => void handleReset()}
            disabled={!dirty || saving || switching}
            className={SECONDARY_BUTTON}
          >
            Reset
          </button>
          <button
            type="button"
            onClick={() => void (advanced ? handleSaveRaw() : handleSaveSimple())}
            disabled={!canSave}
            className={PRIMARY_BUTTON}
          >
            {saving ? "Saving…" : "Save Changes"}
          </button>
        </div>
      </div>

      {error && (
        <p role="alert" className="rounded border border-error/30 bg-error-container px-gutter-md py-gutter-sm font-body text-body-md text-on-error-container">
          {error}
        </p>
      )}

      {loadError && !simpleLoaded ? (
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
      ) : !simpleLoaded ? (
        <div className={`${CARD} p-section text-center font-body text-body-md text-on-surface-variant`}>
          Loading server.properties…
        </div>
      ) : advanced ? (
        <div className={`${CARD} flex flex-col gap-gutter-sm p-gutter-lg`}>
          <div className="flex flex-col gap-gutter-xs">
            <h3 className="font-display text-title-md text-on-surface">Raw server.properties</h3>
            <p className="font-body text-body-md text-on-surface-variant">
              Edit the full file as UTF-8. Saving replaces the file content exactly as written.
            </p>
          </div>
          {rawLoading ? (
            <p className="py-section text-center font-body text-body-md text-on-surface-variant">
              Loading raw file…
            </p>
          ) : (
            <textarea
              value={rawDraft}
              onChange={(event) => setRawDraft(event.target.value)}
              disabled={saving || switching || !rawLoaded}
              spellCheck={false}
              autoCapitalize="off"
              autoCorrect="off"
              aria-label="Raw server.properties"
              className="min-h-[440px] w-full resize-y rounded border border-outline-variant bg-surface-container-lowest p-gutter-md font-mono text-mono-md text-on-surface focus:border-primary focus:outline-none focus:ring-1 focus:ring-primary disabled:opacity-60"
            />
          )}
        </div>
      ) : (
        draft &&
        entryDraft && (
          <>
            <article className={`${CARD} flex flex-col gap-gutter-md p-gutter-lg`}>
              <header className="flex flex-wrap items-center justify-between gap-gutter-sm border-b border-outline-variant pb-gutter-sm">
                <h3 className="font-display text-title-md text-on-surface">General &amp; World</h3>
                <span className="font-body text-label-sm text-on-surface-variant">Requires restart</span>
              </header>

              <Field label="Message of the Day (MOTD)" error={parsed?.errors.motd}>
                <input
                  type="text"
                  value={draft.motd}
                  disabled={saving}
                  onChange={(event) => updateDraft({ motd: event.target.value })}
                  className={INPUT_CLASS}
                />
              </Field>

              <div className="grid gap-gutter-md sm:grid-cols-2">
                <Field label="Server Port" error={parsed?.errors.server_port}>
                  <input
                    type="number"
                    min={1}
                    max={65535}
                    value={draft.server_port}
                    disabled={saving}
                    onChange={(event) => updateDraft({ server_port: event.target.value })}
                    className={`${INPUT_CLASS} font-mono text-mono-sm tabular-nums`}
                  />
                </Field>
                <Field label="Max Players" error={parsed?.errors.max_players}>
                  <input
                    type="number"
                    min={1}
                    step={1}
                    value={draft.max_players}
                    disabled={saving}
                    onChange={(event) => updateDraft({ max_players: event.target.value })}
                    className={`${INPUT_CLASS} font-mono text-mono-sm tabular-nums`}
                  />
                </Field>
                <Field label="Default Gamemode" error={parsed?.errors.gamemode}>
                  <select
                    value={draft.gamemode}
                    disabled={saving}
                    onChange={(event) => updateDraft({ gamemode: event.target.value })}
                    className={INPUT_CLASS}
                  >
                    {GAMEMODES.map((item) => (
                      <option key={item.value} value={item.value}>
                        {item.label}
                      </option>
                    ))}
                  </select>
                </Field>
                <Field label="Difficulty" error={parsed?.errors.difficulty}>
                  <select
                    value={draft.difficulty}
                    disabled={saving}
                    onChange={(event) => updateDraft({ difficulty: event.target.value })}
                    className={INPUT_CLASS}
                  >
                    {DIFFICULTIES.map((item) => (
                      <option key={item.value} value={item.value}>
                        {item.label}
                      </option>
                    ))}
                  </select>
                </Field>
                <Field label="View Distance (Chunks)" error={parsed?.errors.view_distance}>
                  <input
                    type="number"
                    min={3}
                    max={32}
                    value={draft.view_distance}
                    disabled={saving}
                    onChange={(event) => updateDraft({ view_distance: event.target.value })}
                    className={`${INPUT_CLASS} font-mono text-mono-sm tabular-nums`}
                  />
                </Field>
                <Field label="World Seed">
                  <input
                    type="text"
                    value={draft.level_seed}
                    disabled={saving}
                    onChange={(event) => updateDraft({ level_seed: event.target.value })}
                    placeholder="Random"
                    autoComplete="off"
                    spellCheck={false}
                    className={`${INPUT_CLASS} font-mono text-mono-sm`}
                  />
                </Field>
              </div>
            </article>

            <article className={`${CARD} flex flex-col gap-gutter-md p-gutter-lg`}>
              <header className="flex flex-wrap items-center justify-between gap-gutter-sm border-b border-outline-variant pb-gutter-sm">
                <h3 className="font-display text-title-md text-on-surface">Gameplay &amp; Security</h3>
                <span className="font-body text-label-sm text-on-surface-variant">Requires restart</span>
              </header>

              <div className="grid gap-gutter-md sm:grid-cols-2">
                <CheckCard
                  checked={draft.white_list}
                  onChange={(checked) => updateDraft({ white_list: checked })}
                  disabled={saving}
                  title="Whitelist"
                  description="Allow approved players only"
                />
                <CheckCard
                  checked={draft.online_mode}
                  onChange={(checked) => updateDraft({ online_mode: checked })}
                  disabled={saving}
                  title="Online Mode"
                  description="Verify Mojang authentication"
                />
                <CheckCard
                  checked={draft.pvp}
                  onChange={(checked) => updateDraft({ pvp: checked })}
                  disabled={saving}
                  title="PvP Combat"
                  description="Players can damage each other"
                />
                <CheckCard
                  checked={draft.enable_command_block}
                  onChange={(checked) => updateDraft({ enable_command_block: checked })}
                  disabled={saving}
                  title="Command Blocks"
                  description="Enable redstone command execution"
                />
                <div className="sm:col-span-2">
                  <CheckCard
                    checked={entryDraft.rcon_telemetry_enabled}
                    onChange={(checked) => updateEntry({ rcon_telemetry_enabled: checked })}
                    disabled={saving}
                    title="RCON telemetry (optional)"
                    description={
                      baseline?.enable_rcon
                        ? "Allow Beeb to query read-only TPS using the RCON password from server.properties. No password is shown here."
                        : "RCON is disabled in server.properties. Enable it in Advanced mode and set rcon.password before telemetry can work."
                    }
                  />
                </div>
              </div>
            </article>

            <article className={`${CARD} flex flex-col gap-gutter-md p-gutter-lg`}>
              <header className="flex flex-wrap items-center justify-between gap-gutter-sm border-b border-outline-variant pb-gutter-sm">
                <h3 className="font-display text-title-md text-on-surface">JVM &amp; Memory Allocation</h3>
                <span className="font-mono text-mono-sm text-on-surface-variant">
                  {effectiveJava ? `Java ${effectiveJava.version}` : "Java --"}
                </span>
              </header>

              {isCustomScript && (
                <p className="rounded border border-outline-variant bg-surface-container-low p-gutter-md font-body text-body-md text-on-surface-variant">
                  This server uses a custom startup script. Beeb launches the script directly and does not apply Java, memory, GC, or JVM flag settings to it.
                </p>
              )}

              <div className="grid gap-gutter-md sm:grid-cols-2">
                <Field
                  label="Java Runtime"
                  className="sm:col-span-2"
                  hint={
                    isCustomScript
                      ? undefined
                      : overridePath
                        ? overrideMissing
                          ? "The selected Java executable is not usable. Choose another runtime or Auto."
                          : "Beeb launches this server with the selected Java executable."
                        : effectiveJava
                          ? `Auto selects Java ${effectiveJava.version}${effectiveJava.vendor ? ` (${effectiveJava.vendor})` : ""} for this server.`
                          : javaLoaded
                            ? "No Java runtime was detected on this machine."
                            : "Detecting Java runtimes…"
                  }
                >
                  <div className="flex flex-wrap items-center gap-gutter-sm">
                    <select
                      value={overridePath ?? "__auto__"}
                      disabled={saving || isCustomScript || javaPending}
                      onChange={(event) => handleBrowseSelection(event.target.value)}
                      className={`${INPUT_CLASS} min-w-0 flex-1`}
                    >
                      <option value="__auto__">Auto (recommended runtime)</option>
                      {runtimeOptions.map((item) => (
                        <option key={item.path} value={item.path}>
                          Java {item.version}
                          {item.vendor ? ` · ${item.vendor}` : ""} — {item.path}
                        </option>
                      ))}
                      {overridePath && !runtimeOptions.some((item) => item.path === overridePath) && (
                        <option value={overridePath}>{overridePath} (not usable)</option>
                      )}
                    </select>
                    <button
                      type="button"
                      onClick={() => void handleBrowseJava()}
                      disabled={saving || isCustomScript || javaPending}
                      className={SECONDARY_BUTTON}
                    >
                      <span className="material-symbols-outlined text-body-lg" aria-hidden="true">
                        folder_open
                      </span>
                      <span>{javaPending ? "Checking…" : "Browse"}</span>
                    </button>
                  </div>
                </Field>
              </div>

              {overrideMissing && (
                <p role="alert" className="rounded border border-error/30 bg-error-container p-gutter-md font-body text-body-md text-on-error-container">
                  The configured Java executable is missing or unusable: <span className="break-all font-mono text-mono-sm">{overridePath}</span>
                </p>
              )}
              {javaError && (
                <p role="alert" className="rounded border border-error/30 bg-error-container p-gutter-md font-body text-body-md text-on-error-container">
                  {javaError}
                </p>
              )}
              {!isCustomScript && javaLoaded && installations.length === 0 && !overridePath && (
                <p role="alert" className="rounded border border-primary/30 bg-surface-variant p-gutter-md font-body text-body-md text-on-surface">
                  No Java runtime was found. You can still save settings, but the server will not start until Java is installed or selected.
                </p>
              )}
              {mismatch && (
                <p role="alert" className="rounded border border-primary/30 bg-surface-variant p-gutter-md font-body text-body-md text-on-surface">
                  {mismatch}
                </p>
              )}

              <div className="grid gap-gutter-md sm:grid-cols-2">
                <Field label="Maximum RAM (GB)">
                  <input
                    type="number"
                    min={1}
                    step={1}
                    value={entryDraft.memory_gb}
                    disabled={saving || isCustomScript}
                    onChange={(event) => updateEntry({ memory_gb: event.target.value })}
                    className={`${INPUT_CLASS} font-mono text-mono-sm tabular-nums`}
                  />
                </Field>
                <Field label="Garbage Collector">
                  <select
                    value={entryDraft.gc_preset}
                    disabled={saving || isCustomScript}
                    onChange={(event) =>
                      updateEntry({ gc_preset: event.target.value as GcPreset })
                    }
                    className={INPUT_CLASS}
                  >
                    {GC_PRESETS.map((item) => (
                      <option key={item.value} value={item.value}>
                        {item.label}
                      </option>
                    ))}
                  </select>
                </Field>
                <Field
                  label="Startup Flags"
                  className="sm:col-span-2"
                  hint="Extra JVM arguments, one per line. Beeb adds -Xms/-Xmx and the selected GC flags automatically."
                >
                  <textarea
                    value={entryDraft.flags}
                    disabled={saving || isCustomScript}
                    onChange={(event) => updateEntry({ flags: event.target.value })}
                    rows={2}
                    spellCheck={false}
                    placeholder={"-Dexample.property=value"}
                    className={`${INPUT_CLASS} resize-y font-mono text-mono-sm`}
                  />
                </Field>
              </div>

              {entryErrors.length > 0 && (
                <div role="alert" className="flex flex-col gap-gutter-xs rounded border border-error/30 bg-error-container p-gutter-md font-body text-body-md text-on-error-container">
                  {entryErrors.map((message) => (
                    <p key={message}>{message}</p>
                  ))}
                </div>
              )}
            </article>

            <article className="rounded-md border border-error/40 bg-surface-container-lowest p-gutter-lg">
              <div className="flex flex-wrap items-center justify-between gap-gutter-md">
                <div className="flex min-w-0 flex-col gap-gutter-xs">
                  <h3 className="font-display text-title-md text-error">Danger Zone</h3>
                  <p className="font-body text-body-md text-on-surface-variant">
                    Remove this server from Beeb. Nothing on disk is deleted unless you explicitly opt in inside the confirmation dialog.
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => setRemoveOpen(true)}
                  disabled={saving}
                  className={DESTRUCTIVE_BUTTON}
                >
                  Remove Server from Beeb
                </button>
              </div>
            </article>
          </>
        )
      )}

      {pendingMode !== null && (
        <ConfirmDialog
          title="Discard unsaved changes?"
          message={`Switch to the ${pendingMode ? "Advanced" : "Simple"} editor and discard your unsaved changes?`}
          confirmLabel="Discard & Switch"
          onConfirm={() => void performSwitch(pendingMode, true)}
          onClose={() => setPendingMode(null)}
        />
      )}

      {removeOpen && (
        <RemoveServerModal server={server} onClose={() => setRemoveOpen(false)} />
      )}

      {toast && <Toast message={toast} onDismiss={() => setToast(null)} />}
    </section>
  );
}
