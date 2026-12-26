import type {
  BackupKind,
  BackupPhase,
  GcPreset,
  ServerLoader,
  ServerStatus,
} from "../types/beeb";

const LOADER_LABELS: Record<ServerLoader, string> = {
  vanilla: "Vanilla",
  paper: "Paper",
  purpur: "Purpur",
  spigot: "Spigot",
  fabric: "Fabric",
  quilt: "Quilt",
  forge: "Forge",
  neoforge: "NeoForge",
  velocity: "Velocity",
  bungeecord: "BungeeCord",
  custom: "Custom",
};

const GC_LABELS: Record<GcPreset, string> = {
  aikar_g1gc: "Aikar G1GC",
  generational_zgc: "Generational ZGC",
  default_jvm: "Default JVM",
};

const GC_SHORT_LABELS: Record<GcPreset, string> = {
  aikar_g1gc: "G1GC",
  generational_zgc: "ZGC",
  default_jvm: "Default JVM",
};

export function loaderLabel(loader: ServerLoader): string {
  return LOADER_LABELS[loader];
}

export function gcPresetLabel(preset: GcPreset): string {
  return GC_LABELS[preset];
}

export function gcPresetShortLabel(preset: GcPreset): string {
  return GC_SHORT_LABELS[preset];
}

export function statusLabel(status: ServerStatus): string {
  switch (status) {
    case "stopped":
      return "Stopped";
    case "starting":
      return "Starting";
    case "online":
      return "Online";
    case "stopping":
      return "Stopping";
    case "crashed":
      return "Crashed";
  }
}

export function isActiveStatus(status: ServerStatus): boolean {
  return status === "starting" || status === "online" || status === "stopping";
}

export function modFolderLabel(loader: ServerLoader): "Mods" | "Plugins" | null {
  if (loader === "vanilla") {
    return null;
  }
  if (
    loader === "paper" ||
    loader === "purpur" ||
    loader === "spigot" ||
    loader === "velocity" ||
    loader === "bungeecord"
  ) {
    return "Plugins";
  }
  return "Mods";
}

export function statusHexClass(status: ServerStatus): string {
  switch (status) {
    case "online":
      return "text-secondary";
    case "starting":
    case "stopping":
      return "text-primary";
    case "crashed":
      return "text-error";
    case "stopped":
      return "text-outline";
  }
}

export function statusTextClass(status: ServerStatus): string {
  switch (status) {
    case "online":
      return "text-secondary";
    case "starting":
    case "stopping":
      return "text-primary";
    case "crashed":
      return "text-error";
    case "stopped":
      return "text-on-surface-variant";
  }
}

export function statusBadgeClass(status: ServerStatus): string {
  switch (status) {
    case "online":
      return "bg-secondary-container text-on-secondary-container";
    case "starting":
    case "stopping":
      return "bg-primary-container text-on-primary-container";
    case "crashed":
      return "bg-error-container text-on-error-container";
    case "stopped":
      return "bg-surface-container-high text-on-surface-variant";
  }
}

export function formatUptime(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds)) {
    return "--";
  }
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  return `${String(hours).padStart(2, "0")}h ${String(minutes).padStart(2, "0")}m ${String(secs).padStart(2, "0")}s`;
}

export function formatSessionDuration(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds)) {
    return "--";
  }
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  if (hours > 0) {
    return `${hours}h ${String(minutes).padStart(2, "0")}m`;
  }
  if (minutes > 0) {
    return `${minutes}m ${String(secs).padStart(2, "0")}s`;
  }
  return `${secs}s`;
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 B";
  }
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  if (unit === 0) {
    return `${Math.round(value)} B`;
  }
  return `${value >= 100 ? value.toFixed(0) : value.toFixed(1)} ${units[unit]}`;
}

export function formatGiB(bytes: number): string {
  return (bytes / 1024 ** 3).toFixed(1);
}

export function formatRelativeTime(iso: string): string {
  const timestamp = Date.parse(iso);
  if (Number.isNaN(timestamp)) {
    return "unknown time";
  }
  const diffSeconds = Math.max(0, Math.floor((Date.now() - timestamp) / 1000));
  if (diffSeconds < 60) {
    return "just now";
  }
  const minutes = Math.floor(diffSeconds / 60);
  if (minutes < 60) {
    return `${minutes} min${minutes === 1 ? "" : "s"} ago`;
  }
  const hours = Math.floor(minutes / 60);
  if (hours < 24) {
    return `${hours} hour${hours === 1 ? "" : "s"} ago`;
  }
  const days = Math.floor(hours / 24);
  return `${days} day${days === 1 ? "" : "s"} ago`;
}

export function formatDateTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return iso;
  }
  return new Intl.DateTimeFormat(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  }).format(date);
}

export function backupKindLabel(kind: BackupKind): string {
  switch (kind) {
    case "auto":
      return "Auto";
    case "manual":
      return "Manual";
    case "pre_restore":
      return "Pre-Restore";
  }
}

export function backupPhaseLabel(phase: BackupPhase): string {
  switch (phase) {
    case "preparing":
      return "Preparing…";
    case "saving":
      return "Saving world…";
    case "archiving":
      return "Archiving world…";
    case "stopping":
      return "Stopping server…";
    case "safety_copy":
      return "Creating safety copy…";
    case "extracting":
      return "Extracting backup…";
    case "restarting":
      return "Restarting server…";
    case "completed":
      return "Completed";
    case "failed":
      return "Failed";
  }
}
