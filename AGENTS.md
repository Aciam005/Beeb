# AGENTS.md

Instructions for AI coding agents working on **Beeb**.

## 1. Overview & Key Documents

**Beeb** is an open-source, cross-platform universal desktop Minecraft server manager. It acts as a single local pit stop to register, launch, configure, mod, back up, and monitor existing Minecraft servers without digging through folders.

- **Stack:** Tauri v2 (Rust backend) + React 19 + TypeScript + Vite + Tailwind CSS v4 + Zustand.
- **Current status:** Chapter 1 is complete — frontend/Tauri scaffolds and Apiary design tokens exist; backend services and UI screens arrive in Chapters 2–5.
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
  - Note: first `cargo check` compiles the full Tauri dependency tree and is slow. Crates for later chapters (`chrono`, `sysinfo`, `tar`, `zip`, …) are declared up front per `TODO.md`, so cargo's `unused_dependencies` manifest warnings are expected until Chapters 2–4 use them.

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
Current scaffold:
- `Cargo.toml`, `Cargo.lock`, `build.rs` — Package `beeb` (lib `beeb_lib`), `tauri-build`, and all Chapter 1 dependencies.
- `src/main.rs` — Thin binary calling `beeb_lib::run()` (no console window in release via `windows_subsystem = "windows"`).
- `src/lib.rs` — Tauri builder wiring; currently registers the dialog, opener, and clipboard-manager plugins.
- `tauri.conf.json` — Window `main` titled **Beeb** (`1280x840`, min `960x640`), identifier `com.beeb.manager`, dev URL `http://localhost:1420`, existing icons.
- `capabilities/default.json` — Window `main`; permissions `core:default`, `dialog:default`, `opener:default`, `clipboard-manager:default`. Add narrow `core:window:allow-*` permissions only when a frontend call actually needs them, and register the plugin in `lib.rs`. `src-tauri/gen/schemas/` is generated and gitignored.

Planned (Chapters 2–4):
- `models.rs` — Shared serializable structs/enums and unified `BeebError`.
- `commands.rs` — Tauri command handlers delegating to services.
- `tray.rs` — System tray icon, menu, and window close interceptor.
- `lib.rs` — App wiring (plugins, managed state, tray, auto-backup scheduler).
- `services/` — Focused modules: `registry.rs`, `java.rs`, `detector.rs`, `process.rs`, `telemetry.rs`, `rcon.rs`, `properties.rs`, `players.rs`, `mods.rs`, `backups.rs`.

### App Config Persistence
Store Beeb metadata in Tauri's `app_config_dir()` using **atomic writes** (`write temp file + rename`):
- `servers.json` — Registered server entries and per-server configuration.
- `settings.json` — App preferences (`theme`, `inspector_collapsed`, `minimize_to_tray`).

## 4. Core Product & Safety Invariants

Never violate these rules when implementing or refactoring:

1. **Zero-injection universal telemetry:** Never inject helper mods/plugins or silently alter server configs. Collect CPU/RAM/uptime via OS process stats (`sysinfo`), online players/status via console log parsing + native Minecraft Server List Ping (SLP), and use RCON **only** if explicitly enabled and configured by the user. When TPS/ping/coords are unavailable, emit `null` and render `--` honestly—never fabricate metrics.
2. **Universal launching:** Support `.jar`, Forge/NeoForge `@argsfile` (`win_args.txt`/`unix_args.txt`), and custom startup scripts (`.bat`/`.sh`). Prefer spawning `java` directly for Forge/NeoForge wrapper scripts to preserve PID telemetry and stdin/stdout. On Windows, pass `CREATE_NO_WINDOW` (`0x08000000`) when spawning servers.
3. **Safe server removal:** Default action is **Remove from Beeb** (unlink from `servers.json` only). Deleting files from disk requires an explicit, unchecked opt-in checkbox plus typing the server name in the confirmation modal. Refuse removal while a server is running, and guard against deleting filesystem roots or home directories.
4. **World-only `.tar.gz` backups & safe restore:** Archive only world folders (`level-name` + `_nether`/`_the_end` when present) under `<server_dir>/backups/`. For live servers, hot-backup with `save-off` → `save-all flush` → archive → **guaranteed `save-on` via drop guard**. Restores must stop a running server, create a `pre-restore` safety copy, validate archive paths against Zip-Slip (`..` / absolute paths), extract, and restart if it was running. Retention pruning must **never** delete `manual` snapshots.
5. **Safe process & tray lifecycle:** Always attempt graceful shutdown (`stop`, or `end` for Velocity/BungeeCord) with a timeout before force-killing the process tree. Closing the main window while any server is active minimizes to the system tray (with `"Graceful Stop All & Quit"`); exit immediately when all servers are stopped.
6. **Comment-preserving `server.properties`:** Editing from the Simple settings UI must preserve comments, blank lines, and unknown keys on disk.
7. **Local JAR Mods/Plugins scope (v1):** Auto-detect `mods/` and/or `plugins/`, parse real metadata inside JARs (`paper-plugin.yml`, `plugin.yml`, `fabric.mod.json`, `quilt.mod.json`, `neoforge.mods.toml`, `mods.toml`), toggle via `.jar` ↔ `.jar.disabled`. Do not add online Modrinth/CurseForge browsing in v1.
8. **Java detection & mismatch warnings:** Auto-detect installed JDK/JREs and allow per-server custom `java` path overrides; warn on likely MC/Java version mismatches (`>= 1.20.5` → 21, `1.18–1.20.4` → 17, `<= 1.16.5` → 8).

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
  - Backend: `cd src-tauri && cargo test` and `cargo clippy -- -D warnings`
- Report any unverified behavior (e.g., manual GUI checks) clearly rather than assuming it passed.
