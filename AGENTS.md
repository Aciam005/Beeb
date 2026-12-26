# AGENTS.md

Instructions for AI coding agents working on **Beeb**.

## 1. Overview & Key Documents

**Beeb** is an open-source, cross-platform universal desktop Minecraft server manager. It acts as a single local pit stop to register, launch, configure, mod, back up, and monitor existing Minecraft servers without digging through folders.

- **Stack:** Tauri v2 (Rust backend) + React 19 + TypeScript + Vite + Tailwind CSS v4 + Zustand.
- **`README.md`** — Feature summary, supported loaders, build instructions, and screenshots.
- **`ROADMAP.md`** — Planned v2+ features (v1 is shipped).
- **`DESIGN.md`** — **Apiary** design system tokens (light/dark colors, typography, spacing, radii, motion).
- **Artwork & icons** — App artwork in `src/assets/` (`mascot.png`, `hero-hive.png`); Tauri app/tray icons in `src-tauri/icons/` (`tray-icon.png` for the system tray).

## 2. Toolchain & Common Commands

- **Frontend package manager:** `bun` (keep `package.json` compatible with standard `npm` scripts).
  - Install: `bun install`
  - Dev server: `bun run dev`
  - Typecheck: `bun run typecheck` (`tsc --noEmit`)
  - Production build: `bun run build`
  - Live desktop app: `bun run tauri dev`
- **Backend (`src-tauri/`):** Rust stable (`1.101.0+`).
  - Check: `cargo check`
  - Tests: `cargo test`
  - Lint: `cargo clippy --all-targets -- -D warnings`
  - Format: `cargo fmt --check`
  - Note: first `cargo check` compiles the full Tauri dependency tree and is slow.

## 3. Architecture & Directory Layout

All backend-frontend communication goes strictly through typed Tauri IPC (`invoke()` commands and `listen()` events). Do not access the filesystem or spawn processes from React directly.

### Frontend (`src/`)
- `src/main.tsx` — Entry point; imports bundled font/icon CSS and `apiary.css`, triggers idempotent store bootstrap, and renders `AppShell`.
- `src/vite-env.d.ts` — Vite client types (asset imports).
- `src/styles/apiary.css` — Apiary light/dark CSS custom properties, typography roles, spacing, radii, and motion variables mapped through Tailwind `@theme`.
- `src/types/beeb.ts` — TypeScript mirrors of serializable Rust models with exact serde wire casing (`LaunchTarget` tag, lowercase/snake_case enums, discriminated `BeebError`).
- `src/lib/tauri.ts` — Typed wrappers for the 35 registered Tauri commands, event subscriptions (`server:console`, `server:status`, `server:telemetry`, `backup:progress`), and `BeebError` formatting. Command args use camelCase on the invoke boundary.
- `src/lib/java.ts` — Java discovery cache (`loadJavaInstallations`), `recommendedJavaMajor`, `chooseAutoJava`, and `javaMismatchWarning`. Keep rules in sync with `src-tauri/src/services/java.rs`.
- `src/lib/format.ts` — Loader/GC/status labels, `modFolderLabel` (hidden for Vanilla), Tailwind status classes, and byte/uptime/session/relative-time/backup-phase formatters.
- `src/store/useBeebStore.ts` — Zustand store for servers, active server/view, status/telemetry maps, 2,000-line bounded console buffer per server, theme (`.dark` class), inspector collapse, transient `modsDirty` flags, and `minimize_to_tray` preservation on save. Registers event listeners before initial fetches so in-flight events win; clears console on `starting` and clears `modsDirty` on start/stop/crash.
- `src/components/` — `AppShell` (3-column layout and view routing), `Sidebar` (mascot, `+ New Server`, folder accordion, status hexagons, theme toggle), `ServerHeader` (badges, Java/GC subtitle, power controls, `EulaModal`, `Force Kill`), `InspectorRail` (collapsible live status with honest `--` fallbacks, copy IP, open folder, quick snapshot), `EmptyState`, `Modals` (`EulaModal`, `RemoveServerModal`, `RestoreBackupModal`), `Hexagon` (inline SVG), and `ui.tsx` (shared button/input/tab classes, `ConfirmDialog`, `Toast`). Reuse `ui.tsx` for new view controls.

### Views (`src/views/`)
- `ConsoleView.tsx` — Streams the live store buffer (hydrates once from `getConsoleTail` if empty) or tails `latest.log` when stopped/crashed; scroll-lock + `Jump to latest`, view-only Clear, Up/Down history with draft restore, command input enabled only when `online`.
- `NewServerView.tsx` — Dedicated 3-column registration workspace with debounced read-only `detectServer` (stale-response guard), Browse dialog, preview validation/Java warnings, and `addServerLocal`. Registration only; no download/create wizard.
- `PlayersView.tsx` — Online/Whitelist/Operators/Banned tabs, search, inline whitelist-add, hex initials avatars, live session clock (`--` for SLP-only), serialized actions disabled during starting/stopping, confirmed Ban/whitelist-remove.
- `ModsView.tsx` — Auto-resolved `mods/` or `plugins/` (switcher when both exist), multi-file `.jar` picker and native drag-and-drop overlay, filters/search, toggle/delete with confirmation, `openPath` Open Folder, and store-backed restart banner.
- `BackupsView.tsx` — Auto-backup policy editor (`updateBackupPolicy`), storage/latest cards (no fabricated verification), archive table, create/delete actions, live `backup:progress` listener, and `RestoreBackupModal`.
- `SettingsView.tsx` — Separate Simple and raw `server.properties` baselines with dirty tracking, Reset, and mode-switch discard confirmation; preserves hidden `level_name`/`enable_rcon`/`rcon_port`. Supports Auto/discovered/custom (`probeJava`) Java selection, blocks ZGC on known Java < 21, merges edited entry fields into a freshly re-read `ServerEntry` via `updateServer`, disables JVM controls for custom scripts, and opens `RemoveServerModal` from Danger Zone.

### Backend (`src-tauri/`)
- `Cargo.toml`, `Cargo.lock`, `build.rs` — Package `beeb` (lib `beeb_lib`) and `tauri-build`.
- `src/main.rs` — Thin entry point calling `beeb_lib::run()` (`windows_subsystem = "windows"` in release).
- `src/lib.rs` — Loads registry from `app_config_dir()`, manages `Registry`, `ProcessManager`, `OperationGate`, `BackupService`, and `tray::QuitState`, registers `invoke_handler`, bridges events (`server:console`, `server:status`, `server:telemetry`, `backup:progress`), spawns telemetry and backup scheduler, sets up the tray, and guards close/exit while work is active.
- `src/models.rs` — Shared serializable models (`ServerEntry`, `LaunchTarget`, `ServerLoader`, `GcPreset`, `BackupPolicy`, `ServerStatus`, `JavaInstallation`, `DetectedServerInfo`, `AppSettings`, `BeebError`, console/telemetry/properties/players/mods/backup types). Use `ServerEntry::new(...)` for defaults.
- `src/commands.rs` — Typed Tauri commands across registry/settings, Java/detector, process/console, properties, players, mods/plugins, and backups. Lifecycle, remove, backup, and restore share `OperationGate`; `kill_server` bypasses a busy gate only while `Stopping` so Force Kill can interrupt a graceful stop.
- `src/tray.rs` — System tray (`Show Beeb`, active server rows, `Graceful Stop All & Quit`, `Quit`) and guarded quit (closes gate, stops active servers, waits via `wait_for_idle`, cancels and reopens gate on failure). Closing the window while any server or backup op is active hides to tray; `AppSettings.minimize_to_tray` is currently not consulted.
- `src/services/mod.rs` — Module exports, display/canonical path normalization, descendant checks for protected delete targets, and atomic byte/JSON write helpers.
- `src/services/java.rs` — `discover_java()`, `recommended_java_major()`, `java_mismatch_warning()`, and `probe_java_at()` (runs `java -version` without a console window, deduplicates by canonical path, sorts newest major first).
- `src/services/detector.rs` — Read-only `detect_server(path)` for JARs, Forge/NeoForge `@argsfile`, wrapper scripts, and custom scripts; reads `eula.txt`, `server.properties` (via `services::properties`), `mods/`, and `plugins/`. Never writes files or surfaces secrets.
- `src/services/registry.rs` — `Arc<RwLock<...>>` registry persisting `servers.json` and `settings.json` atomically; handles duplicate-root rejection, exact-permutation reorder, `record_started`/`record_stopped`, and safe `remove_server`.
- `src/services/process.rs` — `ProcessManager` with EULA check (skipped for Velocity/BungeeCord), JVM/GC launch planning (`CREATE_NO_WINDOW` on Windows), 2,000-line batched ring buffer, log parsing (`Done`, `Listening on`, join/leave, `Can't keep up!`), `send_command`, graceful stop (`stop`/`end`, 30s timeout then tree-kill), `kill_server`, `restart_server`, `graceful_stop_all`, `read_latest_log`, and `live_players`.
- `src/services/telemetry.rs` — 2s polling loop: two-pass `sysinfo` CPU/RAM tree sampling (CPU normalized and deferred until 2nd sample), native SLP against `127.0.0.1:<port>` (500ms timeout), opt-in RCON TPS, and 60s overload flag.
- `src/services/rcon.rs` — Minimal Source RCON TCP client (500ms timeout, no `Debug` on config); hardcoded read-only `tps` (preferred) and `tick query` (fallback).
- `src/services/ops.rs` — Per-server `OperationGate` slot with active-count tracking, close/reopen for quit, and `wait_for_idle`.
- `src/services/properties.rs` — Comment/newline/unknown-key-preserving `server.properties` parser/writer, validated `SimpleServerProperties`, and strict UTF-8 raw get/save (raw intentionally includes `rcon.password`).
- `src/services/players.rs` — Reads/writes `whitelist.json`, `ops.json`, `banned-players.json`, and `usercache.json`; merges live + SLP players; online actions via stdin, offline actions via atomic JSON edits (offline `kick` rejected).
- `src/services/mods.rs` — Resolves `mods/` vs `plugins/`, parses bounded JAR metadata (`paper-plugin.yml`, `plugin.yml`, `quilt.mod.json`, `fabric.mod.json`, `neoforge.mods.toml`, `mods.toml`), and handles toggle, collision-safe install, and validated delete.
- `src/services/backups.rs` — World-only `.tar.gz` archives + JSON sidecars under `<root>/backups/`; hot-backup with `save-off` → `save-all flush` → guaranteed `save-on` drop guard; safe preflighted restore with pre-restore copy, staging, rollback, and conditional restart; 60s auto-backup scheduler pruning only excess `auto` snapshots.
- `tauri.conf.json` — Main window **Beeb** (`1280x840`, min `960x640`), identifier `com.beeb.manager`, dev URL `http://localhost:1420`.
- `capabilities/default.json` — Narrow permissions for `main` (`core:default`, `dialog:default`, `opener:default`, `opener:allow-open-path`, `clipboard-manager:default`, `clipboard-manager:allow-write-text`). Add permissions only when needed; `src-tauri/gen/schemas/` is generated and gitignored.

### App Config Persistence
Persistence lives in `services/registry.rs` (`Registry::load(app_config_dir())`) and uses **atomic writes** (`write temp file + sync_all + rename`):
- `servers.json` — JSON array of `ServerEntry` in sidebar order; UUID `id` assigned by the registry.
- `settings.json` — `AppSettings` JSON object (`theme`, `inspector_collapsed`, `minimize_to_tray`).
- Missing files load as defaults; malformed JSON returns `BeebError::Json` without overwriting the file. Failed writes leave in-memory state unchanged and remove the temp file.

## 4. Core Product & Safety Invariants

Never violate these rules when implementing or refactoring:

1. **Zero-injection universal telemetry:** Never inject helper mods/plugins or silently alter server configs. Collect CPU/RAM/uptime via OS process stats (`sysinfo`), online players/status via console log parsing + native Minecraft Server List Ping (SLP), and use RCON **only** if explicitly enabled and configured by the user. TPS polling over RCON prefers `tps` and sends vanilla `tick query` only as a fallback; vanilla TPS is derived as `min(target tick rate, 1000 / average ms per tick)`. When TPS/ping/coords are unavailable, emit `null` and render `--` honestly—never fabricate metrics.
2. **Universal launching:** Support `.jar`, Forge/NeoForge `@argsfile` (`win_args.txt`/`unix_args.txt`), and custom startup scripts (`.bat`/`.sh`). Prefer spawning `java` directly for Forge/NeoForge wrapper scripts to preserve PID telemetry and stdin/stdout. On Windows, pass `CREATE_NO_WINDOW` (`0x08000000`) when spawning servers.
3. **Safe server removal:** Default action is **Remove from Beeb** (unlink from `servers.json` only). Deleting files from disk requires an explicit, unchecked opt-in checkbox plus typing the server name in the confirmation modal. Refuse removal while a server is running. For disk deletion, refuse filesystem roots, the user home directory, or any ancestor of the home or Beeb config directory; if the delete target is refused, leave the server registered so unlink-only remains available.
4. **World-only `.tar.gz` backups & safe restore:** Archive only world folders (`level-name` + `_nether`/`_the_end` when present; vanilla dimensions live inside `level-name`) under `<server_dir>/backups/`, with JSON sidecars for kind/time/level metadata. For live servers, hot-backup with `save-off` → `save-all flush` → archive → **guaranteed `save-on` via drop guard**. Restores must preflight the archive (reject `..`, absolute/drive paths, symlinks/hardlinks and special files), stop a running server, create a `pre-restore` safety copy, extract to staging with level-name remapping, swap with rollback, and restart only if it was running. Retention pruning must **never** delete `manual` or `pre-restore` snapshots.
5. **Safe process & tray lifecycle:** Always attempt graceful shutdown (`stop`, or `end` for Velocity/BungeeCord) with a timeout before force-killing the process tree. Every server has at most one lifecycle/backup/restore operation via `OperationGate`; conflicting UI commands return `ServerBusy`. Closing the main window while any server or backup/restore operation is active minimizes to the system tray (with `"Graceful Stop All & Quit"`); quit closes the gate, stops active servers, waits for in-flight operations on stopped servers, and exits only when nothing is active. Exit immediately when all servers are stopped and no operation is running.
6. **Comment-preserving `server.properties`:** Editing from the Simple settings UI must preserve comments, blank lines, and unknown keys on disk.
7. **Local JAR Mods/Plugins scope:** Auto-detect `mods/` and/or `plugins/`, parse real metadata inside JARs (`paper-plugin.yml`, `plugin.yml`, `fabric.mod.json`, `quilt.mod.json`, `neoforge.mods.toml`, `mods.toml`), toggle via `.jar` ↔ `.jar.disabled`. Online Modrinth/CurseForge browsing is planned on `ROADMAP.md`, not part of v1.
8. **Java detection & mismatch warnings:** Auto-detect installed JDK/JREs and allow per-server custom `java` path overrides; warn on likely MC/Java version mismatches (`>= 1.20.5` → 21, `1.18–1.20.4` → 17, `1.17.x` → 16, `<= 1.16.5` → 8). Unknown or snapshot MC versions produce no warning.

## 5. UI & Design Rules (Apiary)

- Follow `DESIGN.md` and reuse shared primitives in `src/components/ui.tsx`, `src/components/Hexagon.tsx`, and `src/components/Modals.tsx`.
- Use **semantic CSS custom properties** (`:root` and `.dark`) from `DESIGN.md` so Light, Dark, and System themes work everywhere. Avoid hardcoded hex colors in component classes.
- Bundle fonts (`@fontsource/space-grotesk`, `@fontsource/lato`, `@fontsource/space-mono`) and `material-symbols` offline—**no runtime CDN links**.
  - Font weight CSS imports live in `src/main.tsx` (Space Grotesk 600/700; Lato 400/600/700; Space Mono 400). Add imports there if a new weight is needed.
  - Icons come from `material-symbols/outlined.css`; use `<span className="material-symbols-outlined">name</span>`.
- Dark mode is **class-based**: `apiary.css` defines `@custom-variant dark (&:where(.dark, .dark *))` and overrides tokens under `.dark`. Toggle `.dark` on `<html>`; never rely on OS media queries for theme switching.
- Typography role utilities (`text-display-lg` … `text-mono-sm`) only set size, line-height, weight, and tracking; pair them with `font-display` (Space Grotesk), `font-body` (Lato), or `font-mono` (Space Mono). Bare `rounded` is `10px`; `rounded-sm/md/lg/xl` are `6/12/16/20px`.
- Motion: Tailwind v4 has no duration theme namespace—use the plain vars `--motion-state` (`100ms`), `--motion-enter` (`200ms`), `--motion-exit` (`140ms`) with easing utilities `ease-state`, `ease-enter`, and `ease-exit`.
- Standardize all user-facing branding to **Beeb** (`Apiary` is the design system name only).
- Use `tabular-nums` for metrics, player counts, and 24-hour timestamps (`[HH:MM:SS]`), and verb-first button labels (`Start Server`, `Stop Server`, `Copy IP`, `Send Command`).

## 6. Workflow & Verification Checklist

- Keep changes focused and scoped to the task; update `ROADMAP.md` or `AGENTS.md` if a change ships a roadmap item or alters architecture/invariants.
- Before finishing a task, run the relevant checks for touched areas:
  - Frontend: `bun run typecheck` and `bun run build`
  - Backend: `cd src-tauri && cargo test`, `cargo clippy --all-targets -- -D warnings`, and `cargo fmt --check`
- Service modules keep unit tests beside the implementation (mock JARs via `zip::ZipWriter`, temp dirs via the test-only `services::TempDir`). Process and backup lifecycle tests use temp fixture scripts (`.bat` on Windows, `.sh` on Unix); SLP/RCON tests use local mock TCP servers, so `cargo test` needs no real Java or Minecraft server. Detector must stay read-only and must never log or return secrets from `server.properties`; typed settings and raw editing belong to `services/properties.rs`, not the detector. Raw properties mode intentionally returns the whole file, including `rcon.password`—never log it.
- Report any unverified behavior (e.g., manual GUI checks) clearly rather than assuming it passed.
