# AGENTS.md

Instructions for AI coding agents working on **Beeb**.

## 1. Overview & Key Documents

**Beeb** is an open-source, cross-platform universal desktop Minecraft server manager. It acts as a single local pit stop to register, launch, configure, mod, back up, and monitor existing Minecraft servers without digging through folders.

- **Stack:** Tauri v2 (Rust backend) + React 19 + TypeScript + Vite + Tailwind CSS v4 + Zustand.
- **Current status:** Chapters 1–3 are complete — frontend/Tauri scaffolds, Apiary design tokens, shared Rust models, Java discovery, universal server detector, registry, process manager, live console, telemetry/SLP/RCON, and system tray lifecycle exist. Chapter 4 adds the remaining backend services, Tauri commands, and auto-backup wiring; UI screens arrive in Chapter 5.
- **`TODO.md`** — Canonical chaptered implementation plan and task tracker. Check off items (`- [x]`) as you complete and verify them.
- **`DESIGN.md`** — **Apiary** design system tokens (light/dark colors, typography, spacing, radii, motion).
- **Stitch UI references** — Live in `docs/stitch/`: `server_console_live_status/`, `creative_redstone_offline/`, `new_server_setup/`, `server_players_permissions/`, `server_mods_plugins/`, `server_backup_restore/`, `server_configuration_settings/`, plus raw image exports `mascot_729b8e9d_ad1526.png/` and `background_83df39c2_64da2a.png/`.
- **Artwork & icons** — App artwork in `src/assets/` (`mascot.png`, `hero-hive.png`); Tauri app/tray icons in `src-tauri/icons/` (generated from the mascot, `tray-icon.png` for the system tray).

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
  - Lint: `cargo clippy -- -D warnings`
  - Format: `cargo fmt --check`
  - Note: first `cargo check` compiles the full Tauri dependency tree and is slow. Crates for Chapter 4 (`tar`, `flate2`, `walkdir`) are declared up front per `TODO.md`, so cargo's `unused_dependencies` manifest warnings are expected until then.

## 3. Architecture & Directory Layout

All backend-frontend communication goes strictly through typed Tauri IPC (`invoke()` commands and `listen()` events). Do not access the filesystem or spawn processes from React directly.

### Frontend (`src/`)
Current scaffold:
- `src/main.tsx` — Entry point; imports bundled font/icon CSS and `apiary.css`, and currently renders a minimal placeholder until Chapter 5.
- `src/vite-env.d.ts` — Vite client types (for image/asset imports).
- `src/styles/apiary.css` — Apiary light/dark tokens, spacing, radii, typography roles, and motion variables mapped through Tailwind `@theme`.
- `vite.config.ts`, `tsconfig.json`, `index.html` — Vite React + Tailwind v4 setup on port `1420` (`strictPort`), ignoring `src-tauri/**`.

Planned (Chapter 5):
- `src/types/beeb.ts` — TypeScript mirrors of Rust models.
- `src/lib/tauri.ts` — Typed wrappers for Tauri commands and events (`server:console`, `server:status`, `server:telemetry`, `backup:progress`).
- `src/store/useBeebStore.ts` — Zustand store (servers, active view, runtime status/telemetry map, bounded console ring buffer, theme, inspector rail state).
- `src/components/` — Shared shell & modals (`AppShell`, `Sidebar`, `ServerHeader`, `InspectorRail`, `EmptyState`, `Modals`).
- `src/views/` — Screen components (`ConsoleView`, `NewServerView`, `PlayersView`, `ModsView`, `BackupsView`, `SettingsView`).

### Backend (`src-tauri/`)
Current (Chapters 1–3):
- `Cargo.toml`, `Cargo.lock`, `build.rs` — Package `beeb` (lib `beeb_lib`), `tauri-build`, and dependencies for all chapters.
- `src/main.rs` — Thin binary calling `beeb_lib::run()` (no console window in release via `windows_subsystem = "windows"`).
- `src/lib.rs` — Declares `pub mod models;`, `pub mod services;`, and `pub mod tray;`. Loads the registry from `app_config_dir()`, manages `Registry`, `ProcessManager`, and `tray::QuitState`, bridges internal `ServerEvent`s to Tauri events (`server:console`, `server:status`, `server:telemetry`), spawns the telemetry loop, sets up the tray, and handles window close / app exit guards. No Tauri commands or auto-backup scheduler are registered yet.
- `src/models.rs` — Serializable models: `ServerEntry`, `LaunchTarget` (`#[serde(tag = "type")]`: `jar`, `forge_args_file`, `custom_script`), `ServerLoader` (lowercase wire strings: `neoforge`, `bungeecord`, …), `GcPreset` (`aikar_g1gc`, `generational_zgc`, `default_jvm`), `BackupPolicy` (default enabled, 6 hours, keep 10), `ServerStatus`, `JavaInstallation`, `DetectedServerInfo` (includes `max_players` and `level_name`), `AppSettings` (default theme `system`, inspector expanded, minimize-to-tray on), and `BeebError` (`#[serde(tag = "kind")]`, including structured `EulaNotAccepted { server_id }`). Use `ServerEntry::new(...)` for defaults. Chapter 3 adds `ConsoleLevel`, `ConsoleLine`, `ServerConsoleEvent`, `ServerStatusEvent`, `TelemetrySnapshot`, `ServerStatus::is_active()`, and `ServerNotRunning` / `LaunchFailed` / `ProcessControlFailed` errors.
- `src/services/mod.rs` — Module exports plus shared path helpers: display normalization (strips Windows `\\?\`), canonical keys (lowercased on Windows), and descendant checks for protected delete targets.
- `src/services/java.rs` — `discover_java()` scans `PATH`, `JAVA_HOME`, and per-OS roots (Windows Program Files vendors, `.jdks`, Scoop; macOS JVM dir + Homebrew; Linux `/usr/lib/jvm` + SDKMAN), runs `java -version` without a console window, parses version/major/vendor, deduplicates by canonical path, and sorts newest major first. `recommended_java_major` / `java_mismatch_warning`: `>= 1.20.5` → 21, `1.18–1.20.4` → 17, `1.17.x` → 16, `<= 1.16.5` → 8; unknown/snapshot versions return `None` (no warning). `probe_java_at(path)` validates and probes an explicit Java override using the same parser.
- `src/services/detector.rs` — Read-only `detect_server(path)`: resolves the canonical root (JAR parent; Forge/NeoForge args file above `libraries`; script parent), detects loaders/versions from JAR metadata (Quilt before Fabric; Fabric `fabric.mod.json` and real launcher `install.properties`; Purpur before Paper via paperclip markers/`version.json`; Velocity, BungeeCord, Spigot, Vanilla), parses Forge/NeoForge args paths and NeoForge version mapping, unwraps Forge/NeoForge wrapper `.bat`/`.sh` scripts to `ForgeArgsFile` (leaving `user_jvm_args.txt` untouched for Chapter 3), and falls back to `CustomScript`. Reads `eula.txt`, `server.properties` (`server-port`, `max-players`, `level-name`, tolerant of comments, blank values, escapes, and unknown keys), `mods/`, and `plugins/`. Never writes server files and never surfaces secrets such as `rcon.password` or `management-server-secret`. Its read-only Java-properties reader is `pub(crate)` so telemetry/RCON can read ports and RCON settings without a second parser.
- `src/services/registry.rs` — `Registry::load(config_dir)` wraps `Arc<RwLock<...>>`. Persists a JSON array to `servers.json` and an object to `settings.json` via atomic writes (unique temp file in the same dir, `sync_all`, rename), committing in-memory changes only after the write succeeds. Provides list/get/add/update/reorder/settings. `add_server` assigns a UUID and rejects duplicate roots; reorder requires an exact permutation. `remove_server(id, delete_files, is_running)` refuses active servers, validates delete targets for `delete_files` (refuse filesystem roots, home or its ancestors, config dir or its ancestors) before unlinking, unlinks from `servers.json`, then deletes the directory. `config_dir` is injected; `lib.rs` passes Tauri's `app_config_dir()`. `record_started` / `record_stopped` update only the matching timestamp atomically.
- `src/services/process.rs` — `ProcessManager` keeps runtime state behind a `tokio::sync::Mutex` and publishes `ServerEvent::{Status, Console, Telemetry}` on an internal broadcast bus. `start_server` validates EULA (skipped for Velocity/BungeeCord), resolves Java (override via `probe_java_at`, otherwise `discover_java()` preferring the recommended major), builds the JVM/GC command (Aikar G1GC, Generational ZGC, Default JVM; `user_jvm_args.txt` leftovers filtered for managed memory/GC flags), and spawns with piped stdio, `current_dir`, and Windows `CREATE_NO_WINDOW`. A per-server collector batches lines (~50ms / 256 lines) into a 2,000-line ring buffer, parses console prefixes/levels, `Done (X.XXXs)!`, proxy `Listening on`, player join/leave, and `Can't keep up!`. Supports `send_command` (echoes `[CMD] >`), `stop_server` (30s timeout then tree-kill; `stop`/`end`), `kill_server` (Windows `taskkill /T /F`, Unix process group), `restart_server`, `graceful_stop_all`, `read_latest_log`, `console_tail`, `live_players` (names + join instants for Chapter 4), status/active-server accessors, and shutdown guards. Forge uses `@args_file` + `nogui`; custom scripts run as-is without Java/JVM flags.
- `src/services/telemetry.rs` — 2s loop fanning out over active servers. A `sysinfo` sampler does a no-metrics topology pass to discover child PIDs, then targeted CPU/RAM refresh for the server tree; CPU is normalized by logical cores and deferred to `None` until the second sample. Native SLP handshake/status against `127.0.0.1:<server-port>` (500ms timeout, capped response); log-tracked players/max-players fallback. RCON gated by `rcon_telemetry_enabled` + `enable-rcon=true` + non-empty `rcon.password`; TPS from `tps` preferred, vanilla `tick query` fallback; overload flag from `Can't keep up!` within 60s. No secrets logged.
- `src/services/rcon.rs` — Minimal Source RCON TCP client (500ms timeout, no `Debug` on config). Hardcoded read-only commands only: `tps` first, `tick query` last. Parses Paper/Spigot TPS and vanilla `Target tick rate` / `Average time per tick` (`min(target, 1000 / avg_ms)`, frozen → `0.0`).
- `src/tray.rs` — Builds the tray from the app icon, menu (`Show Beeb`, disabled running count/name rows, `Graceful Stop All & Quit`, `Quit`, enabled only when no server is active), refreshes on status events, and centralizes guarded quit (rejects new starts, gracefully stops all, exits only when nothing is active; failed stops cancel shutdown and show the window). Closing the window while any server is active always hides to tray; `AppSettings.minimize_to_tray` is currently not consulted.
- `tauri.conf.json` — Window `main` titled **Beeb** (`1280x840`, min `960x640`), identifier `com.beeb.manager`, dev URL `http://localhost:1420`, existing icons.
- `capabilities/default.json` — Window `main`; permissions `core:default`, `dialog:default`, `opener:default`, `clipboard-manager:default`. Add narrow `core:window:allow-*` permissions only when a frontend call actually needs them, and register the plugin in `lib.rs`. `src-tauri/gen/schemas/` is generated and gitignored.

Planned (Chapter 4):
- `commands.rs` — Tauri command handlers delegating to services, including registry, process, telemetry, settings, Java, and detector commands.
- `lib.rs` — Extend wiring with `invoke_handler`, auto-backup scheduler, and remaining managed state.
- `services/` — Remaining modules: `properties.rs`, `players.rs`, `mods.rs`, `backups.rs`.

### App Config Persistence
Persistence lives in `services/registry.rs`; it receives the config directory through `Registry::load` (wired to Tauri's `app_config_dir()` in `lib.rs`) and uses **atomic writes** (`write temp file + sync_all + rename`):
- `servers.json` — JSON array of `ServerEntry` in sidebar order; UUID `id` assigned by the registry.
- `settings.json` — `AppSettings` JSON object (`theme`, `inspector_collapsed`, `minimize_to_tray`).
- Missing files load as defaults; malformed JSON returns `BeebError::Json` without overwriting the file. A failed write leaves in-memory state unchanged and removes the temp file.

## 4. Core Product & Safety Invariants

Never violate these rules when implementing or refactoring:

1. **Zero-injection universal telemetry:** Never inject helper mods/plugins or silently alter server configs. Collect CPU/RAM/uptime via OS process stats (`sysinfo`), online players/status via console log parsing + native Minecraft Server List Ping (SLP), and use RCON **only** if explicitly enabled and configured by the user. TPS polling over RCON prefers `tps` and sends vanilla `tick query` only as a fallback; vanilla TPS is derived as `min(target tick rate, 1000 / average ms per tick)`. When TPS/ping/coords are unavailable, emit `null` and render `--` honestly—never fabricate metrics.
2. **Universal launching:** Support `.jar`, Forge/NeoForge `@argsfile` (`win_args.txt`/`unix_args.txt`), and custom startup scripts (`.bat`/`.sh`). Prefer spawning `java` directly for Forge/NeoForge wrapper scripts to preserve PID telemetry and stdin/stdout. On Windows, pass `CREATE_NO_WINDOW` (`0x08000000`) when spawning servers.
3. **Safe server removal:** Default action is **Remove from Beeb** (unlink from `servers.json` only). Deleting files from disk requires an explicit, unchecked opt-in checkbox plus typing the server name in the confirmation modal. Refuse removal while a server is running. For disk deletion, refuse filesystem roots, the user home directory, or any ancestor of the home or Beeb config directory; if the delete target is refused, leave the server registered so unlink-only remains available.
4. **World-only `.tar.gz` backups & safe restore:** Archive only world folders (`level-name` + `_nether`/`_the_end` when present) under `<server_dir>/backups/`. For live servers, hot-backup with `save-off` → `save-all flush` → archive → **guaranteed `save-on` via drop guard**. Restores must stop a running server, create a `pre-restore` safety copy, validate archive paths against Zip-Slip (`..` / absolute paths), extract, and restart if it was running. Retention pruning must **never** delete `manual` snapshots.
5. **Safe process & tray lifecycle:** Always attempt graceful shutdown (`stop`, or `end` for Velocity/BungeeCord) with a timeout before force-killing the process tree. Closing the main window while any server is active minimizes to the system tray (with `"Graceful Stop All & Quit"`); exit immediately when all servers are stopped.
6. **Comment-preserving `server.properties`:** Editing from the Simple settings UI must preserve comments, blank lines, and unknown keys on disk.
7. **Local JAR Mods/Plugins scope (v1):** Auto-detect `mods/` and/or `plugins/`, parse real metadata inside JARs (`paper-plugin.yml`, `plugin.yml`, `fabric.mod.json`, `quilt.mod.json`, `neoforge.mods.toml`, `mods.toml`), toggle via `.jar` ↔ `.jar.disabled`. Do not add online Modrinth/CurseForge browsing in v1.
8. **Java detection & mismatch warnings:** Auto-detect installed JDK/JREs and allow per-server custom `java` path overrides; warn on likely MC/Java version mismatches (`>= 1.20.5` → 21, `1.18–1.20.4` → 17, `1.17.x` → 16, `<= 1.16.5` → 8). Unknown or snapshot MC versions produce no warning.

## 5. UI & Design Rules (Apiary)

- Port layouts faithfully from the Stitch screens while keeping components clean and reusable.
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

- Keep changes scoped to the active chapter/task in `TODO.md` and check off completed items.
- Before finishing a task, run the relevant checks for touched areas:
  - Frontend: `bun run typecheck` and `bun run build`
  - Backend: `cd src-tauri && cargo test`, `cargo clippy --all-targets -- -D warnings`, and `cargo fmt --check`
- Service modules keep unit tests beside the implementation (mock JARs via `zip::ZipWriter`, temp dirs via the test-only `services::TempDir`). Process lifecycle tests use temp `.bat`/`.sh` fixture scripts; SLP/RCON tests use local mock TCP servers, so `cargo test` needs no real Java or Minecraft server. Detector must stay read-only and must never log or return secrets from `server.properties`; typed settings belong to Chapter 4's properties service, not the detector.
- Report any unverified behavior (e.g., manual GUI checks) clearly rather than assuming it passed.
