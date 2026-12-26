import * as api from "./tauri";
import type { JavaInstallation } from "../types/beeb";

let javaCache: Promise<JavaInstallation[]> | null = null;

export function loadJavaInstallations(): Promise<JavaInstallation[]> {
  javaCache ??= api.discoverJava().catch(() => {
    javaCache = null;
    return [];
  });
  return javaCache;
}

export function recommendedJavaMajor(mcVersion: string | null): number | null {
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

// Mirrors resolve_java() in src-tauri/src/services/process.rs: preferred major, otherwise newest.
export function chooseAutoJava(
  installations: JavaInstallation[],
  mcVersion: string | null,
): JavaInstallation | null {
  if (installations.length === 0) {
    return null;
  }
  const recommended = recommendedJavaMajor(mcVersion);
  return (
    (recommended !== null
      ? installations.find((installation) => installation.major === recommended)
      : undefined) ?? installations[0]
  );
}

export function javaMismatchWarning(
  mcVersion: string | null,
  javaMajor: number,
): string | null {
  const recommended = recommendedJavaMajor(mcVersion);
  if (recommended === null || recommended === javaMajor) {
    return null;
  }
  return `Minecraft ${mcVersion} recommends Java ${recommended}, but Java ${javaMajor} is selected.`;
}
