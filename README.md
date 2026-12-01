# 🌸 NekoLog // ログニャン (Anime Linux Log Viewer & Neko Manager)

> A blazing-fast, lightweight, and fun Linux desktop application written in **Rust**, combining an advanced **Linux System Log Inspector** with **Neko Manager** — a full-featured Linux Task Manager, Hardware Inspector, and Live Telemetry Monitor!
>
> Features an **animated chibi mascot (Neko-chan)**, **sakura blossom physics**, **real-time 60-second telemetry sparkline graphs**, **CPU, GPU, Motherboard, Storage, Network, Battery & Thermal hardware specs**, **process management**, **adjustable text size (`A-` / `A+`)**, **responsive multi-row layout**, and **cyberpunk themes**.

Designed to run natively across **any Linux distribution** (Ubuntu, Debian, Fedora, Arch Linux, openSUSE, Linux Mint, Void, Alpine, etc.) on both **Wayland** and **X11**. Available as a standalone binary and universal AppImage (`neko-log-v1.3.0.AppImage`).

---

## ✨ Dual-Mode Experience

Switch effortlessly between two complete power tools with a single click in the top navigation bar:
- `[📜 Logs Viewer]`
- `[⚡ Neko Manager]`

---

## ⚡ Neko Manager Features

A complete, zero-overhead Linux process manager and deep hardware telemetry suite reading Linux kernel `/proc` and `/sys` APIs directly:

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

### 2. 📈 CPU, GPU & Telemetry Graphs (60s)
- **CPU Telemetry Graphs**:
  - `📈 CPU Total Utilization (%)`: Real-time aggregate processor activity.
  - `🕒 CPU Average Clock Speed (GHz)`: Real-time CPU boost/scaling frequency curve.
  - `🌡️ CPU Package Temperature`: 60-second live CPU thermal curve.
- **GPU Graphics Telemetry Graphs (Per-GPU)**:
  - Dedicated 60s sparklines for every detected GPU (NVIDIA, AMD, Intel): **GPU Load (%)**, **VRAM Usage (MB)**, **GPU Temperature**, and **Core Clock (MHz)**.
- **RAM, Network & Disk I/O Graphs**:
  - `🧠 Memory Usage (%)`, `🌐 Network Download RX & Upload TX (KB/s)`, `📖 Disk Read & ✍ Write Throughput (KB/s)`.
- **Per-Core Logical Processor Utilization**:
  - Dedicated multi-column visual bars tracking utilization on every CPU core (2 to 64+ cores).

### 3. 🌡️ Thermals & Heatup Culprit Finder
- **Live Thermal Health Dashboard**: Peak sensor status (`❄️ Cool`, `🌤️ Warm`, `🔥 Heating Up`, `💥 Critical Heat`) with Neko-chan alerts & `°C / °F` toggle.
- **Live Temperature Graphs (60s)**: CPU Package Temp, Peak System Temp, and per-GPU Temperature curves.
- **Heatup Culprits Finder**: Ranks running apps and processes by thermal impact — combining sustained CPU moving-average burn, active GPU compute/render usage (`nvidia-smi pmon`), and thread activity — with direct **`⏸ Pause`**, **`🛑 End Task`**, and **`🔥 Force Kill`** buttons to cool down your system immediately.
- **All System Fans & Sensors**: Displays cooling fan RPMs and live `/sys/class/hwmon` sensor gauges across CPU cores, NVMe SSDs, RAM DIMMs, and ACPI zones.

### 4. 💾 Storage Volumes & Disks
- Auto-detects all mounted Linux partitions and filesystems (`ext4`, `btrfs`, `xfs`, `zfs`, `vfat`, etc.).
- Displays mount points, device paths, filesystem types, used bytes, total capacity, and free space with color-coded capacity bars.

### 5. ℹ️ Complete CPU, GPU & Hardware Specs
- **CPU Details**: Model, Vendor, Architecture, Physical Cores & Logical Threads, Live & Boost Max Clock Speeds, L2/L3 Cache, Virtualization (VT-x / AMD-V), ISA Extensions (AVX2, AVX-512, AES-NI, etc.), and Package Temperature.
- **GPU Graphics Adapters**: Detects all discrete & integrated GPUs (NVIDIA, AMD, Intel, VirtIO/VM) via `/sys/class/drm`, `/proc/driver/nvidia`, and `nvidia-smi`/`lspci` — displaying Model, Vendor, PCI Slot, Kernel Driver & Version, VRAM Usage/Total/Free, GPU Utilization %, Temperature, and Core Clock.
- **System Platform & Motherboard**: Manufacturer, Product Name, Chassis Type, Motherboard Vendor/Model, BIOS/UEFI Vendor/Version/Date.
- **Memory & Swap Architecture**: Total/Used/Available/Buffers/Cached RAM & Swap breakdown.
- **Physical Storage Drives**: NVMe/SSD/HDD drives, model names, capacities, and drive temperatures.
- **Network Hardware Interfaces**: Ethernet, Wi-Fi, Virtual/Bridge adapters, link state, speed, MAC address, RX/TX totals.
- **Power, Battery & Audio**: Battery charge, health %, cycles, power draw (W), plus ALSA sound cards.
- **Live Thermal Sensors**: Reads `/sys/class/hwmon` sensors across CPU cores, NVMe drives, RAM DIMMs, and ACPI zones.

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
- **Instant Filtering**: Multi-level severity toggles, active service selector, and real-time search with full regex (`(?i)regex`).
- **Detailed Inspector Drawer**: Click any log entry for full details, raw clipboard copy, and Neko-chan's diagnosis.
- **Exporting**: One-click export of filtered logs to `JSON` or `TXT`.

---

## 🔠 Accessibility, Visual Effects & Themes

- **Adjustable Text Size (`75%` – `160%`)**: Click **`[A-]`**, **`[100%]`**, or **`[A+]`** in the top bar (or press `Ctrl + +`, `Ctrl + -`, `Ctrl + 0`) to scale typography cleanly across Logs Viewer and Neko Manager!
- **Sakura Blossom & Sparkle Particles**: Drifting sakura petals with realistic sway physics and twinkling stars (can be toggled on/off).
- **Responsive Multi-Row Layout**: Header and toolbars wrap dynamically so icons never overlap on resize.
- **Multiple Anime Color Themes**: `🌸 Sakura Cyberpunk`, `⚡ Tokyo Neon`, `🍵 Matcha Maid`, `🐾 Midnight Neko`.

---

## 🚀 Built-in Auto-Updater & Desktop Menu Integration

- **One-Click App Menu Pinning**: Click **`📌 Add to App Menu`** inside the app to install/update NekoLog directly in your Linux Application Launcher menu (`~/.local/share/applications/nekolog.desktop`).
- **Automatic Update Checking**: Queries GitHub Releases (`0xM4mba/Neko-Log`) non-blockingly on launch.
- **One-Click In-App Upgrade**: Click **"🚀 Install Update Now"** to automatically download the latest AppImage, replace the installed file, refresh your desktop menu shortcut, and restart seamlessly!

---

## 🚀 Running & Building NekoLog

### Instant Launch:
```bash
./nekolog
```
or run the portable AppImage:
```bash
chmod +x ./neko-log-v1.3.0.AppImage
./neko-log-v1.3.0.AppImage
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
├── Cargo.toml             # Rust dependencies (eframe, egui, libc, regex, chrono, serde)
├── build-appimage.sh      # Automated AppImage generator script
├── install.sh             # Quick Desktop Menu installer/updater script
├── nekolog.desktop        # Linux XDG desktop entry
├── src/
│   ├── main.rs            # Application entry point, window setup & 32x32 paw icon
│   ├── app.rs             # Dual-mode UI router, text scaling, top/bottom panels, sidebar
│   ├── task_manager.rs    # Neko Manager engine: /proc & /sys readers, CPU/GPU/HW specs, sparklines
│   ├── mascot.rs          # Animated anime chibi mascot (ears, eyes, blinking, petting)
│   ├── particles.rs       # Sakura blossom and sparkle particle physics engine
│   ├── theme.rs           # Anime color palettes and dynamic text-scaled styles
│   ├── log_entry.rs       # Multi-format log parser (Syslog, ISO, dmesg, brackets)
│   ├── log_source.rs      # Background journalctl runner, file tailer, demo generator
│   ├── file_dialog.rs     # In-app portable file picker dialog
│   └── updater.rs         # GitHub Releases auto-updater & desktop menu integrator
```
