# 🌸 NekoLog // ログニャン (Anime Linux Log Analyst)

> A blazing-fast, lightweight, pure-Rust Linux desktop **Log Analyst** with a futuristic cyber-anime aesthetic — real-time `journalctl` & file streaming, analytics dashboard, recurring error signature grouping, Pattern/IoC extraction, bookmarks with analyst notes, and structured report exports.

---

## ✨ Workspace Tabs

1. **`📜 Live Stream`**
   - Live streaming from `journalctl` (All, Errors Only, Current Boot, Kernel/`dmesg`), `/var/log/*`, custom log files, and built-in demo logs.
   - Cyber-glass log cards with exact-aligned headers (`#`, `LEVEL`, `TIMESTAMP`, `UNIT / SOURCE`, `TELEMETRY MESSAGE`).
   - Include search (`.* Regex`), comma-separated **Exclude filter (`NOT:`)**, severity filters, unit filters, **Follow Tail**, **`⭐ Pinned (N)`**, and **`⚡ Latest Error`**.
   - **Holographic Inspector Drawer** with `±3` surrounding context lines, Pin/Unpin, Filter Unit, Copy Raw, and Copy JSON.
2. **`📊 Analytics`**
   - Anomaly summary banner and KPI cards (`ANALYZED`, `ERRORS`, `WARNINGS`, `UNIQUE UNITS`, `SIGNATURES`, `PEAK BURST`).
   - **Log Volume & Error Timeline** histogram.
   - **Severity Distribution** bars and **Top Units / Services** (click to filter Live Stream).
   - **Top Recurring Error & Warning Signatures** (normalized templates grouping dynamic IPs, hex, PIDs, and numbers).
3. **`🔍 Patterns & IoCs`**
   - Automatic extraction and frequency counts for **IPv4 addresses**, **HTTP status codes**, **URLs & endpoints**, **file paths**, **auth/user mentions**, and **PIDs**.
   - Click any indicator to filter Live Stream immediately, or copy to clipboard.
4. **`⭐ Bookmarks`**
   - Dedicated view for pinned log entries with **per-entry analyst notes**, Jump to Stream, and Markdown report export.

## 📤 Exports

- `JSON` (`nekolog_export.json`)
- `TXT` (`nekolog_export.txt`)
- `CSV` (`nekolog_export.csv`)
- `Markdown Analysis Report` (`nekolog_analysis_report.md`)

## 🌐 Website & Interactive Sandbox

A live cyberpunk landing page + **100% client-side Browser Log Analyzer** lives in [`docs/`](docs/index.html) and deploys via GitHub Pages (`.github/workflows/pages.yml`):
- Live animated Sakura petals canvas & 4-theme switcher matching the app
- Dynamic latest GitHub Release download button & copyable install command
- Drag-and-drop / paste `.log` files for instant Health Score, filtering, and IPv4 extraction right in the browser

## 🎨 Visuals, Persistence & UX

- 4 anime-cyber themes: **Sakura Cyberpunk**, **Tokyo Neon**, **Matcha Maid**, **Midnight Neko**.
- **Persistent Config & Custom Presets (`~/.config/nekolog/config.json`)**: Theme, text scale, row density, particles, context-lines toggle, buffer size, and custom saved filter presets survive restarts.
- **Adjustable Text Size (`75%` – `160%`)** via **`A-` / `100%` / `A+`** or `Ctrl + +` / `Ctrl + -` / `Ctrl + 0`.
- **Keyboard Shortcuts**: `F8` (next error), `Shift+F8` (previous error), `Ctrl+K` (clear all filters).
- **`Aa` Case-Sensitive Search** & live **`⚠ Invalid regex`** indicator.
- **`nekolog --version`** CLI flag.
- Sakura petal & sparkle particle canvas (toggleable).
- Interactive Neko mascot reacting to log severity.
- **Verified Auto-Updater**: Checks GitHub Releases on launch, verifies ELF magic & file size before replacing, and atomically refreshes `~/.local/bin/nekolog` + Desktop Application Menu entry for already-installed copies.

## 🏗️ Project Structure

```text
src/
├── main.rs            # Entry point, window config, generated paw icon
├── app.rs             # Main UI chrome, Live Stream, Bookmarks, Settings, Updater modal
├── log_analyst.rs     # Analytics engine, signature grouping, IoC extractor, Markdown report
├── log_entry.rs       # Structured log parser (ISO, syslog, bracket, dmesg)
├── log_source.rs      # Async journalctl / file / demo log streaming
├── file_dialog.rs     # In-app anime file picker
├── mascot.rs          # Animated Neko mascot widget
├── particles.rs       # Sakura blossom & sparkle background particles
├── theme.rs           # Themes & typography scaling
└── updater.rs         # GitHub Releases auto-updater & desktop menu installer
```

## 🚀 Run / Build

```bash
cargo test
cargo build --release
./build-appimage.sh
```

Or download `neko-log-v3.0.0.AppImage` from [GitHub Releases](https://github.com/0xM4mba/Neko-Log/releases):

```bash
chmod +x neko-log-v3.0.0.AppImage
./neko-log-v3.0.0.AppImage
```
