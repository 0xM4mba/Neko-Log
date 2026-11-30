# 🌸 NekoLog // ログニャン (Anime Linux Log Viewer & TMOG Task Manager)

> A blazing-fast, lightweight, and fun Linux desktop application written in **Rust**, combining an advanced **Linux System Log Inspector** with a full-featured **TMOG-style Task Manager & System Monitor** (inspired by Dave Plummer's Task Manager OG)!
>
> Features an **animated chibi mascot (Neko-chan)**, **sakura blossom physics**, **real-time 60-second telemetry sparkline graphs**, **process management**, **responsive multi-row layout**, and **cyberpunk themes**.

Designed to run natively across **any Linux distribution** (Ubuntu, Debian, Fedora, Arch Linux, openSUSE, Linux Mint, Void, Alpine, etc.) on both **Wayland** and **X11**. Available as a standalone binary and universal `neko-log-v1.AppImage`.

---

## ✨ Dual-Mode Experience

Switch effortlessly between two complete power tools with a single click in the top navigation bar:
- `[📜 Logs Viewer]`
- `[⚡ Task Manager (TMOG)]`

---

## ⚡ Task Manager Features (TMOG Mode)

Inspired by Dave Plummer's iconic Task Manager, NekoLog incorporates a complete, zero-overhead Linux process manager and hardware telemetry suite directly reading Linux kernel `/proc` APIs:

### 1. ⚡ Active Processes Table
- **Sortable Columns**: Click column headers to sort ascending or descending by:
  - `PID`
  - `Process Name`
  - `User` (resolves system UIDs to human usernames from `/etc/passwd`)
  - `CPU %` (accurate delta tracking per process)
  - `Memory (RSS)` (real resident memory usage)
  - `Threads` (total threads spawned by process)
- **Instant Search**: Filter by executable name, PID, user, or full command line.
- **Process State Badges**:
  - `🌸 RUN`: Active CPU execution
  - `💤 SLEEP`: Interruptible wait
  - `⚡ D-WAIT`: Uninterruptible disk sleep
  - `💀 ZOMBIE`: Defunct zombie process
  - `⛔ STOP`: Paused / stopped process
- **One-Click Process Control**:
  - `🛑 Terminate (SIGTERM)`: Clean graceful termination request
  - `🔥 Force Kill (SIGKILL)`: Immediate kernel kill for frozen tasks
  - `⏸ Pause (SIGSTOP)`: Temporarily freeze process execution
  - `▶ Resume (SIGCONT)`: Resume paused process

### 2. 📈 TMOG Telemetry & Sparkline Graphs
- **Rolling 60-Second Real-Time Sparkline Graphs**:
  - `🖥️ CPU Total Utilization (%)`: Real-time aggregate processor activity.
  - `🧠 Memory Usage History (%)`: Rolling RAM usage curve.
  - `🌐 Network Throughput (KB/s)`: Download (RX) and upload (TX) network rates.
  - `💾 Disk I/O Throughput (KB/s)`: Read and write disk speeds.
  - Formatted with glowing live data-point indicators and smooth area gradient fills.
- **Per-Core Logical Processor Utilization**:
  - Dedicated multi-column visual bars tracking utilization on every CPU core (2 to 64+ cores).
- **Telemetry Metric Cards**:
  - Instant glance cards for CPU load, total/used/free/cached/buffered memory, active swap, and 1m/5m/15m load averages.

### 3. 💾 Storage Volumes & Disks
- Auto-detects all mounted Linux partitions and filesystems (`ext4`, `btrfs`, `xfs`, `zfs`, `vfat`, etc.).
- Displays mount points, device paths, filesystem types, used bytes, total capacity, and free space with color-coded capacity bars.

### 4. ℹ️ Hardware & System Specs
- Displays complete machine architecture:
  - Linux Distribution (`/etc/os-release`)
  - Kernel Release (`/proc/version`)
  - Hostname
  - CPU Processor Model & Brand (`/proc/cpuinfo`)
  - Total Cores & Threads
  - Total Physical RAM & Swap Size
  - Formatted System Uptime (`X days, Y hours, Z mins`)
  - Load Averages (1m, 5m, 15m)

---

## 📜 Log Viewer Features (Logs Mode)

### 1. Comprehensive Linux Log Ingestion
- **Systemd Journal (`journalctl`) Integration**:
  - `📜 All Logs`: Full system and service journals.
  - `🔥 Errors Only`: Instant filter for `-p err..emerg`.
  - `🚀 Current Boot`: Fast boot diagnostics (`-b`).
  - `🐧 Kernel Ring Buffer`: Direct access to `dmesg` kernel logs (`-k`).
- **Standard Linux Files (`/var/log/`)**:
  - Auto-discovers readable logs: `messages`, `syslog`, `boot.log`, `dnf5.log`, `pacman.log`, `auth.log`, `dpkg.log`, etc.
- **Built-in In-App File Dialog**:
  - Open any custom log file without external dependencies like `zenity` or `kdialog`.
- **✨ Built-in NekoOS Anime Demo Stream**:
  - Simulated anime mecha command center log stream for demonstrations and offline fun.

### 2. High-Performance Log Analysis
- **Non-blocking asynchronous ingestion**: Crossbeam worker threads handle live tailing while the GUI stays silky-smooth at 60 FPS.
- **Virtualized scrolling**: Effortlessly navigate through 50,000+ log lines with near-zero memory footprint.
- **Instant Filtering**:
  - Multi-level severity toggles (`🔥 ERROR`, `⚡ WARN`, `🌸 INFO`, `🐾 DEBUG`, `🍙 TRACE`).
  - Active Service / Unit selector with instant breakdown.
  - Real-time search with plain text or full regex support (`(?i)regex`).
- **Detailed Inspector Drawer**:
  - Click any log entry to view full multi-line details, copy raw output to clipboard, and view Neko-chan's automated diagnosis!
- **Exporting**: One-click export of filtered logs to formatted `JSON` or raw `TXT`.

---

## 🐾 Animated Anime Mascot ("Neko-chan" / 猫ちゃん)

- **Vector-drawn procedural chibi character**: Crisp at any DPI scaling without external image files.
- **Dynamic expressions & reactions**:
  - **Nominal / Peaceful (`(✿◠‿◠)`)**: Sparkling eyes, happy smiles, contented tail swaying.
  - **Warning (`(；^ω^)`)**: Sweat-drop animations, alert perked ears.
  - **Errors / High System Load (`(ノ°Д°）ノ`)**: Fiery anime eyes, panic tears, and urgent diagnostic alerts!
- **Mascot Reacts to Hardware Load**: When CPU exceeds 85% or RAM exceeds 90%, Neko-chan enters high-alert mode with custom dialogue to alert you of resource spikes.
- **Interactive Headpats**: Click Neko-chan to pet her! Spawns floating hearts `♥` and cute anime voice lines (`"Purr purr~ Thanks for headpats, Senpai!"`).

---

## 🌸 Visual Effects & Themes

- **Sakura Blossom & Sparkle Particles**: Drifting sakura petals with realistic sway physics and twinkling stars (can be toggled on/off).
- **Responsive Multi-Row Layout**: Header and toolbars wrap dynamically to ensure zero overlapping or icon clipping on any window size or screen resolution.
- **Multiple Anime Color Themes**:
  - `🌸 Sakura Cyberpunk` (Midnight purple, neon sakura pink, and cyan)
  - `⚡ Tokyo Neon` (Deep black, electric magenta, and neon aqua)
  - `🍵 Matcha Maid` (Forest green, matcha latte cream, and mint)
  - `🐾 Midnight Neko` (Dark violet and cozy lavender)

---

## 🚀 Built-in Auto-Updater

- **Automatic Update Checking**: Queries GitHub Releases (`0xM4mba/Neko-Log`) non-blockingly on launch.
- **One-Click In-App Upgrade**: Click **"🚀 Install Update Now"** to automatically download the latest `neko-log-v1.AppImage`, verify permissions, replace the file, and restart into the new version seamlessly!
- **Manual Check**: Click `[🔄 Check Update]` in the top bar anytime to view release notes and upgrade.

---

## 🚀 Running & Building NekoLog

### Instant Launch:
```bash
./nekolog
```
or run the portable AppImage:
```bash
./neko-log-v1.AppImage
```

### Build from source:
```bash
cargo build --release
./target/release/nekolog
```

### Build AppImage:
```bash
./build-appimage.sh
```

### Run tests:
```bash
cargo test
```

---

## 📁 Project Architecture

```
loganalyst/
├── Cargo.toml          # Rust dependencies (eframe, egui, libc, regex, chrono, serde)
├── build-appimage.sh   # Automated AppImage generator script
├── neko-log-v1.AppImage # Standalone portable universal Linux executable
├── nekolog             # Executable symlink to release binary
├── nekolog.desktop     # Linux XDG desktop entry
├── install.sh          # Quick install script
├── src/
│   ├── main.rs         # Application entry point, window setup & 32x32 paw icon
│   ├── app.rs          # Dual-mode UI router, top/bottom responsive panels, sidebar
│   ├── task_manager.rs # TMOG engine: /proc reader, process table, sparklines, disks, specs
│   ├── mascot.rs       # Animated anime chibi mascot (ears, eyes, blinking, petting)
│   ├── particles.rs    # Sakura blossom and sparkle particle physics engine
│   ├── theme.rs        # Anime color palettes and styles (Sakura, Tokyo Neon, etc.)
│   ├── log_entry.rs    # Multi-format log parser (Syslog, ISO, dmesg, brackets)
│   ├── log_source.rs   # Background journalctl runner, file tailer, demo generator
│   ├── file_dialog.rs  # In-app portable file picker dialog
│   └── updater.rs      # GitHub Releases auto-updater & self-replacing AppImage manager
```
