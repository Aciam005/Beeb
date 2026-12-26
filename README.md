<div align="center">
  <img src="./src/assets/mascot.png" alt="Beeb mascot" width="256" />

  # Beeb

  An open-source desktop Minecraft server manager built with Tauri v2, Rust, and React for registering, launching, configuring, modding, backing up, and monitoring existing local Minecraft servers from one place.

  [![MIT License](https://img.shields.io/badge/license-MIT-blue.svg)](./LICENSE)
  [![Tauri v2](https://img.shields.io/badge/Tauri-v2-24C8DB.svg?logo=tauri&logoColor=white)](https://tauri.app/)
  [![Rust](https://img.shields.io/badge/Rust-1.101%2B-000000.svg?logo=rust&logoColor=white)](https://www.rust-lang.org/)
  [![React 19](https://img.shields.io/badge/React-19-61DAFB.svg?logo=react&logoColor=black)](https://react.dev/)

  ![Beeb Console & Live Status](./docs/screenshots/console.png)
</div>

## Features

- **Universal Auto-Detection & Launching:** Point Beeb at an existing `.jar`, Forge/NeoForge `@argsfile` (`win_args.txt`), wrapper `run.bat`, or custom `.bat` script. Beeb auto-detects the loader, Minecraft version, `server.properties`, `eula.txt`, `mods/`/`plugins/`, and installed Java runtimes, with MC/Java mismatch warnings.
- **Live Console & Zero-Injection Telemetry:** Batched real-time console streaming with color-coded log levels, scroll-lock, command history, and `latest.log` viewing when stopped. Collects CPU, RAM, and uptime via OS process stats (`sysinfo`), online players via console logs and native Server List Ping (SLP), and optional read-only RCON TPS polling — never injects helper mods or plugins and renders `--` honestly when metrics are unavailable.
- **Players & Permissions:** Manage Online players, Whitelist, Operators, and Banned lists using live `stdin` commands while running or safe atomic JSON edits while offline.
- **Local Mods & Plugins Manager:** Auto-detects `mods/` and/or `plugins/` (with a folder switcher for hybrid servers), parses real metadata directly from JARs, supports drag-and-drop or picker `.jar` installs, non-destructive enable/disable (`.jar` ↔ `.jar.disabled`), and delete.
- **World-Only Backups & Safe Restore:** Archives world folders (`level-name` plus `_nether`/`_the_end` when present) into `.tar.gz` snapshots under `<server_dir>/backups/` with JSON sidecars. Supports live hot-backups (`save-off` → `save-all flush` → guaranteed `save-on`), scheduled auto-backups with retention pruning (never deleting `manual` or `pre-restore` snapshots), and safe restores with pre-restore safety copies and path-traversal checks.
- **Server Settings & JVM Tuning:** Simple form editor and `<> Advanced` raw `server.properties` editor that preserve comments, blank lines, and unknown keys; per-server Java path override, memory allocation, Aikar's G1GC / Generational ZGC / Default JVM presets, and custom JVM flags.
- **Safe Lifecycle & System Tray:** Minimizes to the system tray while servers or backup operations are active (with active server list and `"Graceful Stop All & Quit"`). Removing a server defaults to safe unlink-only; deleting files from disk requires an explicit opt-in checkbox plus typing the server name.
- **Apiary Theme & Offline Assets:** Light, Dark, and System themes with bundled offline fonts and icons.

## Screenshots

| ![Players & Permissions](./docs/screenshots/players.png) | ![Mods & Plugins](./docs/screenshots/mods.png) |
| :---: | :---: |
| **Players & Permissions** | **Mods & Plugins** |
| ![World Backups & Restore](./docs/screenshots/backups.png) | ![Server Settings & JVM Configuration](./docs/screenshots/settings.png) |
| **World Backups & Restore** | **Server Settings & JVM Configuration** |

## Supported Loaders & Launch Modes

**Detected Loaders:** `Vanilla`, `Paper`, `Purpur`, `Spigot`, `Fabric`, `Quilt`, `Forge`, `NeoForge`, `Velocity`, `BungeeCord`, and `Custom`.

**Launch Modes:**
- **Standard Server JAR** — direct `java` launch with configured memory, GC preset, custom JVM flags, and `nogui`.
- **Forge / NeoForge `@argsfile` & Wrapper Scripts** — direct `win_args.txt` launches and `run.bat` wrapper unwrapping so Beeb launches `java` directly and preserves PID telemetry and `stdin`/`stdout` control.
- **Custom Startup Scripts** — runs existing `.bat` scripts as-is when direct Java launch does not apply.

## Building & Running from Source (Windows)

Beeb is built with Tauri v2 and is currently developed and tested on **Windows**.

### Prerequisites

- **Rust stable** (`1.101.0+`)
- **Microsoft Visual Studio C++ Build Tools** — run `cargo` / Tauri commands from a Developer PowerShell so `link.exe` is on `PATH`
- **[Bun](https://bun.sh/)** `1.4+`
- **Microsoft Edge WebView2 runtime**
- **Java** (JDK/JRE matching your Minecraft servers)

### Development & Build

```powershell
git clone https://github.com/Aciam005/Beeb.git
cd Beeb
bun install
```

Start the desktop app in development mode:

```powershell
bun run tauri dev
```

Build the production desktop bundle:

```powershell
bun run tauri build
```

## Roadmap

Planned v2+ features live in [`ROADMAP.md`](./ROADMAP.md).

## Contributing

Issues and pull requests are welcome! Keep changes scoped to the issue or feature, and consult [`AGENTS.md`](./AGENTS.md) and [`DESIGN.md`](./DESIGN.md) for architecture, safety invariants, and Apiary design conventions.

Before opening a pull request, run the local checks for the areas you changed:

```powershell
# Frontend
bun run typecheck
bun run build

# Backend (from src-tauri/)
cd src-tauri
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## License

MIT License — see [`LICENSE`](./LICENSE).
