# Beeb

A friendly and open-source, cross-platform desktop Minecraft server manager with a cute mascot. Register, launch, configure, mod, back up, and monitor existing Minecraft servers locally from one place.

> **Status:** Early development. The implementation plan lives in [`TODO.md`](./TODO.md).

## Project Layout

- [`TODO.md`](./TODO.md) — chaptered implementation plan and task tracker.
- [`DESIGN.md`](./DESIGN.md) — Apiary design system tokens (light/dark palette, typography, spacing, radii, motion).
- [`docs/stitch/`](./docs/stitch) — Stitch UI reference screens and raw illustration exports.
- `src/assets/` — app artwork: `mascot.png` (mascot) and `hero-hive.png` (zero-servers empty-state illustration).
- `src-tauri/icons/` — Tauri app/tray icons generated from the mascot (`tray-icon.png` for the system tray).
- [`AGENTS.md`](./AGENTS.md) — project conventions, architecture, and safety invariants.

## Prerequisites

- Rust stable (`rustc` / `cargo` 1.101.0+)
- MSVC C++ Build Tools — run `cargo` from a Developer PowerShell so `link.exe` is on `PATH`
- Bun 1.4+
- Microsoft Edge WebView2 runtime
- Java (for running Minecraft servers)

## Development

The Vite/React and Tauri v2 scaffold is coming in Chapter 1; setup, build, test, and screenshot instructions will be added here as the app takes shape.
