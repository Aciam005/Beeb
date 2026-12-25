---
name: "Apiary"
description: "Minimal, tactile design system for a standalone Minecraft server manager with a warm honey-and-meadow palette and hexagonal hive motifs."
---

## Overview

Apiary is a calm, minimal, to-the-point design system for a standalone desktop Minecraft server manager. Inspired by a cozy apiary—warm honey amber, crisp meadow mist surfaces, and structured hexagonal cells—it turns local server administration into a quiet, legible workspace. Rather than leaning on dark neon terminal clichés, Apiary uses high-clarity light surfaces with deep forest-moss and amber accents, pairing geometric headings with crisp monospace telemetry so server operators can read TPS, memory, and console logs at a glance.

## Colors

The palette pairs a crisp Meadow Mist neutral (`#F7FAF7`) with deep Honey Amber (`#845000`) for primary actions and Forest Moss (`#006D30`) for healthy online server states. Warm honey-tinted borders (`#D8C3B0`) and soft parchment variants (`#F5DFCB`) echo the wooden-framed honeycomb server box without visual clutter.

- **Primary (Honey Amber):** Reserved for primary server controls (Start, Create Server, Save), active folder indicators, and focus rings.
- **Secondary (Forest Moss):** Indicates running/online server status, healthy TPS, and active player connections.
- **Error (Crimson):** Reserved strictly for crashed/stopped-with-error states, Stop/Kill actions, and console error lines.
- **Surfaces:** Step outward cleanly from `#FFFFFF` (lowest/cards) to `#F7FAF7` (canvas) to `#F1F4F1` / `#ECEFEC` (sidebars and inspector rails).

```yaml
colors:
  honey-gold: "#EB992F"
  comb-tint: "#FFEEDF"
  light:
    primary: "#845000"
    on-primary: "#FFFFFF"
    primary-container: "#A66600"
    on-primary-container: "#FFFBFF"
    secondary: "#006D30"
    on-secondary: "#FFFFFF"
    secondary-container: "#92F5A4"
    on-secondary-container: "#007233"
    tertiary: "#006290"
    on-tertiary: "#FFFFFF"
    tertiary-container: "#007BB5"
    on-tertiary-container: "#FCFCFF"
    error: "#BA1A1A"
    on-error: "#FFFFFF"
    error-container: "#FFDAD6"
    on-error-container: "#93000A"
    background: "#F7FAF7"
    on-background: "#181C1B"
    surface: "#F7FAF7"
    surface-dim: "#D8DBD8"
    surface-bright: "#F7FAF7"
    surface-container-lowest: "#FFFFFF"
    surface-container-low: "#F1F4F1"
    surface-container: "#ECEFEC"
    surface-container-high: "#E6E9E6"
    surface-container-highest: "#E0E3E0"
    on-surface: "#181C1B"
    surface-variant: "#F5DFCB"
    on-surface-variant: "#534435"
    outline: "#857463"
    outline-variant: "#D8C3B0"
    inverse-surface: "#2D3130"
    inverse-on-surface: "#EEF1EE"
    inverse-primary: "#FFB867"
  dark:
    primary: "#FFB867"
    on-primary: "#482900"
    primary-container: "#CB8011"
    on-primary-container: "#341C00"
    secondary: "#79DB8D"
    on-secondary: "#003916"
    secondary-container: "#007635"
    on-secondary-container: "#97FAA8"
    tertiary: "#8DCDFF"
    on-tertiary: "#00344F"
    tertiary-container: "#2899D9"
    on-tertiary-container: "#00253A"
    error: "#FFB4AB"
    on-error: "#690005"
    error-container: "#93000A"
    on-error-container: "#FFDAD6"
    background: "#101413"
    on-background: "#E0E3E0"
    surface: "#101413"
    surface-dim: "#101413"
    surface-bright: "#363A38"
    surface-container-lowest: "#0B0F0E"
    surface-container-low: "#181C1B"
    surface-container: "#1C201F"
    surface-container-high: "#272B29"
    surface-container-highest: "#323634"
    on-surface: "#E0E3E0"
    surface-variant: "#534435"
    on-surface-variant: "#D8C3B0"
    outline: "#A08E7C"
    outline-variant: "#534435"
    inverse-surface: "#E0E3E0"
    inverse-on-surface: "#2D3130"
    inverse-primary: "#885200"
```

## Typography

A three-role technical pairing balances geometric clarity with high-legibility UI copy and crisp server telemetry: **Space Grotesk** for structural headings and server names, **Lato** for folder labels, controls, and descriptions, and **Space Mono** for live console output, JVM flags, IP/port numbers, and tabular resource metrics.

```yaml
typography:
  display-lg:
    fontFamily: "Space Grotesk"
    fontSize: 36px
    fontWeight: 700
    lineHeight: 44px
    letterSpacing: -0.5px
  display-lg-mobile:
    fontFamily: "Space Grotesk"
    fontSize: 28px
    fontWeight: 700
    lineHeight: 34px
    letterSpacing: -0.25px
  headline-lg:
    fontFamily: "Space Grotesk"
    fontSize: 24px
    fontWeight: 700
    lineHeight: 32px
    letterSpacing: -0.25px
  headline-md:
    fontFamily: "Space Grotesk"
    fontSize: 20px
    fontWeight: 600
    lineHeight: 28px
    letterSpacing: -0.15px
  title-lg:
    fontFamily: "Space Grotesk"
    fontSize: 16px
    fontWeight: 600
    lineHeight: 24px
    letterSpacing: 0px
  title-md:
    fontFamily: "Lato"
    fontSize: 14px
    fontWeight: 700
    lineHeight: 20px
    letterSpacing: 0.1px
  body-lg:
    fontFamily: "Lato"
    fontSize: 15px
    fontWeight: 400
    lineHeight: 22px
    letterSpacing: 0px
  body-md:
    fontFamily: "Lato"
    fontSize: 13px
    fontWeight: 400
    lineHeight: 18px
    letterSpacing: 0.1px
  label-lg:
    fontFamily: "Lato"
    fontSize: 13px
    fontWeight: 700
    lineHeight: 18px
    letterSpacing: 0.2px
  label-md:
    fontFamily: "Lato"
    fontSize: 12px
    fontWeight: 700
    lineHeight: 16px
    letterSpacing: 0.25px
  label-sm:
    fontFamily: "Lato"
    fontSize: 12px
    fontWeight: 600
    lineHeight: 14px
    letterSpacing: 0.3px
  mono-md:
    fontFamily: "Space Mono"
    fontSize: 13px
    fontWeight: 400
    lineHeight: 20px
    letterSpacing: 0px
  mono-sm:
    fontFamily: "Space Mono"
    fontSize: 12px
    fontWeight: 400
    lineHeight: 16px
    letterSpacing: 0px
```

## Layout & Spacing

Desktop-first three-column application shell built on a 4px/8px grid:
- **Left Server Folder Sidebar (240px–260px fixed):** Houses the Apiary brand mark, a "+ New Server" action, and collapsible folder trees where each Minecraft server is its own separate folder (expanding to show Console, Players, Mods/Plugins, Backups, and `server.properties`).
- **Center Workspace (Fluid):** Focused header with server title, version/loader badge, and primary power controls, followed by the live console stream and command input bar.
- **Right Inspector Rail (300px fixed when expanded, 48px slim rail when collapsed):** Collapsible across every screen via the toggle button in the Live Status header, allowing the center workspace to expand while keeping a compact status indicator and one-click re-open trigger. Displays live server telemetry (TPS, RAM allocation, CPU load, uptime), local connection address (`127.0.0.1:25565`), and quick maintenance actions.

```yaml
spacing:
  gutter-xs: 4px
  gutter-sm: 8px
  gutter-md: 12px
  gutter-lg: 16px
  gutter-xl: 24px
  section: 32px
  page-margin: 20px
```

## Elevation & Depth

Apiary relies on **tonal surface layering and crisp 1px warm borders** rather than drop shadows. The main canvas (`surface`), folder sidebar (`surface-container-low`), and console/metric cards (`surface-container-lowest`) separate cleanly through subtle value shifts and `1px solid` `outline-variant` hairlines. Interactive buttons use a subtle tactile bottom-border weight (`border-b-2`) to echo physical toggle switches without heavy shadows.

## Shapes

Tactile chamfered corners (`10px`–`12px`) give panels and buttons a friendly, crafted feel, while hexagonal SVG frames (`clip-path` or inline SVG hexagons) are used purposefully for server status indicators, brand emblems, and folder icons—never as noisy background wallpaper.

```yaml
rounded:
  sm: 6px
  DEFAULT: 10px
  md: 12px
  lg: 16px
  xl: 20px
  full: 9999px
```

## Motion & Micro-interaction

Motion is crisp and mechanical, inspired by the toggle switches on the honeycomb control box. State transitions (hover, active folder selection, power state changes) settle in 100ms, while folder accordion expansions and modal sheets enter smoothly over 200ms. Nothing loops unnecessarily.

```yaml
motion:
  state-change:
    duration: 100ms
    delay: 0ms
    timingFunction: ease-out
  surface-enter:
    duration: 200ms
    delay: 0ms
    timingFunction: cubic-bezier(0.2, 0, 0, 1)
  surface-exit:
    duration: 140ms
    delay: 0ms
    timingFunction: cubic-bezier(0.3, 0, 1, 1)
```

## Voice & Content Strategy

- **Tone:** Direct, calm, and technical—written for someone who runs their own Minecraft worlds and wants clear status, not marketing fluff.
- **Capitalisation:** Sentence case for all labels, folder items, and section headers; Title Case for proper server names (`Survival SMP`, `Creative Redstone`).
- **Action Labels:** Use clear verb-first labels (`Start Server`, `Stop Server`, `Restart`, `Copy IP`, `Send Command`), never generic `Submit` or `OK`.
- **Metrics & Timestamps:** Use `tabular-nums` for TPS (`20.0`), RAM (`3.4 / 8.0 GB`), player counts (`4 / 20`), and 24-hour console timestamps (`[14:32:08]`).

## Components

Component implementations live as individual HTML sticker sheet files in
`components/`. Each file contains the canonical, styled HTML components with
`<!-- COMPONENT: name -->` comment markers. Read each file before use.

- **Badge** → `@components/badge.html` — `badge-numeric`, `badge-dot`
- **Button** → `@components/button.html` — `button-primary`, `button-icon`, `button-with-icon`
- **Card** → `@components/card.html` — `card-elevated`, `card-action`, `card-interactive`, `card-interactive-2`
- **Input Field** → `@components/input-field.html` — `input-field-text`, `input-field-icon`
- **Typography** → `@components/typography.html` — `typography-display`, `typography-body`, `typography-label`
