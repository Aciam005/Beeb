# Beeb — Implementation TODO

An open-source, cross-platform universal Minecraft server manager built with **Tauri v2**, **Rust**, and **React 19 + TypeScript + Vite + Tailwind CSS v4** — porting all 7 Stitch **Apiary** UI screens into a single local pit stop for starting, stopping, configuring, modding, backing up, and monitoring any Minecraft server.

---

## Locked-In Stack & Product Decisions

| Area | Decision |
| --- | --- |
| **Desktop Stack** | Tauri v2 (Rust backend + native WebView) |
| **Frontend** | React 19 + TypeScript + Vite + Tailwind CSS v4 + Zustand |
| **Package Manager** | `bun` (`bun.lock`, standard `package.json` compatible with `npm`) |
| **Fonts & Icons** | Offline bundled Space Grotesk, Lato, Space Mono (`@fontsource/*`) + Material Symbols Outlined |
| **Universal Launching** | Existing servers via `.jar`, Forge/NeoForge `@argsfile` (`win_args.txt` / `unix_args.txt`), or custom startup scripts (`.bat` / `.sh`), with auto-detection of loader & MC version |
| **Java Runtimes** | Auto-detect installed JDK/JREs + per-server custom `java` override + MC/Java version mismatch warnings |
| **Telemetry & Players** | Zero-injection universal first: OS CPU/RAM/uptime (`sysinfo`), console log parsing + native Minecraft Server List Ping (SLP), optional RCON when enabled by user, clean `--` fallbacks when TPS/ping/coords are unavailable |
| **Mods & Plugins (v1)** | Local JAR management only: auto-detect `mods/` and/or `plugins/`, parse real metadata from inside JARs, drag-and-drop or picker install, enable/disable (`.jar` ↔ `.jar.disabled`), delete |
| **Backups & Restore** | **World folders only** (`level-name` + `_nether`/`_the_end` when present) in `<server_dir>/backups/` as `.tar.gz`; hot-backup (`save-off` → `save-all flush` → archive → `save-on`); auto-backup scheduler + retention pruning; safe restore (stop → safety copy → extract → restart) |
| **Server Removal Safety** | Safe **Remove from Beeb** (unlink only) by default; opt-in unchecked checkbox + server-name confirmation inside the modal to also delete files from disk |
| **App Lifecycle** | Minimize to **system tray** while any server is running (active server list + "Graceful Stop All & Quit"); exit immediately when all servers are stopped |
| **Theme & Branding** | Standardized **Beeb** branding everywhere; **Light / Dark / System** theme toggle using `DESIGN.md` tokens; mascot artwork in sidebar header & hero artwork in empty state |
| **Stitch Reference Files** | Moved into `docs/stitch/`; artwork copied into `src/assets/` |

---

## Chapter 0: Prerequisites & Environment

- [x] Update Rust toolchain via `rustup update stable` (`rustc 1.101.0`, `cargo 1.101.0` verified)
- [x] Verify `bun` is installed (`1.4.0`)
- [x] Verify Microsoft Edge WebView2 runtime is present (`159.0.4402.78`)
- [x] Verify Java is available on `PATH`
- [x] Verify MSVC C++ Build Tools linker (`link.exe`) is available on `PATH` / Developer PowerShell when running first `cargo` build
- [x] Note: `rustup` self-update printed a benign symlink warning on `cargo-miri.exe` (does not affect `rustc`/`cargo` `1.101.0`)

---

## Chapter 1: Repo Reorganization, Tauri v2 Scaffold & Apiary Design System

### Repo Cleanup & Assets
- [x] Move the 7 Stitch screen folders into `docs/stitch/`:
  - [x] `creative_redstone_offline/` → `docs/stitch/creative_redstone_offline/`
  - [x] `new_server_setup/` → `docs/stitch/new_server_setup/`
  - [x] `server_backup_restore/` → `docs/stitch/server_backup_restore/`
  - [x] `server_configuration_settings/` → `docs/stitch/server_configuration_settings/`
  - [x] `server_console_live_status/` → `docs/stitch/server_console_live_status/`
  - [x] `server_mods_plugins/` → `docs/stitch/server_mods_plugins/`
  - [x] `server_players_permissions/` → `docs/stitch/server_players_permissions/`
- [x] Move the 2 raw image export folders into `docs/stitch/`:
  - [x] `mascot_729b8e9d_ad1526.png/` → `docs/stitch/mascot_729b8e9d_ad1526.png/`
  - [x] `background_83df39c2_64da2a.png/` → `docs/stitch/background_83df39c2_64da2a.png/`
- [x] Copy mascot artwork to `src/assets/mascot.png` (and generate Tauri app/tray icons from it)
- [x] Copy honeycomb-box bee illustration to `src/assets/hero-hive.png` (used in zero-servers empty state)
- [x] Update `.gitignore` to include `node_modules/`, `dist/`, `src-tauri/target/`, and `*.local`

### Frontend Scaffold (Vite + React 19 + TS + Tailwind v4)
- [x] Create `package.json` using `bun` with scripts: `dev`, `build`, `preview`, `typecheck` (`tsc --noEmit`), `tauri`
- [x] Install frontend dependencies:
  - [x] `react`, `react-dom`, `zustand`
  - [x] `@tauri-apps/api`, `@tauri-apps/plugin-dialog`, `@tauri-apps/plugin-opener`, `@tauri-apps/plugin-clipboard-manager`
  - [x] Offline fonts & icons: `@fontsource/space-grotesk`, `@fontsource/lato`, `@fontsource/space-mono`, `material-symbols`
- [x] Install dev dependencies: `vite`, `@vitejs/plugin-react`, `typescript`, `@types/react`, `@types/react-dom`, `tailwindcss`, `@tailwindcss/vite` (plus `@tauri-apps/cli` for the `tauri` script)
- [x] Create `vite.config.ts`, `tsconfig.json`, and `index.html` (title: `Beeb`)
- [x] Add minimal entry point (`src/main.tsx`, `src/vite-env.d.ts`) importing bundled fonts/icons and `apiary.css` as a build-verification placeholder

### Apiary Design System
- [x] Create `src/styles/apiary.css` with all `DESIGN.md` tokens mapped to CSS custom properties:
  - [x] Full `:root` light palette (`primary`, `secondary`, `tertiary`, `error`, `surface` containers, `outline`/`outline-variant`, `honey-gold`, `comb-tint`)
  - [x] Full `.dark` dark palette from `DESIGN.md`
  - [x] Tailwind `@theme` mappings for colors, spacing (`gutter-xs`..`section`, `page-margin`), radii (`sm`..`xl`), typography roles (`display-lg`..`mono-sm`), and motion timings (`100ms` / `200ms` / `140ms`; durations as `--motion-*` vars, easings in `@theme`)

### Tauri v2 Scaffold (`src-tauri/`)
- [x] Create `src-tauri/Cargo.toml` with dependencies:
  - [x] `tauri = { version = "2", features = ["tray-icon"] }`
  - [x] `tauri-plugin-dialog`, `tauri-plugin-opener`, `tauri-plugin-clipboard-manager`
  - [x] `tokio = { version = "1", features = ["full"] }`
  - [x] `serde`, `serde_json`, `uuid`, `chrono`, `thiserror`, `regex`
  - [x] `sysinfo`, `zip`, `flate2`, `tar`, `walkdir`, `dirs`
- [x] Create `src-tauri/tauri.conf.json` (title `Beeb`, identifier `com.beeb.manager`, default `1280x840`, min `960x640`)
- [x] Create `src-tauri/capabilities/default.json` with required permissions for dialog, opener, clipboard, events, and window management
- [x] Add minimal Tauri entry files required to compile the scaffold (`build.rs`, `src/lib.rs`, `src/main.rs`, `tauri-build` build-dependency)

---

## Chapter 2: Rust Backend — Data Models, Registry, Universal Detector & Java Discovery

### Shared Data Models (`src-tauri/src/models.rs`)
- [x] Define serializable `ServerEntry` (`id`, `name`, `root_dir`, `launch_target`, `loader`, `mc_version`, `java_path_override`, `memory_gb`, `gc_preset`, `custom_jvm_flags`, `backup_policy`, `rcon_telemetry_enabled`, `last_started_at`, `last_stopped_at`)
- [x] Define `LaunchTarget` enum: `Jar { jar_path }`, `ForgeArgsFile { args_file }`, `CustomScript { script_path }`
- [x] Define `ServerLoader` enum: `Vanilla`, `Paper`, `Purpur`, `Spigot`, `Fabric`, `Quilt`, `Forge`, `NeoForge`, `Velocity`, `BungeeCord`, `Custom`
- [x] Define `GcPreset` enum: `AikarG1GC`, `GenerationalZGC`, `DefaultJvm`
- [x] Define `BackupPolicy` (`enabled`, `interval_hours`, `retention_count`)
- [x] Define `ServerStatus` enum: `Stopped`, `Starting`, `Online`, `Stopping`, `Crashed`
- [x] Define `JavaInstallation` (`path`, `version`, `major`, `vendor`, `source`)
- [x] Define `DetectedServerInfo` (`root_dir`, `launch_target`, `loader`, `mc_version`, `has_mods_dir`, `has_plugins_dir`, `eula_accepted`, `server_port`, `max_players`, `level_name`, `suggested_name`)
- [x] Define `AppSettings` (`theme`: `light | dark | system`, `inspector_collapsed`, `minimize_to_tray`)
- [x] Define unified serializable `BeebError` enum (using `thiserror`) including structured `EulaNotAccepted`

### Java Discovery (`src-tauri/src/services/java.rs`)
- [x] Scan `PATH` and `JAVA_HOME` for `java` / `java.exe`
- [x] Scan standard OS install roots:
  - [x] Windows: `Program Files\Java`, `Eclipse Adoptium`, `Microsoft`, `Zulu`, `BellSoft`, `Amazon Corretto`, `%USERPROFILE%\.jdks`, Scoop
  - [x] macOS: `/Library/Java/JavaVirtualMachines`, Homebrew
  - [x] Linux: `/usr/lib/jvm`, SDKMAN
- [x] Execute `<java> -version` (reading stderr) to parse exact version string, major version, and vendor; deduplicate by canonical path
- [x] Implement `recommended_java_major(mc_version)` (`>= 1.20.5` → Java 21, `1.18–1.20.4` → Java 17, `1.17.x` → Java 16, `<= 1.16.5` → Java 8) and mismatch warning helper

### Universal Server Detector (`src-tauri/src/services/detector.rs`)
- [x] Validate selected file exists and resolve `root_dir`
- [x] For `.jar`: inspect ZIP entries (`META-INF/MANIFEST.MF`, `version.json`, `paperclip.json`, `fabric.mod.json`, `quilt.mod.json`, Velocity/Bungee markers) to detect loader & Minecraft version
- [x] For `win_args.txt` / `unix_args.txt`: detect Forge/NeoForge `ForgeArgsFile` target & version
- [x] For `run.bat` / `run.sh`: detect if it wraps a Forge/NeoForge `@libraries/net/(minecraftforge|neoforged)/.../win_args.txt|unix_args.txt` and extract direct `ForgeArgsFile` launch (preserving `user_jvm_args.txt`); otherwise fall back to `CustomScript`
- [x] Inspect `eula.txt`, `server.properties` (`server-port`, `max-players`, `level-name`), `mods/`, and `plugins/` to populate `DetectedServerInfo`

### Registry Store (`src-tauri/src/services/registry.rs`)
- [x] Thread-safe `Arc<RwLock<...>>` with injected config dir (wired to Tauri `app_config_dir()` in Chapter 4)
- [x] Implement atomic write (`write temp + rename`) for `servers.json` and `settings.json`
- [x] Implement CRUD commands: list, add, update, reorder/get, load/save `settings.json`
- [x] Implement `remove_server(id, delete_files: bool, is_running)`:
  - [x] Refuse if server is currently running
  - [x] Always unlink from `servers.json`
  - [x] Only if `delete_files == true`, verify `root_dir` is not a filesystem root or user home directory before deleting

---

## Chapter 3: Rust Backend — Process Manager, Live Console, Telemetry & System Tray

### Process Lifecycle & Live Console (`src-tauri/src/services/process.rs`)
- [x] Build `ProcessManager` holding `HashMap<String, RunningServer>` behind `tokio::sync::Mutex`
- [x] `start_server(server_id)`:
  - [x] Check `eula.txt` for `eula=true` (return structured `EulaNotAccepted` error if missing/false)
  - [x] Provide `accept_eula(server_id)` helper that writes/updates `eula.txt`
  - [x] Build launch command from `LaunchTarget`, resolved Java binary, `memory_gb`, `gc_preset` (Aikar's G1GC, Generational ZGC, Default JVM), and `custom_jvm_flags`; append `nogui` for JAR/Forge launches
  - [x] Spawn via `tokio::process::Command` with `current_dir(root_dir)`, piped `stdin`/`stdout`/`stderr`, and `CREATE_NO_WINDOW` (`0x08000000`) on Windows
  - [x] Maintain bounded 2,000-line per-server console ring buffer in memory
  - [x] Batch `stdout`/`stderr` line emissions every ~50ms via Tauri event `server:console`
  - [x] Parse log level (`INFO`/`WARN`/`ERROR`), timestamp, `"Done (X.XXXs)!"` (`Starting` → `Online`), player join/leave events, and `"Can't keep up!"` overload warnings
  - [x] Monitor child exit: transition to `Stopped` (clean exit) or `Crashed` (unexpected non-zero exit), emit `server:status`, update `last_stopped_at`
- [x] `send_command(server_id, command)`: write `<command>\n` to stdin, flush, and echo `[CMD] > <command>` to console stream
- [x] `stop_server(server_id)`: transition to `Stopping`, send `stop\n` (or `end\n` for Velocity/BungeeCord), await clean exit up to 30s
- [x] `kill_server(server_id)`: force-terminate the server process and its entire child process tree
- [x] `restart_server(server_id)`: await graceful stop then invoke `start_server`
- [x] `read_latest_log(server_id, max_lines)`: return tail of `<root_dir>/logs/latest.log` for offline console display
- [x] `graceful_stop_all()`: stop all active servers cleanly (used by tray `"Graceful Stop All & Quit"`)

### Live Telemetry & Optional RCON (`src-tauri/src/services/telemetry.rs`, `src-tauri/src/services/rcon.rs`)
- [x] Background polling loop (every 2s per running server)
- [x] OS metrics via `sysinfo::System` refreshing only tracked server PIDs (+ child PIDs) for resident RAM (`bytes`), normalized CPU %, and host logical core count
- [x] Native Rust TCP Minecraft Server List Ping (SLP) Handshake (`0x00`) + Status Request (`0x00`) against `127.0.0.1:<port>` (500ms timeout) for online/max player count and sample player list
- [x] Minimal Source RCON TCP client (`rcon.rs`), enabled **only** when `enable-rcon=true`, `rcon.password` is set, and user opted in via `rcon_telemetry_enabled`; non-intrusive TPS polling only (`tps` preferred, vanilla `tick query` as fallback)
- [x] Emit `server:telemetry` with `tps: null` fallback when unavailable (UI renders `--` + overload indicator if `Can't keep up!` occurred within last 60s)

### System Tray & Window Close Lifecycle (`src-tauri/src/tray.rs`)
- [x] Register Tauri v2 `TrayIconBuilder` using the Beeb mascot icon
- [x] Dynamic tray menu: `Show Beeb`, active running server count/list, `Graceful Stop All & Quit`, `Quit`
- [x] Intercept `WindowEvent::CloseRequested`:
  - [x] If any server is `Starting` / `Online` / `Stopping`: prevent close and hide main window to tray
  - [x] If all servers are `Stopped` / `Crashed`: allow immediate clean exit

---

## Chapter 4: Rust Backend — Settings, Players, Mods/Plugins & World Backups

### Server Properties (`src-tauri/src/services/properties.rs`)
- [x] Comment-preserving `server.properties` parser and serializer (ordered lines: comments, blanks, `key=value`)
- [x] Typed `SimpleServerProperties` getter/setter (MOTD, port, max-players, gamemode, difficulty, view-distance, level-seed, white-list, online-mode, pvp, enable-command-block, level-name, enable-rcon, rcon.port)
- [x] Raw UTF-8 `get_raw_properties` / `save_raw_properties` endpoints for `<> Advanced` mode

### Players & Permissions (`src-tauri/src/services/players.rs`)
- [x] Parse `whitelist.json`, `ops.json`, `banned-players.json`, and `usercache.json`
- [x] Merge with live online players tracked from `ProcessManager` + SLP (with session duration and OP badge)
- [x] Online actions via live `stdin` commands: `op`, `deop`, `kick`, `ban`, `pardon`, `whitelist add`, `whitelist remove` (followed by list refresh)
- [x] Offline actions via direct JSON edits (resolving UUID from `usercache.json` with clear feedback if player has never joined)

### Mods & Plugins (`src-tauri/src/services/mods.rs`)
- [x] Resolve target folder automatically (`plugins/` for Paper/Spigot/Purpur/Velocity/BungeeCord, `mods/` for Fabric/Forge/NeoForge/Quilt, selectable switcher if both exist)
- [x] Scan `*.jar` (Enabled) and `*.jar.disabled` (Disabled) with file size
- [x] Parse real metadata from inside JAR ZIP archives (with clean filename fallback):
  - [x] `paper-plugin.yml` / `plugin.yml`
  - [x] `fabric.mod.json` / `quilt.mod.json`
  - [x] `META-INF/neoforge.mods.toml` / `META-INF/mods.toml`
- [x] Implement `toggle_mod` (atomic rename `.jar` ↔ `.jar.disabled`), `install_mod_files` (copy dropped/picked `.jar` files), and `delete_mod`

### World Backups & Safe Restore (`src-tauri/src/services/backups.rs`)
- [x] Read `level-name` from `server.properties` (default `world`) and locate `<level-name>`, `<level-name>_nether`, and `<level-name>_the_end`
- [x] Store compressed `.tar.gz` archives under `<root_dir>/backups/` (metadata distinguishes `auto` vs `manual` snapshots)
- [x] Hot-backup when server is **Online**: send `save-off` → `save-all flush` → wait for `"Saved the game"` (or 3s timeout) → archive on blocking thread → guarantee `save-on` via drop guard even on error
- [x] Safe restore workflow:
  - [x] If running, gracefully stop server (`was_running = true`)
  - [x] Create `pre-restore-<timestamp>.tar.gz` safety copy of current world folders
  - [x] Extract archive safely with **Zip-Slip / path-traversal validation** (reject `..` and absolute paths)
  - [x] Restart server automatically if `was_running == true`
- [x] Background `tokio` auto-backup scheduler respecting each server's `BackupPolicy` (`enabled`, `interval_hours`, `retention_count`)
- [x] Retention pruning deletes oldest `auto` snapshots beyond `retention_count` (**never** deletes `manual` snapshots)

### Command Registration & App Wiring (`src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`)
- [x] Expose all typed Tauri commands for registry, settings, Java, detector, process, telemetry, properties, players, mods, and backups
- [x] Register plugins (`dialog`, `opener`, `clipboard-manager`), managed state, tray icon, close interceptor, and auto-backup scheduler in `lib.rs`

---

## Chapter 5: Frontend — Apiary Shell, State Store & All 7 Stitch Screens

### Types, IPC Client & Store
- [x] Create `src/types/beeb.ts` mirroring Rust models
- [x] Create `src/lib/tauri.ts` with typed wrappers for all `invoke()` commands and `listen()` event subscriptions (`server:console`, `server:status`, `server:telemetry`, `backup:progress`)
- [x] Extract shared Java discovery cache, auto-selection (mirroring backend fallback), and MC/Java mismatch warning into `src/lib/java.ts`
- [x] Create `src/store/useBeebStore.ts` (Zustand): servers list, active server ID + active view, runtime status/telemetry map, bounded console ring buffer per server, theme (`light | dark | system`), inspector collapsed state
- [x] Extend store with local server add/replace, race-safe console hydration, console-buffer reset on a new start, and transient per-server mods-restart flags

### Shared Shell & Components (`src/components/`)
- [x] `AppShell.tsx` — 3-column layout matching Stitch (`260px` sidebar | fluid center workspace | `300px`/`48px` collapsible right Live Status rail)
- [x] `Sidebar.tsx` — Beeb mascot emblem, `"Beeb"` + `"Local Hive 0.1"`, `+ New Server` button, collapsible Server Folders accordion with hexagonal status indicators, nested links (`Console`, `Players`, `Mods`/`Plugins` hidden for Vanilla, `Backups`, `Server Settings`), footer theme toggle (`Light / Dark / System`)
- [x] `ServerHeader.tsx` — shared header across server views with hexagonal emblem, title, Status badge, Loader/Version badge, Uptime + Java + GC subtitle, power controls (`Start Server`, `Restart`, `Stop Server`, `Force Kill` when stuck stopping)
- [x] `InspectorRail.tsx` — collapsible Live Status rail (`TPS` with `--`/overload fallback, `CPU %` + core count, `Memory Usage` bar, `Online Players`, `Local Connection` with `Copy IP` + `Open Folder`, `World Backup` quick card with `Create Snapshot`)
- [x] `EmptyState.tsx` — welcome screen featuring `src/assets/hero-hive.png` and `"Add Your First Server"` CTA
- [x] `Modals.tsx`:
  - [x] `EulaModal` (accept Minecraft EULA and immediately start)
  - [x] `RemoveServerModal` (safe unlink by default + unchecked disk-delete checkbox requiring typing the server name)
  - [x] `RestoreBackupModal` (confirms stop → safety copy → restore → restart flow)
- [x] `ui.tsx` — shared button/input/tab styles, accessible `ConfirmDialog`, and auto-dismissing `Toast`

### All 7 Stitch Views (`src/views/`)
- [x] `ConsoleView.tsx` (ports `server_console_live_status` & `creative_redstone_offline`):
  - [x] Color-coded timestamps and `[INFO]` / `[WARN]` / `[ERROR]` / `[CMD]` tags
  - [x] Auto-scroll with manual scroll-lock detection + `Clear` button
  - [x] Tail of `latest.log` when stopped
  - [x] Command input with Up/Down command history arrows; disabled prompt when stopped
- [x] `NewServerView.tsx` (ports `new_server_setup`):
  - [x] Server Name input + Path to `.jar` / `win_args.txt` / `unix_args.txt` / `run.bat` / `run.sh` + native `Browse` dialog
  - [x] Right inspector live preview card showing validation badge, detected loader/MC version, detected port, and Java mismatch warning
- [x] `PlayersView.tsx` (ports `server_players_permissions`):
  - [x] Filter tabs (`Online`, `Whitelist`, `Operators`, `Banned`), live search, collapsible inline `+ Add Player` bar
  - [x] Hexagonal initials avatars, online dot, session duration / role badge, `OP`/`De-OP`, `Kick`, `Ban`, `Pardon`, whitelist remove actions
- [x] `ModsView.tsx` (ports `server_mods_plugins`):
  - [x] Folder path + hybrid switcher (when both `mods/` and `plugins/` exist), `Open Folder`, `Install .jar` multi-file picker, native Tauri file drag-and-drop overlay
  - [x] Filter tabs (`All`, `Enabled`, `Disabled`), search, parsed name/version/size/status, `Enable`/`Disable` toggle, delete, `"Restart server to apply changes"` banner when modified while online
- [x] `BackupsView.tsx` (ports `server_backup_restore`):
  - [x] Summary strip: editable **Auto-Backup** card (toggle Active, interval hours, retention count), **Storage Used** card, **Latest Snapshot** card
  - [x] Archive list with `Auto`/`Manual` badge, size, `Restore`, and delete actions + restore safety note + live progress state
- [x] `SettingsView.tsx` (ports `server_configuration_settings`):
  - [x] Action bar: `<> Advanced` raw `server.properties` toggle, `Reset`, `Save Changes` (dirty-state indicator + toast feedback)
  - [x] **General & World** (MOTD, Port, Max Players, Gamemode, Difficulty, View Distance, World Seed)
  - [x] **Gameplay & Security** (Whitelist, Online Mode, PvP, Command Blocks, optional RCON telemetry toggle)
  - [x] **JVM & Memory Allocation** (auto-detected Java runtime selector + custom Browse + version mismatch warning, Max RAM GB, GC preset, Startup Flags)
  - [x] **Danger Zone** (Remove Server from Beeb → opens safe `RemoveServerModal`)

---

## Chapter 6: Verification, Automated Tests & Open-Source Polish

### Automated Backend Tests (`cd src-tauri && cargo test`)
- [x] `detector` tests: mock JARs (Vanilla, Paper, Fabric), Forge `win_args.txt` / `run.bat`, custom scripts
- [x] `properties` tests: round-trip comment preservation, key updates, raw save/load
- [x] `players` tests: JSON list read/write and log join/leave regex parsing
- [x] `mods` tests: JAR metadata parsing (`plugin.yml`, `fabric.mod.json`, `mods.toml`), `.jar` ↔ `.jar.disabled` toggle, delete
- [x] `backups` tests: world-only `.tar.gz` creation (including `_nether`/`_the_end`), retention pruning (preserving `manual`), Zip-Slip path-traversal rejection, safe restore with safety copy
- [x] `registry` tests: atomic save/load and unlink vs disk-delete safety guards

### Static Checks & Build
- [x] `cd src-tauri && cargo check`
- [x] `cd src-tauri && cargo clippy -- -D warnings`
- [x] `bun run typecheck` (`tsc --noEmit`)
- [x] `bun run build` (`vite build`) — verify offline fonts & icons bundle cleanly

### Manual Desktop Verification (`bun run tauri dev`)
- [x] Empty state renders with honeycomb-box bee illustration (`hero-hive.png`)
- [x] Light / Dark / System theme toggle matches `DESIGN.md`
- [x] Register a real local Minecraft server → auto-detects loader/version and appears in sidebar
- [x] Start server → EULA modal prompts if missing/false → live console streams → status transitions `Starting` → `Online` → Live Status rail updates CPU/RAM/IP and collapses/expands
- [x] Send console commands (`help`, `list`, `say hello`) and verify Up/Down command history
- [x] Edit settings in Simple mode and `<> Advanced` raw mode → verify comments preserved on disk
- [x] Install, disable (`.jar.disabled`), re-enable, and delete a `.jar` in Mods/Plugins
- [x] Create manual world snapshot → verify `.tar.gz` holds only world folders → test Restore (safety copy + clean restart)
- [x] Close window while server is running → minimizes to system tray → test `"Graceful Stop All & Quit"`
- [x] Test Remove Server default (unlink only) → verify server folder stays intact on disk

### View-Specific Manual Checks (`bun run tauri dev`)
- [x] Console: verify colored timestamps/tags, scroll-lock + `Jump to latest`, `Clear` (does not delete logs), `latest.log` when stopped, missing-log empty state, Up/Down history + draft restore, and disabled prompt while offline
- [x] New Server: verify manual path debounce/stale handling, Browse filters/cancel, autofilled vs user-edited name, Java mismatch warning, Add → Console selection, duplicate-root error, and Cancel when no servers exist
- [x] Players: verify tab counts/search, offline whitelist add for known vs unknown UUID, online OP/De-OP/Kick/Ban, Pardon, whitelist remove confirmation, ticking session durations, SLP-only `--`, and disabled actions during starting/stopping
- [x] Mods/Plugins: verify both folder switcher, empty/new folder install, multi-file picker, native drag/drop overlay + non-JAR rejection, toggle/delete confirmation, filters/search, Open Folder, and persistent restart banner clearing after restart/stop
- [x] Backups: verify policy edit validation/save, storage/latest updates, snapshot create while online/offline, auto-backup progress refresh, restore modal + pre-restore safety copy, delete confirmation, and operation blocking
- [x] Settings: verify invalid values block Save, Reset, dirty indicator/toast, Auto vs override vs custom Java (invalid executable), mismatch/ZGC validation, one-flag-per-line persistence, raw mode switch confirmation, raw save reloading Simple, RCON toggle hint, and Danger Zone removal
- [x] Cross-view: verify Light/Dark/System colors on cards, warnings and dialogs; 960×640 layout overflow; per-server state isolation; modal Escape/backdrop/cancel; and unchanged header/Inspector/tray behavior

### Documentation
- [ ] Update `README.md` with open-source dev/build instructions, feature summary, and screenshots

---

## Future Roadmap (v2+ / Out of Scope for v1)

- [ ] Online **Modrinth** (and optionally CurseForge) browser filtered by detected loader & MC version
- [ ] In-app **Create New Server** wizard to download Vanilla/Paper/Fabric/NeoForge jars directly
- [ ] Managed **Java Runtime Downloader** (Adoptium/Temurin API for Java 8/17/21)
- [ ] Optional **Beeb Companion Plugin/Mod** (Paper & Fabric) for exact live TPS, per-player ping, and player coordinates
