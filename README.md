# rsenv

[简体中文](docs/README.zh-CN.md)

A Windows desktop app for viewing and editing environment variables and Path lists, written in Rust with [CPUI](https://crates.io/crates/cpui) (pinned to `0.4.3`).

## Features

- **Environment variables** — separate system and user scopes, card/table layouts, search, sensitive-value masking, alternatives (backup values) with notes, and a right-click menu for copy key / value / `KEY=VALUE`, open path or URL, edit, and delete.
- **Path variables** — dedicated page with per-entry editing, insert/remove/reorder, duplicate removal, missing-path checks, a save diff confirmation, and persisted card collapse state.
- **Variable groups** — save a set of variables as a group; create, copy, apply, and switch schemes with one click. System-scope changes request UAC elevation once per batch.
- **Settings** — Simplified Chinese / English UI, theme (system/light/dark), accent color, font family, sensitive-keyword list, default export folder, backup retention count, and backup management.
- **Backups** — first-run backup gate (the app stays read-only until the initial backup completes), automatic backup after changes, JSON backups in version 1.2.0 format, overwrite/incremental import, duplicate cleanup, per-file delete and batch delete (moved to the Recycle Bin), and a full-screen side-by-side diff view with collapsible unchanged sections and expandable Path diffs.
- **Desktop integration** — custom borderless title bar, window position/size/maximized restore, application icon, 5-second background refresh of registry changes, and per-operation UAC elevation.

## Requirements

- Windows 10/11
- Rust 1.89+ with the MSVC toolchain and Windows SDK (including `rc.exe` for embedding the app icon)

## Build & Run

```bash
cargo build --release
cargo test
```

For development, run `./dev` (Git Bash) or `dev.cmd` (Windows terminal). Press `r` to rebuild and restart the app, `q` to quit. The dev runner requires Node.js 18+.

## Data & Backups

- Local settings and UI state: `%APPDATA%\rsenv\data.json`
- Default backup folder: `Documents\rsenv-backups` (configurable in Settings)
- Backups are JSON files compatible with version 1.2.0 and are moved to the Recycle Bin when retired or deleted.
- The initial backup (`rsenv-initial-*.json`) is protected from rotation and automatic cleanup.

## Project Structure

```
src/
  main.rs        Entry point, window options, icon, locale
  i18n.rs        Fluent-based localization loader and `t!` macro
  app/           Immediate-mode UI, state, background tasks, diff view
  core/          Domain logic: model, store, registry, elevation, backup, diff, path rules, snapshot
  platform.rs    Win32 helpers (open path/URL, Recycle Bin, Explorer)
locales/         Fluent message catalogs (zh-CN, en-US)
assets/          App icons (ICO for executable resource, PNG for window icon)
docs/            API cheat sheet, plan, Chinese README
```

Localization messages live in `locales/zh-CN/*.ftl` and `locales/en-US/*.ftl`, organized by domain (`common`, `app`, `home`, `groups`, `config`, `core`). Add matching message IDs and arguments to both languages.

Some UI behaviors (custom title bar, status bar, diff styling) were informed by Winc.
