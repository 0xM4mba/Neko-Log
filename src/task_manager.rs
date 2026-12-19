use egui::{
    vec2, Align2, Button, Color32, FontId, Pos2, ProgressBar, Rect,
    RichText, Rounding, ScrollArea, Sense, Shape, Stroke, TextEdit, Ui,
};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::Instant;
use crate::system_panels::{
    read_active_sessions, render_users_tab, ServicesState, StartupAppsState, UserSessionRow,
};
use crate::theme::AnimePalette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskManagerTab {
    Summary,
    Processes,
    Performance,
    Thermals,
    StartupApps,
    Users,
    Details,
    Services,
    Disks,
    SystemInfo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessSortBy {
    Cpu,
    Memory,
    Pid,
    Name,
    User,
    Threads,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessState {
    Running,
    Sleeping,
    DiskSleep,
    Zombie,
    Stopped,
    Other,
}

impl ProcessState {
    pub fn from_char(c: char) -> Self {
        match c {
            'R' => ProcessState::Running,
            'S' => ProcessState::Sleeping,
            'D' => ProcessState::DiskSleep,
            'Z' => ProcessState::Zombie,
            'T' | 't' => ProcessState::Stopped,
            _ => ProcessState::Other,
        }
    }

    pub fn badge(&self) -> &'static str {
        match self {
            ProcessState::Running => "🌸 RUN",
            ProcessState::Sleeping => "💤 SLEEP",
            ProcessState::DiskSleep => "⚡ D-WAIT",
            ProcessState::Zombie => "💀 ZOMBIE",
            ProcessState::Stopped => "⛔ STOP",
            ProcessState::Other => "🌱 IDLE",
        }
    }

    pub fn color(&self, p: &AnimePalette) -> Color32 {
        match self {
            ProcessState::Running => p.accent_green,
            ProcessState::Sleeping => p.accent_cyan,
            ProcessState::DiskSleep => p.accent_yellow,
            ProcessState::Zombie => p.accent_red,
            ProcessState::Stopped => p.accent_purple,
            ProcessState::Other => p.text_muted,
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ProcessItem {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub user: String,
    pub state: ProcessState,
    pub cpu_percent: f32,
    pub mem_bytes: u64,
    pub mem_percent: f32,
    pub vmsize_bytes: u64,
    pub threads: u32,
    pub nice: i32,
    pub cmdline: String,
    pub prev_total_time: u64,
}

#[derive(Debug, Clone)]
pub struct DiskPartition {
    pub device: String,
    pub mount_point: String,
    pub fs_type: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct CpuDetails {
    pub model: String,
    pub vendor: String,
    pub arch: String,
    pub physical_cores: usize,
    pub logical_threads: usize,
    pub cache_size: String,
    pub cur_freq_mhz: Option<f32>,
    pub max_freq_mhz: Option<f32>,
    pub min_freq_mhz: Option<f32>,
    pub virtualization: String,
    pub extensions: String,
    pub package_temp_c: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct GpuInfo {
    pub slot: String,
    pub name: String,
    pub vendor: String,
    pub driver: String,
    pub driver_version: Option<String>,
    pub vram_total_mb: Option<u64>,
    pub vram_used_mb: Option<u64>,
    pub utilization_pct: Option<f32>,
    pub temp_c: Option<f32>,
    pub clock_mhz: Option<u32>,
    pub clock_max_mhz: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct GpuHistory {
    pub util_history: VecDeque<f32>,
    pub vram_history: VecDeque<f32>,
    pub temp_history: VecDeque<f32>,
    pub clock_history: VecDeque<f32>,
}

impl GpuHistory {
    pub fn new() -> Self {
        Self {
            util_history: VecDeque::from(vec![0.0; 60]),
            vram_history: VecDeque::from(vec![0.0; 60]),
            temp_history: VecDeque::from(vec![0.0; 60]),
            clock_history: VecDeque::from(vec![0.0; 60]),
        }
    }
}

#[derive(Debug, Clone)]
pub struct BoardInfo {
    pub sys_vendor: String,
    pub product_name: String,
    pub chassis_type: String,
    pub board_vendor: String,
    pub board_name: String,
    pub bios_vendor: String,
    pub bios_version: String,
    pub bios_date: String,
}

#[derive(Debug, Clone)]
pub struct StorageDrive {
    pub name: String,
    pub model: String,
    pub kind: String,
    pub total_bytes: u64,
    pub temp_c: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct NetInterfaceInfo {
    pub name: String,
    pub kind: String,
    pub state: String,
    pub mac: String,
    pub speed_mbps: Option<i32>,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct BatteryInfo {
    pub name: String,
    pub manufacturer: String,
    pub model: String,
    pub status: String,
    pub capacity_pct: u32,
    pub health_pct: Option<f32>,
    pub cycle_count: Option<u32>,
    pub power_watts: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct SensorReading {
    pub chip: String,
    pub label: String,
    pub value_c: f32,
    pub crit_c: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct FanReading {
    pub chip: String,
    pub label: String,
    pub rpm: u32,
}

pub struct GpuPollResult {
    pub gpus: Vec<GpuInfo>,
    pub proc_gpu_load: HashMap<u32, (f32, f32)>, // pid -> (sm_pct, mem_pct)
}

pub struct SystemTelemetry {
    // CPU
    pub total_cpu_percent: f32,
    pub per_core_cpu: Vec<f32>,
    pub cpu_model: String,
    #[allow(dead_code)]
    pub core_count: usize,
    pub cpu_details: CpuDetails,
    pub load_avg: (f32, f32, f32),

    // GPU
    pub gpus: Vec<GpuInfo>,

    // Motherboard / BIOS
    pub board: BoardInfo,

    // Memory
    pub mem_total: u64,
    pub mem_used: u64,
    pub mem_free: u64,
    pub mem_available: u64,
    pub mem_cached: u64,
    pub mem_buffers: u64,
    pub swap_total: u64,
    pub swap_used: u64,

    // Network & Disk I/O rates
    pub net_rx_rate: f32, // KB/s
    pub net_tx_rate: f32, // KB/s
    pub disk_read_rate: f32, // KB/s
    pub disk_write_rate: f32, // KB/s

    // Partitions & Physical Hardware
    pub partitions: Vec<DiskPartition>,
    pub physical_drives: Vec<StorageDrive>,
    pub net_interfaces: Vec<NetInterfaceInfo>,
    pub batteries: Vec<BatteryInfo>,
    pub audio_devices: Vec<AudioDevice>,
    pub sensors: Vec<SensorReading>,
    pub fans: Vec<FanReading>,
    pub proc_gpu_load: HashMap<u32, (f32, f32)>, // pid -> (gpu_sm_pct, gpu_mem_pct)

    // General & Environment
    pub uptime_secs: u64,
    pub os_name: String,
    pub kernel_release: String,
    pub hostname: String,
    pub desktop_env: String,
    pub display_server: String,

    // Rolling History (60 samples)
    pub cpu_history: VecDeque<f32>,
    pub cpu_freq_history: VecDeque<f32>,
    pub cpu_temp_history: VecDeque<f32>,
    pub hottest_temp_history: VecDeque<f32>,
    pub mem_history: VecDeque<f32>,
    pub net_rx_history: VecDeque<f32>,
    pub net_tx_history: VecDeque<f32>,
    pub disk_read_history: VecDeque<f32>,
    pub disk_write_history: VecDeque<f32>,
    pub gpu_histories: HashMap<String, GpuHistory>,

    // Internal previous counters & non-blocking GPU poller
    prev_cpu_times: (u64, u64), // (work, total)
    prev_per_core: Vec<(u64, u64)>,
    prev_net_bytes: (u64, u64), // (rx, tx)
    prev_disk_bytes: (u64, u64), // (read, write)
    prev_sample_time: Instant,
    last_gpu_poll: Instant,
    gpu_rx: Option<Receiver<GpuPollResult>>,
}

impl SystemTelemetry {
    pub fn new() -> Self {
        let cpu_details = read_cpu_details();
        let cpu_model = cpu_details.model.clone();
        let core_count = cpu_details.logical_threads;
        let (os_name, kernel_release, hostname, desktop_env, display_server) = read_host_info();
        let gpus = detect_gpus_initial();
        let mut gpu_histories = HashMap::new();
        for g in &gpus {
            gpu_histories.insert(g.slot.clone(), GpuHistory::new());
        }
        let board = read_board_info();
        let physical_drives = read_storage_drives();
        let net_interfaces = read_network_interfaces();
        let batteries = read_batteries();
        let audio_devices = read_audio_devices();
        let sensors = read_hwmon_sensors();
        let fans = read_hwmon_fans();

        Self {
            total_cpu_percent: 0.0,
            per_core_cpu: vec![0.0; core_count],
            cpu_model,
            core_count,
            cpu_details,
            load_avg: (0.0, 0.0, 0.0),

            gpus,
            board,

            mem_total: 1,
            mem_used: 0,
            mem_free: 0,
            mem_available: 0,
            mem_cached: 0,
            mem_buffers: 0,
            swap_total: 0,
            swap_used: 0,

            net_rx_rate: 0.0,
            net_tx_rate: 0.0,
            disk_read_rate: 0.0,
            disk_write_rate: 0.0,

            partitions: Vec::new(),
            physical_drives,
            net_interfaces,
            batteries,
            audio_devices,
            sensors,
            fans,
            proc_gpu_load: HashMap::new(),

            uptime_secs: 0,
            os_name,
            kernel_release,
            hostname,
            desktop_env,
            display_server,

            cpu_history: VecDeque::from(vec![0.0; 60]),
            cpu_freq_history: VecDeque::from(vec![0.0; 60]),
            cpu_temp_history: VecDeque::from(vec![0.0; 60]),
            hottest_temp_history: VecDeque::from(vec![0.0; 60]),
            mem_history: VecDeque::from(vec![0.0; 60]),
            net_rx_history: VecDeque::from(vec![0.0; 60]),
            net_tx_history: VecDeque::from(vec![0.0; 60]),
            disk_read_history: VecDeque::from(vec![0.0; 60]),
            disk_write_history: VecDeque::from(vec![0.0; 60]),
            gpu_histories,

            prev_cpu_times: (0, 0),
            prev_per_core: Vec::new(),
            prev_net_bytes: (0, 0),
            prev_disk_bytes: (0, 0),
            prev_sample_time: Instant::now(),
            last_gpu_poll: Instant::now() - std::time::Duration::from_secs(10),
            gpu_rx: None,
        }
    }

    pub fn refresh_hardware_inventory(&mut self) {
        self.cpu_details = read_cpu_details();
        self.cpu_model = self.cpu_details.model.clone();
        self.board = read_board_info();
        self.physical_drives = read_storage_drives();
        self.net_interfaces = read_network_interfaces();
        self.batteries = read_batteries();
        self.audio_devices = read_audio_devices();
        self.sensors = read_hwmon_sensors();
        self.fans = read_hwmon_fans();
        self.gpus = detect_gpus_initial();
        for g in &self.gpus {
            self.gpu_histories.entry(g.slot.clone()).or_insert_with(GpuHistory::new);
        }
        self.trigger_gpu_live_poll();
    }

    pub fn trigger_gpu_live_poll(&mut self) {
        if self.gpu_rx.is_some() {
            return;
        }
        let mut current_gpus = self.gpus.clone();
        let (tx, rx) = channel();
        self.gpu_rx = Some(rx);
        self.last_gpu_poll = Instant::now();

        thread::spawn(move || {
            let proc_gpu_load = refresh_gpu_live_metrics(&mut current_gpus);
            let _ = tx.send(GpuPollResult {
                gpus: current_gpus,
                proc_gpu_load,
            });
        });
    }

    pub fn refresh(&mut self) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.prev_sample_time).as_secs_f32().max(0.1);
        self.prev_sample_time = now;

        // 1. CPU stats from /proc/stat
        if let Ok(stat_content) = fs::read_to_string("/proc/stat") {
            let mut lines = stat_content.lines();
            if let Some(total_line) = lines.next() {
                let times = parse_cpu_times(total_line);
                if self.prev_cpu_times.1 > 0 {
                    let work_delta = times.0.saturating_sub(self.prev_cpu_times.0);
                    let total_delta = times.1.saturating_sub(self.prev_cpu_times.1);
                    if total_delta > 0 {
                        self.total_cpu_percent = (work_delta as f32 / total_delta as f32 * 100.0).clamp(0.0, 100.0);
                    }
                }
                self.prev_cpu_times = times;
            }

            // Per-core lines
            let mut core_idx = 0;
            for line in lines {
                if !line.starts_with("cpu") || line.starts_with("cpu ") {
                    break;
                }
                let times = parse_cpu_times(line);
                if core_idx >= self.prev_per_core.len() {
                    self.prev_per_core.push(times);
                    if core_idx >= self.per_core_cpu.len() {
                        self.per_core_cpu.push(0.0);
                    }
                } else {
                    let prev = self.prev_per_core[core_idx];
                    let work_delta = times.0.saturating_sub(prev.0);
                    let total_delta = times.1.saturating_sub(prev.1);
                    if total_delta > 0 {
                        let pct = (work_delta as f32 / total_delta as f32 * 100.0).clamp(0.0, 100.0);
                        self.per_core_cpu[core_idx] = pct;
                    }
                    self.prev_per_core[core_idx] = times;
                }
                core_idx += 1;
            }
        }

        // 2. Memory from /proc/meminfo
        if let Ok(mem_content) = fs::read_to_string("/proc/meminfo") {
            let mut map = HashMap::new();
            for line in mem_content.lines() {
                let mut parts = line.split_whitespace();
                if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                    let key = k.trim_end_matches(':');
                    if let Ok(val) = v.parse::<u64>() {
                        map.insert(key, val * 1024); // KB to Bytes
                    }
                }
            }

            self.mem_total = map.get("MemTotal").copied().unwrap_or(1);
            self.mem_free = map.get("MemFree").copied().unwrap_or(0);
            self.mem_available = map.get("MemAvailable").copied().unwrap_or(self.mem_free);
            self.mem_buffers = map.get("Buffers").copied().unwrap_or(0);
            self.mem_cached = map.get("Cached").copied().unwrap_or(0);
            self.mem_used = self.mem_total.saturating_sub(self.mem_available);

            self.swap_total = map.get("SwapTotal").copied().unwrap_or(0);
            let swap_free = map.get("SwapFree").copied().unwrap_or(0);
            self.swap_used = self.swap_total.saturating_sub(swap_free);
        }

        // 3. Load average
        if let Ok(load_content) = fs::read_to_string("/proc/loadavg") {
            let parts: Vec<&str> = load_content.split_whitespace().collect();
            if parts.len() >= 3 {
                let l1 = parts[0].parse::<f32>().unwrap_or(0.0);
                let l5 = parts[1].parse::<f32>().unwrap_or(0.0);
                let l15 = parts[2].parse::<f32>().unwrap_or(0.0);
                self.load_avg = (l1, l5, l15);
            }
        }

        // 4. Uptime
        if let Ok(uptime_content) = fs::read_to_string("/proc/uptime") {
            if let Some(first) = uptime_content.split_whitespace().next() {
                if let Ok(secs) = first.parse::<f64>() {
                    self.uptime_secs = secs as u64;
                }
            }
        }

        // 5. Network RX/TX from /proc/net/dev
        if let Ok(net_content) = fs::read_to_string("/proc/net/dev") {
            let mut total_rx = 0u64;
            let mut total_tx = 0u64;

            for line in net_content.lines().skip(2) {
                let mut parts = line.split_whitespace();
                if let (Some(_dev), Some(rx)) = (parts.next(), parts.next()) {
                    let rx_bytes = rx.parse::<u64>().unwrap_or(0);
                    let tx_bytes = parts.nth(6).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
                    total_rx += rx_bytes;
                    total_tx += tx_bytes;
                }
            }

            if self.prev_net_bytes.0 > 0 {
                let delta_rx = total_rx.saturating_sub(self.prev_net_bytes.0);
                let delta_tx = total_tx.saturating_sub(self.prev_net_bytes.1);
                self.net_rx_rate = (delta_rx as f32 / elapsed) / 1024.0; // KB/s
                self.net_tx_rate = (delta_tx as f32 / elapsed) / 1024.0; // KB/s
            }
            self.prev_net_bytes = (total_rx, total_tx);
        }

        // 6. Disk Read/Write rates from /proc/diskstats
        if let Ok(disk_content) = fs::read_to_string("/proc/diskstats") {
            let mut total_read_sectors = 0u64;
            let mut total_write_sectors = 0u64;

            for line in disk_content.lines() {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 10 {
                    let dev_name = parts[2];
                    if dev_name.starts_with("sd") || dev_name.starts_with("nvme") || dev_name.starts_with("vd") {
                        if !dev_name.chars().last().unwrap_or(' ').is_numeric() || dev_name.starts_with("nvme") && !dev_name.contains('p') {
                            let read_s = parts[5].parse::<u64>().unwrap_or(0);
                            let write_s = parts[9].parse::<u64>().unwrap_or(0);
                            total_read_sectors += read_s;
                            total_write_sectors += write_s;
                        }
                    }
                }
            }

            let read_bytes = total_read_sectors * 512;
            let write_bytes = total_write_sectors * 512;

            if self.prev_disk_bytes.0 > 0 {
                let delta_r = read_bytes.saturating_sub(self.prev_disk_bytes.0);
                let delta_w = write_bytes.saturating_sub(self.prev_disk_bytes.1);
                self.disk_read_rate = (delta_r as f32 / elapsed) / 1024.0;
                self.disk_write_rate = (delta_w as f32 / elapsed) / 1024.0;
            }
            self.prev_disk_bytes = (read_bytes, write_bytes);
        }

        // 7. Partitions & live hardware sensors
        self.partitions = read_partitions();
        self.cpu_details.cur_freq_mhz = read_live_cpu_freq_mhz();
        self.sensors = read_hwmon_sensors();
        self.fans = read_hwmon_fans();
        self.cpu_details.package_temp_c = extract_cpu_package_temp(&self.sensors);
        self.net_interfaces = read_network_interfaces();
        self.batteries = read_batteries();

        // Non-blocking GPU live poll every 1.5 seconds
        if self.last_gpu_poll.elapsed().as_secs_f32() >= 1.5 {
            self.trigger_gpu_live_poll();
        }

        // 8. Push to rolling history queues
        push_history(&mut self.cpu_history, self.total_cpu_percent);
        let cpu_ghz = self.cpu_details.cur_freq_mhz.unwrap_or(0.0) / 1000.0;
        push_history(&mut self.cpu_freq_history, cpu_ghz);
        let cpu_temp = self.cpu_details.package_temp_c.unwrap_or(0.0);
        push_history(&mut self.cpu_temp_history, cpu_temp);

        let hottest = self
            .sensors
            .iter()
            .map(|s| s.value_c)
            .chain(self.gpus.iter().filter_map(|g| g.temp_c))
            .fold(0.0_f32, f32::max);
        push_history(&mut self.hottest_temp_history, hottest);

        for gpu in &self.gpus {
            let hist = self
                .gpu_histories
                .entry(gpu.slot.clone())
                .or_insert_with(GpuHistory::new);
            push_history(&mut hist.util_history, gpu.utilization_pct.unwrap_or(0.0));
            push_history(&mut hist.vram_history, gpu.vram_used_mb.unwrap_or(0) as f32);
            push_history(&mut hist.temp_history, gpu.temp_c.unwrap_or(0.0));
            push_history(&mut hist.clock_history, gpu.clock_mhz.unwrap_or(0) as f32);
        }

        let mem_pct = (self.mem_used as f32 / self.mem_total as f32 * 100.0).clamp(0.0, 100.0);
        push_history(&mut self.mem_history, mem_pct);
        push_history(&mut self.net_rx_history, self.net_rx_rate);
        push_history(&mut self.net_tx_history, self.net_tx_rate);
        push_history(&mut self.disk_read_history, self.disk_read_rate);
        push_history(&mut self.disk_write_history, self.disk_write_rate);
    }

    pub fn poll_async(&mut self) {
        if let Some(ref rx) = self.gpu_rx {
            if let Ok(result) = rx.try_recv() {
                self.gpus = result.gpus;
                self.proc_gpu_load = result.proc_gpu_load;
                self.gpu_rx = None;
            }
        }
    }
}

pub struct TaskManager {
    pub tab: TaskManagerTab,
    pub telemetry: SystemTelemetry,
    pub processes: Vec<ProcessItem>,
    pub filtered_processes: Vec<usize>,
    pub selected_pid: Option<u32>,
    pub search_query: String,
    pub sort_by: ProcessSortBy,
    pub sort_ascending: bool,
    pub temp_fahrenheit: bool,
    pub hide_kernel_threads: bool,
    pub refresh_interval_secs: f32,
    pub startup_apps: StartupAppsState,
    pub services_state: ServicesState,
    pub sessions: Vec<UserSessionRow>,
    pub status_message: Option<(String, f32)>, // (message, timer)
    user_map: HashMap<u32, String>,
    last_refresh: Instant,
    last_session_poll: Instant,
    prev_proc_cpu: HashMap<u32, u64>,
    proc_heat_ema: HashMap<u32, f32>,
}

impl TaskManager {
    pub fn new() -> Self {
        let user_map = load_user_map();
        let telemetry = SystemTelemetry::new();

        Self {
            tab: TaskManagerTab::Summary,
            telemetry,
            processes: Vec::new(),
            filtered_processes: Vec::new(),
            selected_pid: None,
            search_query: String::new(),
            sort_by: ProcessSortBy::Cpu,
            sort_ascending: false,
            temp_fahrenheit: false,
            hide_kernel_threads: true,
            refresh_interval_secs: 1.0,
            startup_apps: StartupAppsState::new(),
            services_state: ServicesState::new(),
            sessions: read_active_sessions(),
            status_message: None,
            user_map,
            last_refresh: Instant::now() - std::time::Duration::from_secs(5),
            last_session_poll: Instant::now(),
            prev_proc_cpu: HashMap::new(),
            proc_heat_ema: HashMap::new(),
        }
    }

    pub fn update(&mut self, dt: f32) {
        if let Some((_, ref mut timer)) = self.status_message {
            *timer -= dt;
            if *timer <= 0.0 {
                self.status_message = None;
            }
        }
        if let Some((_, ref mut timer)) = self.startup_apps.status_msg {
            *timer -= dt;
            if *timer <= 0.0 {
                self.startup_apps.status_msg = None;
            }
        }
        if let Some((_, ref mut timer)) = self.services_state.status_msg {
            *timer -= dt;
            if *timer <= 0.0 {
                self.services_state.status_msg = None;
            }
        }

        self.telemetry.poll_async();

        // Refresh stats at configurable interval
        let interval = self.refresh_interval_secs.clamp(0.4, 5.0);
        if self.last_refresh.elapsed().as_secs_f32() >= interval {
            self.last_refresh = Instant::now();
            self.telemetry.refresh();
            self.refresh_processes();
            self.apply_process_filter_and_sort();
        }

        // Poll user sessions every 10s
        if self.last_session_poll.elapsed().as_secs_f32() >= 10.0 {
            self.last_session_poll = Instant::now();
            self.sessions = read_active_sessions();
        }
    }

    pub fn refresh_processes(&mut self) {
        let mem_total = self.telemetry.mem_total.max(1);
        let mut new_list = Vec::new();
        let mut active_pids = BTreeSet::new();

        if let Ok(entries) = fs::read_dir("/proc") {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                if let Ok(pid) = name_str.parse::<u32>() {
                    let proc_dir = entry.path();
                    if let Some(item) = read_process_item(pid, &proc_dir, &self.user_map, mem_total, &mut self.prev_proc_cpu) {
                        active_pids.insert(pid);
                        let prev_ema = self.proc_heat_ema.get(&pid).copied().unwrap_or(item.cpu_percent);
                        let new_ema = prev_ema * 0.65 + item.cpu_percent * 0.35;
                        self.proc_heat_ema.insert(pid, new_ema);
                        new_list.push(item);
                    }
                }
            }
        }

        self.proc_heat_ema.retain(|pid, _| active_pids.contains(pid));
        self.processes = new_list;
    }

    pub fn apply_process_filter_and_sort(&mut self) {
        let query = self.search_query.to_lowercase();
        self.filtered_processes.clear();

        for (idx, proc) in self.processes.iter().enumerate() {
            if self.hide_kernel_threads && (proc.ppid == 2 || proc.pid == 2 || proc.cmdline.is_empty()) {
                continue;
            }
            if !query.is_empty() {
                let pid_str = proc.pid.to_string();
                if !proc.name.to_lowercase().contains(&query)
                    && !proc.user.to_lowercase().contains(&query)
                    && !pid_str.contains(&query)
                    && !proc.cmdline.to_lowercase().contains(&query)
                {
                    continue;
                }
            }
            self.filtered_processes.push(idx);
        }

        let sort_by = self.sort_by;
        let ascending = self.sort_ascending;
        let procs = &self.processes;

        self.filtered_processes.sort_by(|&a, &b| {
            let pa = &procs[a];
            let pb = &procs[b];

            let ord = match sort_by {
                ProcessSortBy::Cpu => pa.cpu_percent.partial_cmp(&pb.cpu_percent).unwrap_or(std::cmp::Ordering::Equal),
                ProcessSortBy::Memory => pa.mem_bytes.cmp(&pb.mem_bytes),
                ProcessSortBy::Pid => pa.pid.cmp(&pb.pid),
                ProcessSortBy::Name => pa.name.to_lowercase().cmp(&pb.name.to_lowercase()),
                ProcessSortBy::User => pa.user.cmp(&pb.user),
                ProcessSortBy::Threads => pa.threads.cmp(&pb.threads),
            };

            if ascending {
                ord
            } else {
                ord.reverse()
            }
        });
    }

    pub fn send_signal_to_process(&mut self, pid: u32, signal: i32, sig_name: &str) {
        unsafe {
            if libc::kill(pid as i32, signal) == 0 {
                self.status_message = Some((
                    format!("✨ Sent {} to PID {} nya~", sig_name, pid),
                    4.0,
                ));
            } else {
                let err = std::io::Error::last_os_error();
                self.status_message = Some((
                    format!("⚠️ Failed to send signal to PID {}: {}", pid, err),
                    5.0,
                ));
            }
        }
        self.refresh_processes();
        self.apply_process_filter_and_sort();
    }

    pub fn set_process_priority(&mut self, pid: u32, nice_val: i32) {
        let clamped = nice_val.clamp(-20, 19);
        let res = unsafe { libc::setpriority(libc::PRIO_PROCESS, pid, clamped) };
        if res == 0 {
            self.status_message = Some((
                format!("✨ Set priority (nice) of PID {} to {}", pid, clamped),
                4.0,
            ));
        } else {
            let err = std::io::Error::last_os_error();
            self.status_message = Some((
                format!("⚠️ Failed setting priority of PID {}: {} (raising priority needs root)", pid, err),
                5.0,
            ));
        }
        self.refresh_processes();
        self.apply_process_filter_and_sort();
    }

    // ==========================================
    // MAIN NEKO MANAGER VIEW RENDERER
    // ==========================================
    pub fn render(&mut self, ui: &mut Ui, p: &AnimePalette, _total_time: f64, text_scale: f32) {
        let s = text_scale.clamp(0.75, 1.60);

        // 1. Neko Manager Sub-Navigation Bar (all sections from design spec!)
        ui.horizontal_wrapped(|ui| {
            let tabs = [
                (TaskManagerTab::Summary, "🏠 Summary"),
                (TaskManagerTab::Processes, "⚡ Processes"),
                (TaskManagerTab::Performance, "📈 Performance"),
                (TaskManagerTab::Thermals, "🌡️ Thermals"),
                (TaskManagerTab::StartupApps, "🚀 Startup"),
                (TaskManagerTab::Users, "👥 Users"),
                (TaskManagerTab::Details, "🔬 Details"),
                (TaskManagerTab::Services, "⚙️ Services"),
                (TaskManagerTab::Disks, "💾 Disks"),
                (TaskManagerTab::SystemInfo, "ℹ️ System Info"),
            ];

            for (tab, title) in tabs {
                let is_active = self.tab == tab;
                let btn = if is_active {
                    Button::new(RichText::new(title).color(Color32::BLACK).font(FontId::proportional(11.8 * s)).strong()).fill(p.accent_cyan)
                } else {
                    Button::new(RichText::new(title).color(p.text_primary).font(FontId::proportional(11.8 * s))).fill(p.bg_card)
                };

                if ui.add(btn).clicked() {
                    self.tab = tab;
                }
            }

            ui.separator();

            // Celsius / Fahrenheit toggle
            let unit_label = if self.temp_fahrenheit { "🌡️ °F" } else { "🌡️ °C" };
            if ui.button(RichText::new(unit_label).font(FontId::proportional(11.5 * s)))
                .on_hover_text("Switch temperature display between Celsius (°C) and Fahrenheit (°F)")
                .clicked()
            {
                self.temp_fahrenheit = !self.temp_fahrenheit;
            }

            // Toast / Signal Status Message
            if let Some((ref msg, _)) = self.status_message {
                ui.add_space(6.0);
                ui.label(RichText::new(msg).font(FontId::proportional(12.0 * s)).color(p.accent_pink).strong());
            }
        });

        ui.add_space(8.0);
        ui.separator();

        // 2. Render Selected Tab
        match self.tab {
            TaskManagerTab::Summary => self.render_summary_tab(ui, p, s),
            TaskManagerTab::Processes => self.render_processes_tab(ui, p, s),
            TaskManagerTab::Performance => self.render_performance_tab(ui, p, s),
            TaskManagerTab::Thermals => self.render_thermals_tab(ui, p, s),
            TaskManagerTab::StartupApps => self.startup_apps.render(ui, p, s),
            TaskManagerTab::Users => {
                if let Some((pid, sig, name)) = render_users_tab(
                    ui,
                    p,
                    s,
                    &self.processes,
                    &self.sessions,
                    self.telemetry.mem_total,
                ) {
                    self.send_signal_to_process(pid, sig, name);
                }
            }
            TaskManagerTab::Details => self.render_details_tab(ui, p, s),
            TaskManagerTab::Services => self.services_state.render(ui, p, s),
            TaskManagerTab::Disks => self.render_disks_tab(ui, p, s),
            TaskManagerTab::SystemInfo => self.render_system_info_tab(ui, p, s),
        }
    }

    fn render_summary_tab(&mut self, ui: &mut Ui, p: &AnimePalette, s: f32) {
        let use_f = self.temp_fahrenheit;
        let mut jump_to: Option<TaskManagerTab> = None;
        let mut quick_action: Option<(u32, i32, &'static str)> = None;

        ScrollArea::vertical().show(ui, |ui| {
            ui.label(
                RichText::new("🏠 SYSTEM OVERVIEW DASHBOARD // サマリー")
                    .font(FontId::proportional(15.5 * s))
                    .color(p.accent_cyan)
                    .strong(),
            );
            ui.colored_label(p.text_muted, "Click any resource card to jump straight to its detailed telemetry page.");
            ui.add_space(8.0);

            let mem_pct = (self.telemetry.mem_used as f32 / self.telemetry.mem_total.max(1) as f32 * 100.0).clamp(0.0, 100.0);
            let cpu_pct = self.telemetry.total_cpu_percent;
            let cpu_ghz = self.telemetry.cpu_details.cur_freq_mhz.unwrap_or(0.0) / 1000.0;
            let cpu_temp_str = self
                .telemetry
                .cpu_details
                .package_temp_c
                .map(|t| format_temp(t, use_f))
                .unwrap_or_else(|| "N/A".into());

            // Row 1: CPU, Memory, GPU
            ui.columns(3, |cols| {
                if render_summary_tile(
                    &mut cols[0],
                    p,
                    s,
                    "⚡ CPU",
                    &format!("{:.1}%", cpu_pct),
                    &format!("{:.2} GHz · {} Cores · {}", cpu_ghz, self.telemetry.cpu_details.logical_threads, cpu_temp_str),
                    &self.telemetry.cpu_history,
                    100.0,
                    p.accent_pink,
                ) {
                    jump_to = Some(TaskManagerTab::Performance);
                }

                if render_summary_tile(
                    &mut cols[1],
                    p,
                    s,
                    "🧠 MEMORY (RAM)",
                    &format!("{:.1}%", mem_pct),
                    &format!("{} / {} ({} Avail)", format_bytes(self.telemetry.mem_used), format_bytes(self.telemetry.mem_total), format_bytes(self.telemetry.mem_available)),
                    &self.telemetry.mem_history,
                    100.0,
                    p.accent_purple,
                ) {
                    jump_to = Some(TaskManagerTab::Performance);
                }

                if let Some(gpu) = self.telemetry.gpus.first() {
                    let g_pct = gpu.utilization_pct.unwrap_or(0.0);
                    let empty_q = VecDeque::from(vec![0.0; 60]);
                    let hist = self.telemetry.gpu_histories.get(&gpu.slot).map(|h| &h.util_history).unwrap_or(&empty_q);
                    let vram_str = match (gpu.vram_used_mb, gpu.vram_total_mb) {
                        (Some(u), Some(t)) => format!("{}/{} MB", u, t),
                        _ => gpu.driver.clone(),
                    };
                    let gt_str = gpu.temp_c.map(|t| format_temp(t, use_f)).unwrap_or_default();
                    if render_summary_tile(
                        &mut cols[2],
                        p,
                        s,
                        &format!("🎮 GPU ({})", shorten_gpu_name(&gpu.name)),
                        if gpu.utilization_pct.is_some() { format!("{:.0}%", g_pct) } else { gpu.clock_mhz.map(|c| format!("{} MHz", c)).unwrap_or_else(|| "OK".into()) }.as_str(),
                        &format!("{}  {}", vram_str, gt_str),
                        hist,
                        100.0,
                        p.accent_cyan,
                    ) {
                        jump_to = Some(TaskManagerTab::Performance);
                    }
                } else if render_summary_tile(
                    &mut cols[2],
                    p,
                    s,
                    "🎮 GPU",
                    "N/A",
                    "No DRM/PCI GPU detected",
                    &VecDeque::from(vec![0.0; 10]),
                    100.0,
                    p.accent_cyan,
                ) {
                    jump_to = Some(TaskManagerTab::SystemInfo);
                }
            });

            ui.add_space(8.0);

            // Row 2: Disk, Network, System
            ui.columns(3, |cols| {
                let d_max = self.telemetry.disk_read_history.iter().copied().fold(100.0_f32, f32::max);
                if render_summary_tile(
                    &mut cols[0],
                    p,
                    s,
                    "💾 DISK I/O",
                    &format!("{:.1} KB/s", self.telemetry.disk_read_rate + self.telemetry.disk_write_rate),
                    &format!("R: {:.1} KB/s  ·  W: {:.1} KB/s", self.telemetry.disk_read_rate, self.telemetry.disk_write_rate),
                    &self.telemetry.disk_read_history,
                    d_max,
                    p.accent_yellow,
                ) {
                    jump_to = Some(TaskManagerTab::Disks);
                }

                let n_max = self.telemetry.net_rx_history.iter().copied().fold(100.0_f32, f32::max);
                if render_summary_tile(
                    &mut cols[1],
                    p,
                    s,
                    "🌐 NETWORK",
                    &format!("↓ {:.1} KB/s", self.telemetry.net_rx_rate),
                    &format!("↑ {:.1} KB/s  ·  {} interfaces", self.telemetry.net_tx_rate, self.telemetry.net_interfaces.len()),
                    &self.telemetry.net_rx_history,
                    n_max,
                    p.accent_green,
                ) {
                    jump_to = Some(TaskManagerTab::Performance);
                }

                let hottest = self
                    .telemetry
                    .sensors
                    .iter()
                    .map(|sr| sr.value_c)
                    .chain(self.telemetry.gpus.iter().filter_map(|g| g.temp_c))
                    .fold(0.0_f32, f32::max);
                if render_summary_tile(
                    &mut cols[2],
                    p,
                    s,
                    "🖥️ SYSTEM & THERMALS",
                    &format_uptime(self.telemetry.uptime_secs),
                    &format!("Peak Temp: {} · Load: {:.2} · {}", format_temp(hottest, use_f), self.telemetry.load_avg.0, self.telemetry.hostname),
                    &self.telemetry.hottest_temp_history,
                    105.0,
                    if hottest >= 82.0 { p.accent_red } else { p.accent_purple },
                ) {
                    jump_to = Some(TaskManagerTab::Thermals);
                }
            });

            ui.add_space(12.0);

            // Top CPU & Top Memory Consumers
            let mut by_cpu: Vec<&ProcessItem> = self.processes.iter().collect();
            by_cpu.sort_by(|a, b| b.cpu_percent.partial_cmp(&a.cpu_percent).unwrap_or(std::cmp::Ordering::Equal));
            let mut by_mem: Vec<&ProcessItem> = self.processes.iter().collect();
            by_mem.sort_by(|a, b| b.mem_bytes.cmp(&a.mem_bytes));

            ui.columns(2, |cols| {
                render_hardware_section(&mut cols[0], p, s, "🔥 Top CPU Consumers", p.accent_pink, |ui| {
                    for pr in by_cpu.iter().take(6) {
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(p.accent_cyan, RichText::new(format!("{:>6}", pr.pid)).font(FontId::monospace(11.0 * s)));
                            ui.label(RichText::new(&pr.name).font(FontId::proportional(12.5 * s)).color(p.text_primary).strong());
                            ui.colored_label(p.accent_pink, format!("{:.1}% CPU", pr.cpu_percent));
                            if ui.small_button("🛑").on_hover_text("End task (SIGTERM)").clicked() {
                                quick_action = Some((pr.pid, 15, "SIGTERM (15)"));
                            }
                        });
                    }
                    if ui.button("View All Processes →").clicked() {
                        jump_to = Some(TaskManagerTab::Processes);
                    }
                });

                render_hardware_section(&mut cols[1], p, s, "🧠 Top Memory Consumers", p.accent_purple, |ui| {
                    for pr in by_mem.iter().take(6) {
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(p.accent_cyan, RichText::new(format!("{:>6}", pr.pid)).font(FontId::monospace(11.0 * s)));
                            ui.label(RichText::new(&pr.name).font(FontId::proportional(12.5 * s)).color(p.text_primary).strong());
                            ui.colored_label(p.accent_purple, format!("{} ({:.1}%)", format_bytes(pr.mem_bytes), pr.mem_percent));
                            if ui.small_button("🛑").on_hover_text("End task (SIGTERM)").clicked() {
                                quick_action = Some((pr.pid, 15, "SIGTERM (15)"));
                            }
                        });
                    }
                    if ui.button("Open Details Table →").clicked() {
                        jump_to = Some(TaskManagerTab::Details);
                    }
                });
            });
        });

        if let Some(tab) = jump_to {
            self.tab = tab;
        }
        if let Some((pid, sig, sig_name)) = quick_action {
            self.send_signal_to_process(pid, sig, sig_name);
        }
    }

    fn render_details_tab(&mut self, ui: &mut Ui, p: &AnimePalette, s: f32) {
        let mut action_sig: Option<(u32, i32, &'static str)> = None;
        let mut action_nice: Option<(u32, i32)> = None;

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("🔬 Advanced Process Details").font(FontId::proportional(15.0 * s)).color(p.accent_cyan).strong());
            ui.separator();
            let resp = ui.add(TextEdit::singleline(&mut self.search_query).hint_text("Filter name, PID, user, path...").desired_width(200.0));
            if resp.changed() {
                self.apply_process_filter_and_sort();
            }
            if ui.checkbox(&mut self.hide_kernel_threads, "Hide Kernel Threads").changed() {
                self.apply_process_filter_and_sort();
            }
        });

        ui.add_space(6.0);

        ScrollArea::vertical().show(ui, |ui| {
            for &idx in self.filtered_processes.iter().take(120) {
                let Some(pr) = self.processes.get(idx) else {
                    continue;
                };
                let exe_path = fs::read_link(format!("/proc/{}/exe", pr.pid))
                    .map(|pb| pb.to_string_lossy().to_string())
                    .unwrap_or_else(|_| "(kernel / permission denied)".into());

                egui::Frame::none()
                    .fill(p.bg_card)
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgba_premultiplied(p.accent_purple.r(), p.accent_purple.g(), p.accent_purple.b(), 55)))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(p.accent_cyan, RichText::new(format!("PID {:>6}", pr.pid)).font(FontId::monospace(11.0 * s)).strong());
                            ui.colored_label(p.text_muted, RichText::new(format!("PPID {:>5}", pr.ppid)).font(FontId::monospace(10.5 * s)));
                            ui.label(RichText::new(&pr.name).font(FontId::proportional(13.0 * s)).color(p.text_primary).strong());
                            ui.colored_label(p.accent_yellow, &pr.user);
                            ui.colored_label(pr.state.color(p), pr.state.badge());
                            ui.colored_label(p.accent_green, format!("CPU {:.1}%", pr.cpu_percent));
                            ui.colored_label(p.accent_purple, format!("RAM {}", format_bytes(pr.mem_bytes)));
                            ui.colored_label(p.text_muted, format!("Nice: {} | Thr: {}", pr.nice, pr.threads));

                            ui.separator();
                            if ui.small_button("Nice +5").on_hover_text("Lower priority").clicked() {
                                action_nice = Some((pr.pid, pr.nice + 5));
                            }
                            if ui.small_button("Nice 0").on_hover_text("Normal priority").clicked() {
                                action_nice = Some((pr.pid, 0));
                            }
                            if ui.small_button("⏸").on_hover_text("Pause (SIGSTOP)").clicked() {
                                action_sig = Some((pr.pid, 19, "SIGSTOP (19)"));
                            }
                            if ui.small_button("▶").on_hover_text("Resume (SIGCONT)").clicked() {
                                action_sig = Some((pr.pid, 18, "SIGCONT (18)"));
                            }
                            if ui.small_button("🛑").on_hover_text("End Task (SIGTERM)").clicked() {
                                action_sig = Some((pr.pid, 15, "SIGTERM (15)"));
                            }
                            if ui.small_button("🔥").on_hover_text("Force Kill (SIGKILL)").clicked() {
                                action_sig = Some((pr.pid, 9, "SIGKILL (9)"));
                            }
                        });
                        ui.colored_label(p.text_muted, RichText::new(format!("Path: {}", exe_path)).font(FontId::monospace(10.5 * s)));
                    });
                ui.add_space(4.0);
            }
        });

        if let Some((pid, sig, name)) = action_sig {
            self.send_signal_to_process(pid, sig, name);
        }
        if let Some((pid, nice)) = action_nice {
            self.set_process_priority(pid, nice);
        }
    }

    fn render_processes_tab(&mut self, ui: &mut Ui, p: &AnimePalette, s: f32) {
        // A) Process Controls & Search Toolbar
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("🔍 Search Process:").color(p.accent_pink).strong());
            let resp = ui.add(TextEdit::singleline(&mut self.search_query).hint_text("Name, PID, user, cmdline...").desired_width(220.0));
            if resp.changed() {
                self.apply_process_filter_and_sort();
            }

            if !self.search_query.is_empty() {
                if ui.button("✖ Clear").clicked() {
                    self.search_query.clear();
                    self.apply_process_filter_and_sort();
                }
            }

            if ui.checkbox(&mut self.hide_kernel_threads, "Hide Kernel Threads").changed() {
                self.apply_process_filter_and_sort();
            }

            ui.separator();

            ui.label(format!("Showing: {} / {} processes", self.filtered_processes.len(), self.processes.len()));

            // Action buttons if a PID is selected
            if let Some(pid) = self.selected_pid {
                ui.separator();
                ui.colored_label(p.accent_yellow, format!("Selected: PID {}", pid));

                if ui.button("🛑 Terminate (SIGTERM)").clicked() {
                    self.send_signal_to_process(pid, 15, "SIGTERM (15)");
                }
                if ui.button("🔥 Kill (SIGKILL)").clicked() {
                    self.send_signal_to_process(pid, 9, "SIGKILL (9)");
                }
                if ui.button("⏸ Pause").clicked() {
                    self.send_signal_to_process(pid, 19, "SIGSTOP (19)");
                }
                if ui.button("▶ Resume").clicked() {
                    self.send_signal_to_process(pid, 18, "SIGCONT (18)");
                }
            }
        });

        ui.add_space(6.0);

        // Scaled column widths so text size scaling doesn't overlap columns
        let col_scale = s.max(1.0);
        let w_pid = 65.0 * col_scale;
        let w_name = 180.0 * col_scale;
        let w_user = 90.0 * col_scale;
        let w_cpu = 80.0 * col_scale;
        let w_mem = 115.0 * col_scale;
        let w_thr = 65.0 * col_scale;

        // B) Sortable Column Headers
        ui.horizontal(|ui| {
            let headers = [
                (ProcessSortBy::Pid, "PID", w_pid),
                (ProcessSortBy::Name, "Process Name", w_name),
                (ProcessSortBy::User, "User", w_user),
                (ProcessSortBy::Cpu, "CPU %", w_cpu),
                (ProcessSortBy::Memory, "Memory (RSS)", w_mem),
                (ProcessSortBy::Threads, "Threads", w_thr),
            ];

            for (sort_kind, title, width) in headers {
                let is_sorted = self.sort_by == sort_kind;
                let arrow = if is_sorted {
                    if self.sort_ascending { " 🔼" } else { " 🔽" }
                } else {
                    ""
                };
                let label_text = format!("{}{}", title, arrow);
                let color = if is_sorted { p.accent_pink } else { p.accent_purple };

                let resp = ui.add_sized([width, 22.0 * s], egui::Button::new(RichText::new(label_text).color(color).font(FontId::proportional(12.0 * s))));
                if resp.clicked() {
                    if is_sorted {
                        self.sort_ascending = !self.sort_ascending;
                    } else {
                        self.sort_by = sort_kind;
                        self.sort_ascending = false;
                    }
                    self.apply_process_filter_and_sort();
                }
            }

            ui.colored_label(p.accent_green, "State");
        });

        ui.separator();

        // C) Virtualized Process List Table
        let row_height = 24.0 * s;
        let num_rows = self.filtered_processes.len();
        let mut clicked_pid: Option<u32> = None;
        let mut ctx_action_sig: Option<(u32, i32, &'static str)> = None;
        let mut ctx_action_nice: Option<(u32, i32)> = None;
        let mut ctx_copy: Option<String> = None;

        ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show_rows(ui, row_height, num_rows, |ui, row_range| {
                for row_idx in row_range {
                    let proc_idx = self.filtered_processes[row_idx];
                    if let Some(proc) = self.processes.get(proc_idx) {
                        let is_selected = self.selected_pid == Some(proc.pid);
                        let bg_tint = if is_selected {
                            Color32::from_rgba_premultiplied(p.accent_pink.r(), p.accent_pink.g(), p.accent_pink.b(), 65)
                        } else if proc.cpu_percent > 30.0 {
                            Color32::from_rgba_premultiplied(255, 100, 60, 25)
                        } else {
                            Color32::TRANSPARENT
                        };

                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_height), Sense::click());
                        if resp.clicked() {
                            clicked_pid = Some(proc.pid);
                        }
                        let pid_val = proc.pid;
                        let name_val = proc.name.clone();
                        let info_str = format!("{} (PID {}) | User: {} | CPU: {:.1}% | RAM: {} | Cmd: {}", proc.name, proc.pid, proc.user, proc.cpu_percent, format_bytes(proc.mem_bytes), proc.cmdline);
                        resp.context_menu(|ui| {
                            ui.label(RichText::new(format!("⚡ {} (PID {})", name_val, pid_val)).color(p.accent_pink).strong());
                            ui.separator();
                            if ui.button("🛑 End Task (SIGTERM)").clicked() {
                                ctx_action_sig = Some((pid_val, 15, "SIGTERM (15)"));
                                ui.close_menu();
                            }
                            if ui.button("🔥 Force Kill (SIGKILL)").clicked() {
                                ctx_action_sig = Some((pid_val, 9, "SIGKILL (9)"));
                                ui.close_menu();
                            }
                            if ui.button("⏸ Pause (SIGSTOP)").clicked() {
                                ctx_action_sig = Some((pid_val, 19, "SIGSTOP (19)"));
                                ui.close_menu();
                            }
                            if ui.button("▶ Resume (SIGCONT)").clicked() {
                                ctx_action_sig = Some((pid_val, 18, "SIGCONT (18)"));
                                ui.close_menu();
                            }
                            ui.separator();
                            ui.menu_button("🎚️ Set Priority (nice)", |ui| {
                                for (lbl, nice) in [("High (-5)", -5), ("Normal (0)", 0), ("Below Normal (+5)", 5), ("Low (+10)", 10), ("Idle (+19)", 19)] {
                                    if ui.button(lbl).clicked() {
                                        ctx_action_nice = Some((pid_val, nice));
                                        ui.close_menu();
                                    }
                                }
                            });
                            if ui.button("📋 Copy Process Info").clicked() {
                                ctx_copy = Some(info_str.clone());
                                ui.close_menu();
                            }
                        });

                        let painter = ui.painter_at(rect);
                        if bg_tint != Color32::TRANSPARENT {
                            painter.rect_filled(rect, Rounding::same(4.0), bg_tint);
                        }
                        if is_selected {
                            painter.rect_stroke(rect, Rounding::same(4.0), Stroke::new(1.0_f32, p.accent_pink));
                        }

                        let y = rect.center().y;
                        let x_pid = rect.left() + 6.0;
                        let x_name = x_pid + w_pid + 4.0;
                        let x_user = x_name + w_name + 4.0;
                        let x_cpu = x_user + w_user + 4.0;
                        let x_mem = x_cpu + w_cpu + 4.0;
                        let x_thr = x_mem + w_mem + 4.0;
                        let x_state = x_thr + w_thr + 4.0;

                        // 1. PID
                        painter.text(Pos2::new(x_pid, y), Align2::LEFT_CENTER, proc.pid.to_string(), FontId::monospace(11.5 * s), p.accent_cyan);

                        // 2. Name
                        let disp_name = if proc.name.len() > 22 {
                            format!("{}...", &proc.name[..19])
                        } else {
                            proc.name.clone()
                        };
                        painter.text(Pos2::new(x_name, y), Align2::LEFT_CENTER, disp_name, FontId::proportional(12.0 * s), p.text_primary);

                        // 3. User
                        painter.text(Pos2::new(x_user, y), Align2::LEFT_CENTER, &proc.user, FontId::proportional(11.5 * s), p.accent_yellow);

                        // 4. CPU %
                        let cpu_color = if proc.cpu_percent > 50.0 {
                            p.accent_red
                        } else if proc.cpu_percent > 15.0 {
                            p.accent_yellow
                        } else {
                            p.accent_green
                        };
                        painter.text(Pos2::new(x_cpu, y), Align2::LEFT_CENTER, format!("{:>5.1}%", proc.cpu_percent), FontId::monospace(11.5 * s), cpu_color);

                        // 5. Memory RSS
                        let mem_str = format!("{:<9} ({:.1}%)", format_bytes(proc.mem_bytes), proc.mem_percent);
                        painter.text(Pos2::new(x_mem, y), Align2::LEFT_CENTER, mem_str, FontId::monospace(11.0 * s), p.text_primary);

                        // 6. Threads
                        painter.text(Pos2::new(x_thr, y), Align2::LEFT_CENTER, proc.threads.to_string(), FontId::monospace(11.0 * s), p.text_muted);

                        // 7. State Badge
                        let state_badge = proc.state.badge();
                        let state_col = proc.state.color(p);
                        painter.text(Pos2::new(x_state, y), Align2::LEFT_CENTER, state_badge, FontId::proportional(11.0 * s), state_col);
                    }
                }
            });

        if let Some(pid) = clicked_pid {
            if self.selected_pid == Some(pid) {
                self.selected_pid = None; // toggle deselect
            } else {
                self.selected_pid = Some(pid);
            }
        }
        if let Some((pid, sig, sig_name)) = ctx_action_sig {
            self.send_signal_to_process(pid, sig, sig_name);
        }
        if let Some((pid, nice)) = ctx_action_nice {
            self.set_process_priority(pid, nice);
        }
        if let Some(text) = ctx_copy {
            ui.output_mut(|o| o.copied_text = text);
            self.status_message = Some(("📋 Copied process info to clipboard!".into(), 3.0));
        }
    }

    fn render_performance_tab(&mut self, ui: &mut Ui, p: &AnimePalette, s: f32) {
        let use_f = self.temp_fahrenheit;
        ScrollArea::vertical().show(ui, |ui| {
            // A) Summary Cards (Top Row)
            ui.horizontal_wrapped(|ui| {
                let mem_pct = (self.telemetry.mem_used as f32 / self.telemetry.mem_total as f32 * 100.0).clamp(0.0, 100.0);
                let swap_pct = if self.telemetry.swap_total > 0 {
                    (self.telemetry.swap_used as f32 / self.telemetry.swap_total as f32 * 100.0).clamp(0.0, 100.0)
                } else {
                    0.0
                };

                render_stat_card(ui, p, s, "⚡ CPU Total", &format!("{:.1}%", self.telemetry.total_cpu_percent), p.accent_pink);
                if let Some(mhz) = self.telemetry.cpu_details.cur_freq_mhz {
                    render_stat_card(ui, p, s, "🕒 CPU Clock", &format!("{:.2} GHz", mhz / 1000.0), p.accent_cyan);
                }
                if let Some(temp) = self.telemetry.cpu_details.package_temp_c {
                    let t_col = if temp > 85.0 { p.accent_red } else if temp > 70.0 { p.accent_yellow } else { p.accent_green };
                    render_stat_card(ui, p, s, "🌡️ CPU Temp", &format_temp(temp, use_f), t_col);
                }
                render_stat_card(ui, p, s, "🧠 RAM Used", &format!("{:.1}% ({})", mem_pct, format_bytes(self.telemetry.mem_used)), p.accent_purple);
                render_stat_card(ui, p, s, "🔄 Swap", &format!("{:.1}% ({})", swap_pct, format_bytes(self.telemetry.swap_used)), p.accent_cyan);
                render_stat_card(ui, p, s, "🌐 Net RX / TX", &format!("{:.1} / {:.1} KB/s", self.telemetry.net_rx_rate, self.telemetry.net_tx_rate), p.accent_green);
                render_stat_card(ui, p, s, "💾 Disk R / W", &format!("{:.1} / {:.1} KB/s", self.telemetry.disk_read_rate, self.telemetry.disk_write_rate), p.accent_yellow);

                for gpu in &self.telemetry.gpus {
                    let short_name = shorten_gpu_name(&gpu.name);
                    let mut val_parts = Vec::new();
                    if let Some(u) = gpu.utilization_pct {
                        val_parts.push(format!("{:.0}%", u));
                    }
                    if let (Some(used), Some(tot)) = (gpu.vram_used_mb, gpu.vram_total_mb) {
                        val_parts.push(format!("{}/{} MB", used, tot));
                    }
                    if let Some(t) = gpu.temp_c {
                        val_parts.push(format_temp(t, use_f));
                    }
                    let summary = if val_parts.is_empty() {
                        gpu.clock_mhz.map(|c| format!("{} MHz", c)).unwrap_or_else(|| gpu.driver.clone())
                    } else {
                        val_parts.join(" | ")
                    };
                    render_stat_card(ui, p, s, &format!("🎮 {}", short_name), &summary, p.accent_pink);
                }
            });

            ui.add_space(12.0);
            let graph_height = 120.0 * s.max(1.0);

            // B) CPU Telemetry Graphs Section
            ui.label(RichText::new("⚡ CPU Telemetry Graphs (60s)").font(FontId::proportional(14.5 * s)).color(p.accent_pink).strong());
            ui.add_space(4.0);
            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    render_sparkline_graph(
                        ui,
                        p,
                        s,
                        "📈 CPU Total Utilization (%)",
                        &format!("{:.1}%", self.telemetry.total_cpu_percent),
                        &self.telemetry.cpu_history,
                        100.0,
                        p.accent_pink,
                        graph_height,
                    );
                });

                cols[1].vertical(|ui| {
                    let cur_ghz = self.telemetry.cpu_details.cur_freq_mhz.unwrap_or(0.0) / 1000.0;
                    let max_ghz = (self.telemetry.cpu_details.max_freq_mhz.unwrap_or(5000.0) / 1000.0).max(2.0);
                    render_sparkline_graph(
                        ui,
                        p,
                        s,
                        "🕒 CPU Average Clock Speed (GHz)",
                        &format!("{:.2} GHz", cur_ghz),
                        &self.telemetry.cpu_freq_history,
                        max_ghz,
                        p.accent_cyan,
                        graph_height,
                    );
                });
            });

            if let Some(cpu_temp) = self.telemetry.cpu_details.package_temp_c {
                ui.add_space(8.0);
                let t_col = if cpu_temp > 85.0 { p.accent_red } else if cpu_temp > 70.0 { p.accent_yellow } else { p.accent_green };
                let temp_vals: VecDeque<f32> = if use_f {
                    self.telemetry.cpu_temp_history.iter().map(|c| c * 9.0 / 5.0 + 32.0).collect()
                } else {
                    self.telemetry.cpu_temp_history.clone()
                };
                render_sparkline_graph(
                    ui,
                    p,
                    s,
                    "🌡️ CPU Package Temperature History (60s)",
                    &format_temp(cpu_temp, use_f),
                    &temp_vals,
                    if use_f { 220.0 } else { 105.0 },
                    t_col,
                    graph_height * 0.9,
                );
            }

            // C) GPU Telemetry Graphs Section (per detected GPU)
            if !self.telemetry.gpus.is_empty() {
                ui.add_space(12.0);
                ui.label(RichText::new("🎮 GPU Graphics Telemetry Graphs (60s)").font(FontId::proportional(14.5 * s)).color(p.accent_cyan).strong());
                ui.add_space(4.0);

                for (idx, gpu) in self.telemetry.gpus.iter().enumerate() {
                    let short = shorten_gpu_name(&gpu.name);
                    let hist = self.telemetry.gpu_histories.get(&gpu.slot);
                    let drv_ver = gpu.driver_version.as_deref().unwrap_or("active");

                    egui::Frame::none()
                        .fill(Color32::from_rgba_premultiplied(p.bg_card.r(), p.bg_card.g(), p.bg_card.b(), 140))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_premultiplied(p.accent_cyan.r(), p.accent_cyan.g(), p.accent_cyan.b(), 55)))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("🎮 GPU #{}: {} [{} {}]", idx, gpu.name, gpu.driver, drv_ver))
                                    .font(FontId::proportional(13.0 * s))
                                    .color(p.accent_cyan)
                                    .strong(),
                            );
                            ui.add_space(4.0);

                            let empty_q = VecDeque::from(vec![0.0; 60]);
                            let util_q = hist.map(|h| &h.util_history).unwrap_or(&empty_q);
                            let vram_q = hist.map(|h| &h.vram_history).unwrap_or(&empty_q);
                            let temp_q = hist.map(|h| &h.temp_history).unwrap_or(&empty_q);
                            let clk_q = hist.map(|h| &h.clock_history).unwrap_or(&empty_q);

                            let has_util = gpu.utilization_pct.is_some();
                            let has_vram = gpu.vram_total_mb.is_some();
                            let has_temp = gpu.temp_c.is_some();
                            let has_clk = gpu.clock_mhz.is_some();

                            ui.columns(2, |cols| {
                                cols[0].vertical(|ui| {
                                    if has_util {
                                        render_sparkline_graph(
                                            ui,
                                            p,
                                            s,
                                            &format!("⚡ {} Load (%)", short),
                                            &format!("{:.0}%", gpu.utilization_pct.unwrap_or(0.0)),
                                            util_q,
                                            100.0,
                                            p.accent_pink,
                                            graph_height,
                                        );
                                    } else if has_clk {
                                        let clk_max = (gpu.clock_max_mhz.unwrap_or(2000) as f32).max(500.0);
                                        render_sparkline_graph(
                                            ui,
                                            p,
                                            s,
                                            &format!("🕒 {} Core Clock (MHz)", short),
                                            &format!("{} MHz", gpu.clock_mhz.unwrap_or(0)),
                                            clk_q,
                                            clk_max,
                                            p.accent_cyan,
                                            graph_height,
                                        );
                                    } else {
                                        render_sparkline_graph(
                                            ui,
                                            p,
                                            s,
                                            &format!("🎮 {} Active Status", short),
                                            &gpu.driver,
                                            util_q,
                                            100.0,
                                            p.accent_cyan,
                                            graph_height,
                                        );
                                    }

                                    if has_temp {
                                        ui.add_space(6.0);
                                        let gt = gpu.temp_c.unwrap_or(0.0);
                                        let t_col = if gt > 83.0 { p.accent_red } else if gt > 70.0 { p.accent_yellow } else { p.accent_green };
                                        let gtemp_vals: VecDeque<f32> = if use_f {
                                            temp_q.iter().map(|c| c * 9.0 / 5.0 + 32.0).collect()
                                        } else {
                                            temp_q.clone()
                                        };
                                        render_sparkline_graph(
                                            ui,
                                            p,
                                            s,
                                            &format!("🌡️ {} Temperature", short),
                                            &format_temp(gt, use_f),
                                            &gtemp_vals,
                                            if use_f { 220.0 } else { 100.0 },
                                            t_col,
                                            graph_height,
                                        );
                                    }
                                });

                                cols[1].vertical(|ui| {
                                    if has_vram {
                                        let tot_mb = gpu.vram_total_mb.unwrap_or(1).max(1) as f32;
                                        let used_mb = gpu.vram_used_mb.unwrap_or(0);
                                        render_sparkline_graph(
                                            ui,
                                            p,
                                            s,
                                            &format!("🎞️ {} VRAM Usage", short),
                                            &format!("{} / {} MB", used_mb, tot_mb as u64),
                                            vram_q,
                                            tot_mb,
                                            p.accent_purple,
                                            graph_height,
                                        );
                                    }

                                    if has_util && has_clk {
                                        if has_vram {
                                            ui.add_space(6.0);
                                        }
                                        let clk_max = clk_q.iter().copied().fold(gpu.clock_max_mhz.unwrap_or(2500) as f32, f32::max).max(500.0);
                                        render_sparkline_graph(
                                            ui,
                                            p,
                                            s,
                                            &format!("🕒 {} Core Clock (MHz)", short),
                                            &format!("{} MHz", gpu.clock_mhz.unwrap_or(0)),
                                            clk_q,
                                            clk_max,
                                            p.accent_yellow,
                                            graph_height,
                                        );
                                    }
                                });
                            });
                        });
                    ui.add_space(6.0);
                }
            }

            ui.add_space(8.0);

            // D) Memory, Network & Disk I/O Graphs
            ui.label(RichText::new("🧠 Memory, 🌐 Network & 💾 Disk I/O Graphs (60s)").font(FontId::proportional(14.5 * s)).color(p.accent_purple).strong());
            ui.add_space(4.0);

            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    let mem_pct = (self.telemetry.mem_used as f32 / self.telemetry.mem_total as f32 * 100.0).clamp(0.0, 100.0);
                    render_sparkline_graph(
                        ui,
                        p,
                        s,
                        "🧠 Memory Usage History (60s)",
                        &format!("{:.1}% ({} / {})", mem_pct, format_bytes(self.telemetry.mem_used), format_bytes(self.telemetry.mem_total)),
                        &self.telemetry.mem_history,
                        100.0,
                        p.accent_purple,
                        graph_height,
                    );

                    ui.add_space(8.0);

                    let net_rx_max = self.telemetry.net_rx_history.iter().copied().fold(100.0_f32, f32::max);
                    render_sparkline_graph(
                        ui,
                        p,
                        s,
                        "🌐 Network Download RX (KB/s)",
                        &format!("{:.1} KB/s", self.telemetry.net_rx_rate),
                        &self.telemetry.net_rx_history,
                        net_rx_max,
                        p.accent_green,
                        graph_height,
                    );

                    ui.add_space(8.0);

                    let disk_r_max = self.telemetry.disk_read_history.iter().copied().fold(100.0_f32, f32::max);
                    render_sparkline_graph(
                        ui,
                        p,
                        s,
                        "📖 Disk Read Throughput (KB/s)",
                        &format!("{:.1} KB/s", self.telemetry.disk_read_rate),
                        &self.telemetry.disk_read_history,
                        disk_r_max,
                        p.accent_cyan,
                        graph_height,
                    );
                });

                cols[1].vertical(|ui| {
                    let net_tx_max = self.telemetry.net_tx_history.iter().copied().fold(100.0_f32, f32::max);
                    render_sparkline_graph(
                        ui,
                        p,
                        s,
                        "🌐 Network Upload TX (KB/s)",
                        &format!("{:.1} KB/s", self.telemetry.net_tx_rate),
                        &self.telemetry.net_tx_history,
                        net_tx_max,
                        p.accent_yellow,
                        graph_height,
                    );

                    ui.add_space(8.0);

                    let disk_w_max = self.telemetry.disk_write_history.iter().copied().fold(100.0_f32, f32::max);
                    render_sparkline_graph(
                        ui,
                        p,
                        s,
                        "✍ Disk Write Throughput (KB/s)",
                        &format!("{:.1} KB/s", self.telemetry.disk_write_rate),
                        &self.telemetry.disk_write_history,
                        disk_w_max,
                        p.accent_pink,
                        graph_height,
                    );
                });
            });

            ui.add_space(12.0);

            // E) Per-Core CPU Gauges
            ui.label(RichText::new("⚡ Per-Core Logical Processor Utilization").font(FontId::proportional(14.0 * s)).color(p.accent_cyan).strong());
            ui.add_space(4.0);

            let core_count = self.telemetry.per_core_cpu.len();
            let columns_count = core_count.min(6).max(2);

            ui.columns(columns_count, |cols| {
                for (i, &usage) in self.telemetry.per_core_cpu.iter().enumerate() {
                    let col_idx = i % columns_count;
                    cols[col_idx].vertical(|ui| {
                        let bar_color = if usage > 75.0 {
                            p.accent_red
                        } else if usage > 35.0 {
                            p.accent_yellow
                        } else {
                            p.accent_green
                        };

                        ui.horizontal(|ui| {
                            ui.label(format!("Core {:>2}:", i));
                            ui.colored_label(bar_color, format!("{:>5.1}%", usage));
                        });
                        ui.add(ProgressBar::new(usage / 100.0).fill(bar_color).desired_height(6.0));
                    });
                }
            });
        });
    }

    fn render_thermals_tab(&mut self, ui: &mut Ui, p: &AnimePalette, s: f32) {
        let use_f = self.temp_fahrenheit;
        ScrollArea::vertical().show(ui, |ui| {
            // 1. Overall Thermal Health Banner
            let hottest_c = self
                .telemetry
                .sensors
                .iter()
                .map(|sr| sr.value_c)
                .chain(self.telemetry.gpus.iter().filter_map(|g| g.temp_c))
                .fold(0.0_f32, f32::max);

            let (status_badge, status_color, masc_advice) = if hottest_c >= 85.0 {
                (
                    "💥 CRITICAL HEAT ALERT",
                    p.accent_red,
                    "🔥 Your system is running VERY hot! Check the Heatup Culprits list below and pause/terminate heavy processes!",
                )
            } else if hottest_c >= 72.0 {
                (
                    "🔥 HEATING UP",
                    p.accent_yellow,
                    "🌡️ Elevated temperatures detected! Active workloads below are pushing CPU/GPU heat.",
                )
            } else if hottest_c >= 55.0 {
                (
                    "🌤️ WARM & ACTIVE",
                    p.accent_cyan,
                    "⚡ Normal active workload temperatures. Cooling fans and airflow look healthy!",
                )
            } else {
                (
                    "❄️ COOL & QUIET",
                    p.accent_green,
                    "🌸 (✿◠‿◠) Everything is running cool and breezy nya~",
                )
            };

            egui::Frame::none()
                .fill(p.bg_card)
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::symmetric(14.0, 10.0))
                .stroke(Stroke::new(1.5_f32, status_color))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(status_badge).font(FontId::proportional(15.5 * s)).color(status_color).strong());
                        ui.separator();
                        ui.label(RichText::new(format!("Peak Sensor: {}", format_temp(hottest_c, use_f))).font(FontId::monospace(14.0 * s)).color(status_color).strong());
                        if let Some(cpu_t) = self.telemetry.cpu_details.package_temp_c {
                            ui.separator();
                            ui.label(RichText::new(format!("CPU Package: {}", format_temp(cpu_t, use_f))).font(FontId::monospace(13.5 * s)).color(p.accent_pink));
                        }
                        for gpu in &self.telemetry.gpus {
                            if let Some(gt) = gpu.temp_c {
                                ui.separator();
                                ui.label(RichText::new(format!("{}: {}", shorten_gpu_name(&gpu.name), format_temp(gt, use_f))).font(FontId::monospace(13.5 * s)).color(p.accent_cyan));
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.colored_label(p.text_muted, masc_advice);
                });

            ui.add_space(10.0);

            // 2. Live Temperature Trend Graphs
            let graph_height = 115.0 * s.max(1.0);
            ui.label(RichText::new("📈 Live Temperature Trends (60s)").font(FontId::proportional(14.5 * s)).color(p.accent_cyan).strong());
            ui.add_space(4.0);

            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    let cpu_t = self.telemetry.cpu_details.package_temp_c.unwrap_or(hottest_c);
                    let vals: VecDeque<f32> = if use_f {
                        self.telemetry.cpu_temp_history.iter().map(|c| c * 9.0 / 5.0 + 32.0).collect()
                    } else {
                        self.telemetry.cpu_temp_history.clone()
                    };
                    render_sparkline_graph(
                        ui,
                        p,
                        s,
                        "🌡️ CPU Package Temp",
                        &format_temp(cpu_t, use_f),
                        &vals,
                        if use_f { 220.0 } else { 105.0 },
                        p.accent_pink,
                        graph_height,
                    );
                });

                cols[1].vertical(|ui| {
                    let vals: VecDeque<f32> = if use_f {
                        self.telemetry.hottest_temp_history.iter().map(|c| c * 9.0 / 5.0 + 32.0).collect()
                    } else {
                        self.telemetry.hottest_temp_history.clone()
                    };
                    render_sparkline_graph(
                        ui,
                        p,
                        s,
                        "🔥 Peak System Temperature",
                        &format_temp(hottest_c, use_f),
                        &vals,
                        if use_f { 220.0 } else { 105.0 },
                        p.accent_red,
                        graph_height,
                    );
                });
            });

            // GPU Temp graphs row if any GPU reports temperature
            let gpus_with_temp: Vec<_> = self.telemetry.gpus.iter().filter(|g| g.temp_c.is_some()).cloned().collect();
            if !gpus_with_temp.is_empty() {
                ui.add_space(8.0);
                for gpu in gpus_with_temp {
                    let gt = gpu.temp_c.unwrap_or(0.0);
                    let empty_q = VecDeque::from(vec![0.0; 60]);
                    let raw_q = self.telemetry.gpu_histories.get(&gpu.slot).map(|h| &h.temp_history).unwrap_or(&empty_q);
                    let vals: VecDeque<f32> = if use_f {
                        raw_q.iter().map(|c| c * 9.0 / 5.0 + 32.0).collect()
                    } else {
                        raw_q.clone()
                    };
                    render_sparkline_graph(
                        ui,
                        p,
                        s,
                        &format!("🎮 {} Temp", shorten_gpu_name(&gpu.name)),
                        &format_temp(gt, use_f),
                        &vals,
                        if use_f { 220.0 } else { 100.0 },
                        p.accent_yellow,
                        graph_height,
                    );
                    ui.add_space(6.0);
                }
            }

            ui.add_space(12.0);

            // 3. HEATUP CULPRIT FINDER (Processes / Apps causing system heatup)
            ui.label(RichText::new("🔥 Processes & Apps Causing System Heatup (Ranked by Thermal Impact)").font(FontId::proportional(14.5 * s)).color(p.accent_red).strong());
            ui.colored_label(p.text_muted, "Combines sustained CPU load (moving average), active GPU compute/render load, and active running threads.");
            ui.add_space(6.0);

            struct HeatCulprit {
                pid: u32,
                name: String,
                user: String,
                cpu_now: f32,
                cpu_ema: f32,
                gpu_sm: f32,
                threads: u32,
                heat_score: f32,
                reason: String,
            }

            let mut culprits: Vec<HeatCulprit> = self
                .processes
                .iter()
                .filter_map(|proc| {
                    let ema = self.proc_heat_ema.get(&proc.pid).copied().unwrap_or(proc.cpu_percent);
                    let (gpu_sm, gpu_mem) = self.telemetry.proc_gpu_load.get(&proc.pid).copied().unwrap_or((0.0, 0.0));
                    let run_bonus = if proc.state == ProcessState::Running { 3.0 } else { 0.0 };
                    let heat_score = (ema * 0.7 + proc.cpu_percent * 0.3) + (gpu_sm * 1.2) + (gpu_mem * 0.3) + run_bonus;

                    if heat_score < 2.0 && proc.cpu_percent < 1.0 && gpu_sm < 1.0 {
                        return None;
                    }

                    let reason = if gpu_sm >= 10.0 && ema >= 15.0 {
                        format!("🔥🎮 Dual CPU+GPU Burn (CPU {:.1}% | GPU {:.0}%)", ema, gpu_sm)
                    } else if gpu_sm >= 10.0 {
                        format!("🎮 Heavy GPU Workload (SM {:.0}% | Mem {:.0}%)", gpu_sm, gpu_mem)
                    } else if ema >= 40.0 {
                        format!("🔥 High Sustained CPU Burn ({:.1}% avg, {} threads)", ema, proc.threads)
                    } else if ema >= 12.0 {
                        format!("🌡️ Moderate CPU Heat Load ({:.1}% avg)", ema)
                    } else {
                        format!("⚡ Active Execution ({:.1}% CPU)", proc.cpu_percent)
                    };

                    Some(HeatCulprit {
                        pid: proc.pid,
                        name: proc.name.clone(),
                        user: proc.user.clone(),
                        cpu_now: proc.cpu_percent,
                        cpu_ema: ema,
                        gpu_sm,
                        threads: proc.threads,
                        heat_score,
                        reason,
                    })
                })
                .collect();

            culprits.sort_by(|a, b| b.heat_score.partial_cmp(&a.heat_score).unwrap_or(std::cmp::Ordering::Equal));

            let mut action_to_send: Option<(u32, i32, &'static str)> = None;

            if culprits.is_empty() {
                egui::Frame::none()
                    .fill(p.bg_card)
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 10.0))
                    .show(ui, |ui| {
                        ui.colored_label(p.accent_green, "❄️ No heavy heat-generating apps detected right now! All processes are mostly idle nya~");
                    });
            } else {
                for (rank, c) in culprits.iter().take(12).enumerate() {
                    let severity_col = if c.heat_score >= 50.0 {
                        p.accent_red
                    } else if c.heat_score >= 15.0 {
                        p.accent_yellow
                    } else {
                        p.accent_cyan
                    };

                    egui::Frame::none()
                        .fill(p.bg_card)
                        .rounding(Rounding::same(8.0))
                        .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_premultiplied(severity_col.r(), severity_col.g(), severity_col.b(), 80)))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(format!("#{} {}", rank + 1, c.name)).font(FontId::proportional(13.5 * s)).color(severity_col).strong());
                                ui.label(RichText::new(format!("(PID {} | User: {})", c.pid, c.user)).font(FontId::monospace(11.5 * s)).color(p.text_muted));

                                ui.separator();
                                ui.colored_label(severity_col, RichText::new(&c.reason).font(FontId::proportional(12.0 * s)));

                                if c.gpu_sm > 0.0 || c.cpu_now > 0.0 {
                                    ui.separator();
                                    ui.label(
                                        RichText::new(format!("Now: {:.1}% CPU | Sustained: {:.1}% | Thr: {}", c.cpu_now, c.cpu_ema, c.threads))
                                            .font(FontId::monospace(11.5 * s))
                                            .color(p.text_primary),
                                    );
                                }

                                ui.separator();
                                if ui.button("⏸ Pause").on_hover_text("Temporarily pause process (SIGSTOP)").clicked() {
                                    action_to_send = Some((c.pid, 19, "SIGSTOP (19)"));
                                }
                                if ui.button("🛑 End Task").on_hover_text("Gracefully terminate process (SIGTERM)").clicked() {
                                    action_to_send = Some((c.pid, 15, "SIGTERM (15)"));
                                }
                                if ui.button("🔥 Force Kill").on_hover_text("Force kill runaway heat process (SIGKILL)").clicked() {
                                    action_to_send = Some((c.pid, 9, "SIGKILL (9)"));
                                }
                            });
                        });
                    ui.add_space(4.0);
                }
            }

            if let Some((pid, sig, sig_name)) = action_to_send {
                self.send_signal_to_process(pid, sig, sig_name);
            }

            ui.add_space(12.0);

            // 4. Cooling Fans & Hardware Sensor Gauges
            if !self.telemetry.fans.is_empty() {
                render_hardware_section(ui, p, s, "💨 Cooling Fan Speeds (RPM)", p.accent_cyan, |ui| {
                    for fan in &self.telemetry.fans {
                        render_spec_row(ui, p, &format!("[{}] {}", fan.chip, fan.label), &format!("{} RPM", fan.rpm), p.accent_cyan);
                    }
                });
            }

            render_hardware_section(ui, p, s, "🌡️ All System Temperature Sensors", p.accent_yellow, |ui| {
                if self.telemetry.sensors.is_empty() {
                    ui.colored_label(p.text_muted, "No hardware sensors found in /sys/class/hwmon.");
                } else {
                    for sensor in &self.telemetry.sensors {
                        let col = if sensor.value_c >= 82.0 {
                            p.accent_red
                        } else if sensor.value_c >= 68.0 {
                            p.accent_yellow
                        } else {
                            p.accent_green
                        };
                        let crit_str = sensor.crit_c.map(|c| format!(" (Crit: {})", format_temp(c, use_f))).unwrap_or_default();
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(p.text_muted, format!("[{}] {}:", sensor.chip, sensor.label));
                            ui.colored_label(col, RichText::new(format!("{}{}", format_temp(sensor.value_c, use_f), crit_str)).strong());
                        });
                        let frac = (sensor.value_c / sensor.crit_c.unwrap_or(105.0).max(1.0)).clamp(0.0, 1.0);
                        ui.add(ProgressBar::new(frac).fill(col).desired_height(5.0));
                        ui.add_space(3.0);
                    }
                }
            });
        });
    }

    fn render_disks_tab(&mut self, ui: &mut Ui, p: &AnimePalette, s: f32) {
        ScrollArea::vertical().show(ui, |ui| {
            ui.label(RichText::new("💾 Mounted Storage Volumes & Partitions").font(FontId::proportional(15.0 * s)).color(p.accent_cyan).strong());
            ui.add_space(8.0);

            if self.telemetry.partitions.is_empty() {
                ui.colored_label(p.text_muted, "No disk partitions detected or inaccessible permissions.");
                return;
            }

            for part in &self.telemetry.partitions {
                let pct = if part.total_bytes > 0 {
                    (part.used_bytes as f32 / part.total_bytes as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };

                let bar_color = if pct > 0.9 {
                    p.accent_red
                } else if pct > 0.75 {
                    p.accent_yellow
                } else {
                    p.accent_green
                };

                egui::Frame::none()
                    .fill(p.bg_card)
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::symmetric(14.0, 10.0))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgba_premultiplied(p.accent_cyan.r(), p.accent_cyan.g(), p.accent_cyan.b(), 60)))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(format!("📁 Mount: {}", part.mount_point)).font(FontId::proportional(14.0 * s)).color(p.accent_pink).strong());
                            ui.separator();
                            ui.label(format!("Device: {}", part.device));
                            ui.separator();
                            ui.label(format!("FS: {}", part.fs_type));
                            ui.separator();
                            ui.colored_label(bar_color, format!("{:.1}% Used ({})", pct * 100.0, format_bytes(part.used_bytes)));
                        });

                        ui.add_space(4.0);
                        ui.add(ProgressBar::new(pct).fill(bar_color).desired_height(10.0));

                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("Total: {}", format_bytes(part.total_bytes)));
                            ui.separator();
                            ui.colored_label(p.accent_green, format!("Free Space: {}", format_bytes(part.free_bytes)));
                        });
                    });

                ui.add_space(6.0);
            }
        });
    }

    fn render_system_info_tab(&mut self, ui: &mut Ui, p: &AnimePalette, s: f32) {
        ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("🖥️ Complete CPU, GPU & Hardware Specifications").font(FontId::proportional(16.0 * s)).color(p.accent_purple).strong());
                ui.add_space(10.0);
                if ui.button("🔄 Rescan All Hardware").clicked() {
                    self.telemetry.refresh_hardware_inventory();
                    self.status_message = Some(("✨ Rescanned CPU, GPU, and hardware sensors nya~".into(), 3.0));
                }
            });
            ui.add_space(8.0);

            // 1. CPU Processor Section
            render_hardware_section(ui, p, s, "⚡ CPU Processor & Compute", p.accent_pink, |ui| {
                let cpu = &self.telemetry.cpu_details;
                render_spec_row(ui, p, "Processor Model", &cpu.model, p.accent_cyan);
                render_spec_row(ui, p, "Vendor / Architecture", &format!("{} ({})", cpu.vendor, cpu.arch), p.text_primary);
                render_spec_row(ui, p, "Cores & Threads", &format!("{} Physical Cores / {} Logical Threads", cpu.physical_cores, cpu.logical_threads), p.accent_green);

                let min_str = cpu.min_freq_mhz.map(|m| format!("{:.0} MHz", m)).unwrap_or_else(|| "N/A".into());
                let cur_str = cpu.cur_freq_mhz.map(|m| format!("{:.0} MHz ({:.2} GHz)", m, m / 1000.0)).unwrap_or_else(|| "N/A".into());
                let max_str = cpu.max_freq_mhz.map(|m| format!("{:.0} MHz ({:.2} GHz)", m, m / 1000.0)).unwrap_or_else(|| "N/A".into());
                render_spec_row(ui, p, "Clock Range (Min / Current / Max)", &format!("{}  |  {}  |  Max: {}", min_str, cur_str, max_str), p.accent_yellow);

                if !cpu.cache_size.is_empty() {
                    render_spec_row(ui, p, "L2/L3 Cache Size", &cpu.cache_size, p.text_primary);
                }
                render_spec_row(ui, p, "Virtualization Support", &cpu.virtualization, p.accent_purple);
                if !cpu.extensions.is_empty() {
                    render_spec_row(ui, p, "ISA Extensions", &cpu.extensions, p.text_muted);
                }
                if let Some(temp) = cpu.package_temp_c {
                    let t_col = if temp > 85.0 { p.accent_red } else if temp > 70.0 { p.accent_yellow } else { p.accent_green };
                    render_spec_row(ui, p, "CPU Package Temperature", &format!("{:.1} °C", temp), t_col);
                }
            });

            // 2. GPU Graphics Section
            render_hardware_section(ui, p, s, "🎮 GPU Graphics Adapters", p.accent_cyan, |ui| {
                if self.telemetry.gpus.is_empty() {
                    ui.colored_label(p.text_muted, "No PCI/DRM graphics adapters detected in /sys/class/drm.");
                } else {
                    for (idx, gpu) in self.telemetry.gpus.iter().enumerate() {
                        if idx > 0 {
                            ui.separator();
                        }
                        render_spec_row(ui, p, &format!("GPU #{} Model", idx), &gpu.name, p.accent_pink);
                        render_spec_row(ui, p, "Vendor & PCI Slot", &format!("{}  [PCI {}]", gpu.vendor, gpu.slot), p.text_primary);

                        let drv_label = if let Some(ref ver) = gpu.driver_version {
                            format!("{} (v{})", gpu.driver, ver)
                        } else {
                            gpu.driver.clone()
                        };
                        render_spec_row(ui, p, "Kernel Driver", &drv_label, p.accent_cyan);

                        if let Some(tot_mb) = gpu.vram_total_mb {
                            let used_mb = gpu.vram_used_mb.unwrap_or(0);
                            let free_mb = tot_mb.saturating_sub(used_mb);
                            let pct = (used_mb as f32 / tot_mb.max(1) as f32).clamp(0.0, 1.0);
                            render_spec_row(
                                ui,
                                p,
                                "Video Memory (VRAM)",
                                &format!("{} MB Used / {} MB Total ({} MB Free)", used_mb, tot_mb, free_mb),
                                p.accent_purple,
                            );
                            ui.add(ProgressBar::new(pct).fill(p.accent_purple).desired_height(6.0));
                        }

                        let mut live_metrics = Vec::new();
                        if let Some(u) = gpu.utilization_pct {
                            live_metrics.push(format!("Load: {:.0}%", u));
                        }
                        if let Some(t) = gpu.temp_c {
                            live_metrics.push(format!("Temp: {:.1} °C", t));
                        }
                        if let Some(clk) = gpu.clock_mhz {
                            live_metrics.push(format!("Core Clock: {} MHz", clk));
                        }
                        if !live_metrics.is_empty() {
                            render_spec_row(ui, p, "Live Telemetry", &live_metrics.join("   |   "), p.accent_green);
                        }
                    }
                }
            });

            // 3. Motherboard, System & BIOS Section
            render_hardware_section(ui, p, s, "🛠️ System Platform, Motherboard & BIOS", p.accent_purple, |ui| {
                let b = &self.telemetry.board;
                render_spec_row(ui, p, "System Manufacturer & Model", &format!("{} {} ({})", b.sys_vendor, b.product_name, b.chassis_type), p.text_primary);
                render_spec_row(ui, p, "Motherboard", &format!("{} {}", b.board_vendor, b.board_name), p.accent_cyan);
                render_spec_row(ui, p, "BIOS / UEFI Firmware", &format!("{} {} ({})", b.bios_vendor, b.bios_version, b.bios_date), p.accent_yellow);
            });

            // 4. Operating System & Desktop Environment Section
            render_hardware_section(ui, p, s, "🐧 Operating System & Session", p.accent_green, |ui| {
                render_spec_row(ui, p, "Distribution", &self.telemetry.os_name, p.accent_pink);
                render_spec_row(ui, p, "Linux Kernel", &self.telemetry.kernel_release, p.accent_cyan);
                render_spec_row(ui, p, "Hostname", &self.telemetry.hostname, p.text_primary);
                render_spec_row(ui, p, "Desktop / Display Server", &format!("{} ({})", self.telemetry.desktop_env, self.telemetry.display_server), p.accent_purple);
                render_spec_row(ui, p, "System Uptime", &format_uptime(self.telemetry.uptime_secs), p.accent_green);
                render_spec_row(
                    ui,
                    p,
                    "Load Average (1m / 5m / 15m)",
                    &format!("{:.2}  /  {:.2}  /  {:.2}", self.telemetry.load_avg.0, self.telemetry.load_avg.1, self.telemetry.load_avg.2),
                    p.accent_yellow,
                );
            });

            // 5. Memory & Swap Breakdown
            render_hardware_section(ui, p, s, "🧠 Memory (RAM) & Swap Architecture", p.accent_purple, |ui| {
                let mem_pct = (self.telemetry.mem_used as f32 / self.telemetry.mem_total.max(1) as f32 * 100.0).clamp(0.0, 100.0);
                render_spec_row(
                    ui,
                    p,
                    "Physical RAM Usage",
                    &format!("{} Used / {} Total ({:.1}%)", format_bytes(self.telemetry.mem_used), format_bytes(self.telemetry.mem_total), mem_pct),
                    p.accent_purple,
                );
                render_spec_row(
                    ui,
                    p,
                    "Available / Buffers / Cached",
                    &format!("{} Avail  |  {} Buffers  |  {} Cached", format_bytes(self.telemetry.mem_available), format_bytes(self.telemetry.mem_buffers), format_bytes(self.telemetry.mem_cached)),
                    p.accent_cyan,
                );
                render_spec_row(
                    ui,
                    p,
                    "Swap Memory",
                    &format!("{} Used / {} Total", format_bytes(self.telemetry.swap_used), format_bytes(self.telemetry.swap_total)),
                    p.accent_yellow,
                );
            });

            // 6. Physical Storage Hardware
            render_hardware_section(ui, p, s, "💽 Physical Storage Drives", p.accent_yellow, |ui| {
                if self.telemetry.physical_drives.is_empty() {
                    ui.colored_label(p.text_muted, "No physical block devices detected.");
                } else {
                    for drive in &self.telemetry.physical_drives {
                        let temp_str = drive.temp_c.map(|t| format!("  |  {:.0}°C", t)).unwrap_or_default();
                        render_spec_row(
                            ui,
                            p,
                            &format!("/dev/{} ({})", drive.name, drive.kind),
                            &format!("{} — {}{}", drive.model, format_bytes(drive.total_bytes), temp_str),
                            p.text_primary,
                        );
                    }
                }
            });

            // 7. Network Adapters
            render_hardware_section(ui, p, s, "🌐 Network Hardware Interfaces", p.accent_green, |ui| {
                if self.telemetry.net_interfaces.is_empty() {
                    ui.colored_label(p.text_muted, "No network adapters detected.");
                } else {
                    for net in &self.telemetry.net_interfaces {
                        let speed_str = net.speed_mbps.map(|sp| format!("{} Mbps", sp)).unwrap_or_else(|| "Auto".into());
                        let state_col = if net.state == "up" { p.accent_green } else { p.text_muted };
                        render_spec_row(
                            ui,
                            p,
                            &format!("{} ({})", net.name, net.kind),
                            &format!("State: {}  |  Speed: {}  |  MAC: {}  |  RX: {} / TX: {}", net.state, speed_str, net.mac, format_bytes(net.rx_bytes), format_bytes(net.tx_bytes)),
                            state_col,
                        );
                    }
                }
            });

            // 8. Battery, Power & Audio Hardware
            render_hardware_section(ui, p, s, "🔋 Power, Battery & Audio Hardware", p.accent_pink, |ui| {
                if self.telemetry.batteries.is_empty() {
                    render_spec_row(ui, p, "Power Source", "AC Mains / Desktop PSU (No Battery Detected)", p.text_muted);
                } else {
                    for bat in &self.telemetry.batteries {
                        let mut details = format!("{}% ({})", bat.capacity_pct, bat.status);
                        if let Some(h) = bat.health_pct {
                            details.push_str(&format!("  |  Health: {:.1}%", h));
                        }
                        if let Some(c) = bat.cycle_count {
                            details.push_str(&format!("  |  Cycles: {}", c));
                        }
                        if let Some(w) = bat.power_watts {
                            details.push_str(&format!("  |  Draw: {:.1} W", w));
                        }
                        render_spec_row(ui, p, &format!("Battery {} ({} {})", bat.name, bat.manufacturer, bat.model), &details, p.accent_green);
                    }
                }

                if self.telemetry.audio_devices.is_empty() {
                    render_spec_row(ui, p, "Audio Devices", "No ALSA sound cards listed in /proc/asound/cards", p.text_muted);
                } else {
                    for aud in &self.telemetry.audio_devices {
                        render_spec_row(ui, p, &format!("🔊 Audio Card {}", aud.id), &aud.name, p.accent_cyan);
                    }
                }
            });

            // 9. Thermal & Hardware Sensors
            render_hardware_section(ui, p, s, "🌡️ Live Thermal & Hardware Sensors", p.accent_red, |ui| {
                if self.telemetry.sensors.is_empty() {
                    ui.colored_label(p.text_muted, "No hardware temperature sensors exposed in /sys/class/hwmon.");
                } else {
                    for sensor in self.telemetry.sensors.iter().take(24) {
                        let col = if let Some(crit) = sensor.crit_c {
                            if sensor.value_c >= crit * 0.9 { p.accent_red } else if sensor.value_c >= 75.0 { p.accent_yellow } else { p.accent_green }
                        } else if sensor.value_c >= 80.0 {
                            p.accent_red
                        } else if sensor.value_c >= 65.0 {
                            p.accent_yellow
                        } else {
                            p.accent_green
                        };
                        let crit_str = sensor.crit_c.map(|c| format!(" (Crit: {:.0}°C)", c)).unwrap_or_default();
                        render_spec_row(
                            ui,
                            p,
                            &format!("[{}] {}", sensor.chip, sensor.label),
                            &format!("{:.1} °C{}", sensor.value_c, crit_str),
                            col,
                        );
                    }
                }
            });
        });
    }
}

fn render_hardware_section<F>(ui: &mut Ui, p: &AnimePalette, s: f32, title: &str, border_color: Color32, add_contents: F)
where
    F: FnOnce(&mut Ui),
{
    egui::Frame::none()
        .fill(p.bg_card)
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::symmetric(14.0, 10.0))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_premultiplied(border_color.r(), border_color.g(), border_color.b(), 70)))
        .show(ui, |ui| {
            ui.label(RichText::new(title).font(FontId::proportional(14.5 * s)).color(border_color).strong());
            ui.add_space(6.0);
            add_contents(ui);
        });
    ui.add_space(8.0);
}

fn render_spec_row(ui: &mut Ui, p: &AnimePalette, label: &str, val: &str, val_color: Color32) {
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(p.text_muted, format!("{}:", label));
        ui.colored_label(val_color, RichText::new(val).strong());
    });
    ui.add_space(2.0);
}

fn render_stat_card(ui: &mut Ui, p: &AnimePalette, s: f32, title: &str, val: &str, color: Color32) {
    egui::Frame::none()
        .fill(p.bg_card)
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_premultiplied(color.r(), color.g(), color.b(), 60)))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.colored_label(p.text_muted, title);
                ui.colored_label(color, RichText::new(val).font(FontId::monospace(13.5 * s)).strong());
            });
        });
}

fn render_summary_tile(
    ui: &mut Ui,
    p: &AnimePalette,
    s: f32,
    title: &str,
    big_value: &str,
    subtitle: &str,
    history: &VecDeque<f32>,
    max_val: f32,
    accent: Color32,
) -> bool {
    let size = vec2(ui.available_width(), 124.0 * s.max(1.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect);

    let bg = if resp.hovered() {
        p.bg_card_hover
    } else {
        p.bg_card
    };
    let border_alpha = if resp.hovered() { 220 } else { 95 };
    let border = Color32::from_rgba_premultiplied(accent.r(), accent.g(), accent.b(), border_alpha);

    painter.rect(rect, Rounding::same(10.0), bg, Stroke::new(if resp.hovered() { 1.8_f32 } else { 1.0_f32 }, border));

    // Left neon stripe
    let stripe = Rect::from_min_max(rect.left_top() + vec2(0.0, 8.0), Pos2::new(rect.left() + 4.0, rect.bottom() - 8.0));
    painter.rect_filled(stripe, Rounding::same(2.0), accent);

    // Mini sparkline behind lower half
    let graph_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 10.0, rect.bottom() - 42.0),
        Pos2::new(rect.right() - 10.0, rect.bottom() - 8.0),
    );
    if history.len() >= 2 {
        let n = history.len();
        let step_x = graph_rect.width() / (n - 1) as f32;
        let safe_max = max_val.max(0.001);
        let mut pts = Vec::with_capacity(n);
        for (i, &val) in history.iter().enumerate() {
            let x = graph_rect.left() + i as f32 * step_x;
            let norm = (val / safe_max).clamp(0.0, 1.0);
            let y = graph_rect.bottom() - norm * graph_rect.height();
            pts.push(Pos2::new(x, y));
        }
        let mut poly = pts.clone();
        poly.push(Pos2::new(graph_rect.right(), graph_rect.bottom()));
        poly.push(Pos2::new(graph_rect.left(), graph_rect.bottom()));
        painter.add(Shape::convex_polygon(
            poly,
            Color32::from_rgba_premultiplied(accent.r(), accent.g(), accent.b(), 32),
            Stroke::NONE,
        ));
        for pair in pts.windows(2) {
            painter.line_segment([pair[0], pair[1]], Stroke::new(1.6_f32, accent));
        }
    }

    // Text labels
    painter.text(Pos2::new(rect.left() + 14.0, rect.top() + 10.0), Align2::LEFT_TOP, title, FontId::proportional(12.0 * s), p.text_muted);
    painter.text(Pos2::new(rect.left() + 14.0, rect.top() + 30.0 * s.max(1.0)), Align2::LEFT_TOP, big_value, FontId::monospace(20.0 * s), accent);
    painter.text(Pos2::new(rect.left() + 14.0, rect.top() + 58.0 * s.max(1.0)), Align2::LEFT_TOP, subtitle, FontId::proportional(11.0 * s), p.text_primary);

    resp.clicked()
}

fn shorten_gpu_name(name: &str) -> String {
    let cleaned = name
        .replace("NVIDIA GeForce ", "")
        .replace("Laptop GPU", "")
        .replace("Corporation ", "")
        .trim()
        .to_string();
    if cleaned.len() > 24 {
        format!("{}...", &cleaned[..21])
    } else {
        cleaned
    }
}

// Helper to parse CPU times from /proc/stat
fn parse_cpu_times(line: &str) -> (u64, u64) {
    let mut parts = line.split_whitespace().skip(1);
    let mut times = [0u64; 10];
    for t in &mut times {
        if let Some(p) = parts.next() {
            *t = p.parse::<u64>().unwrap_or(0);
        }
    }
    let idle = times[3] + times[4]; // idle + iowait
    let non_idle = times[0] + times[1] + times[2] + times[5] + times[6] + times[7];
    let total = idle + non_idle;
    (non_idle, total)
}

fn push_history(q: &mut VecDeque<f32>, val: f32) {
    if q.len() >= 60 {
        q.pop_front();
    }
    q.push_back(val);
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn read_cpu_details() -> CpuDetails {
    let mut model = "Unknown Processor".to_string();
    let mut vendor = "Unknown".to_string();
    let mut cache_size = String::new();
    let mut logical_threads = 0usize;
    let mut physical_core_ids: BTreeSet<(String, String)> = BTreeSet::new();
    let mut current_phys_id = "0".to_string();
    let mut current_core_id: Option<String> = None;
    let mut cpu_cores_fallback = 0usize;
    let mut flags_str = String::new();
    let mut mhz_sum = 0.0_f32;
    let mut mhz_cnt = 0usize;

    if let Ok(content) = fs::read_to_string("/proc/cpuinfo") {
        for line in content.lines() {
            if line.trim().is_empty() {
                if let Some(cid) = current_core_id.take() {
                    physical_core_ids.insert((current_phys_id.clone(), cid));
                }
                continue;
            }
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim();
                let val = v.trim();
                match key {
                    "model name" | "Hardware" | "Processor" if model == "Unknown Processor" => {
                        model = val.to_string();
                    }
                    "vendor_id" if vendor == "Unknown" => {
                        vendor = val.to_string();
                    }
                    "cache size" if cache_size.is_empty() => {
                        cache_size = val.to_string();
                    }
                    "processor" => {
                        logical_threads += 1;
                    }
                    "physical id" => {
                        current_phys_id = val.to_string();
                    }
                    "core id" => {
                        current_core_id = Some(val.to_string());
                    }
                    "cpu cores" if cpu_cores_fallback == 0 => {
                        cpu_cores_fallback = val.parse::<usize>().unwrap_or(0);
                    }
                    "cpu MHz" => {
                        if let Ok(m) = val.parse::<f32>() {
                            mhz_sum += m;
                            mhz_cnt += 1;
                        }
                    }
                    "flags" | "Features" if flags_str.is_empty() => {
                        flags_str = val.to_string();
                    }
                    _ => {}
                }
            }
        }
        if let Some(cid) = current_core_id.take() {
            physical_core_ids.insert((current_phys_id, cid));
        }
    }

    let logical_threads = logical_threads.max(1);
    let physical_cores = if !physical_core_ids.is_empty() {
        physical_core_ids.len()
    } else if cpu_cores_fallback > 0 {
        cpu_cores_fallback
    } else {
        logical_threads
    };

    let min_freq_mhz = read_trimmed(Path::new("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_min_freq"))
        .and_then(|s| s.parse::<f32>().ok())
        .map(|khz| khz / 1000.0);
    let max_freq_mhz = read_trimmed(Path::new("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq"))
        .and_then(|s| s.parse::<f32>().ok())
        .map(|khz| khz / 1000.0);
    let cur_freq_mhz = read_live_cpu_freq_mhz().or_else(|| {
        if mhz_cnt > 0 {
            Some(mhz_sum / mhz_cnt as f32)
        } else {
            None
        }
    });

    let flag_tokens: Vec<&str> = flags_str.split_whitespace().collect();
    let has_flag = |f: &str| flag_tokens.iter().any(|&t| t == f);

    let virtualization = if has_flag("hypervisor") {
        "Running inside Virtualized Guest (Hypervisor)".to_string()
    } else if has_flag("vmx") {
        "Intel VT-x Enabled / Supported".to_string()
    } else if has_flag("svm") {
        "AMD-V Enabled / Supported".to_string()
    } else {
        "Unknown / Disabled".to_string()
    };

    let mut ext_list = Vec::new();
    for (flag, label) in [
        ("avx512f", "AVX-512"),
        ("avx2", "AVX2"),
        ("avx", "AVX"),
        ("aes", "AES-NI"),
        ("sse4_2", "SSE4.2"),
        ("fma", "FMA3"),
        ("sha_ni", "SHA"),
        ("asimd", "ARM-NEON"),
    ] {
        if has_flag(flag) {
            ext_list.push(label);
        }
    }

    let sensors = read_hwmon_sensors();
    let package_temp_c = extract_cpu_package_temp(&sensors);

    CpuDetails {
        model,
        vendor,
        arch: std::env::consts::ARCH.to_string(),
        physical_cores,
        logical_threads,
        cache_size,
        cur_freq_mhz,
        max_freq_mhz,
        min_freq_mhz,
        virtualization,
        extensions: ext_list.join(", "),
        package_temp_c,
    }
}

fn read_live_cpu_freq_mhz() -> Option<f32> {
    let mut sum_khz = 0.0_f64;
    let mut count = 0usize;

    if let Ok(entries) = fs::read_dir("/sys/devices/system/cpu") {
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let name = fname.to_string_lossy();
            if name.starts_with("cpu") && name[3..].chars().all(|c| c.is_ascii_digit()) {
                let freq_path = entry.path().join("cpufreq/scaling_cur_freq");
                if let Some(val) = read_trimmed(&freq_path).and_then(|s| s.parse::<f64>().ok()) {
                    sum_khz += val;
                    count += 1;
                }
            }
        }
    }

    if count > 0 {
        return Some((sum_khz / count as f64 / 1000.0) as f32);
    }

    if let Ok(content) = fs::read_to_string("/proc/cpuinfo") {
        let mut sum_mhz = 0.0_f64;
        let mut cnt = 0usize;
        for line in content.lines() {
            if line.starts_with("cpu MHz") {
                if let Some(val) = line.split(':').nth(1).and_then(|s| s.trim().parse::<f64>().ok()) {
                    sum_mhz += val;
                    cnt += 1;
                }
            }
        }
        if cnt > 0 {
            return Some((sum_mhz / cnt as f64) as f32);
        }
    }
    None
}

fn read_host_info() -> (String, String, String, String, String) {
    let mut os_name = "Linux".to_string();
    let mut kernel = "Unknown".to_string();
    let mut host = "localhost".to_string();

    if let Ok(os_rel) = fs::read_to_string("/etc/os-release") {
        for line in os_rel.lines() {
            if line.starts_with("PRETTY_NAME=") {
                os_name = line.trim_start_matches("PRETTY_NAME=").trim_matches('"').to_string();
                break;
            }
        }
    }

    if let Ok(ver) = fs::read_to_string("/proc/version") {
        let parts: Vec<&str> = ver.split_whitespace().collect();
        if parts.len() >= 3 {
            kernel = parts[2].to_string();
        }
    }

    if let Ok(h) = fs::read_to_string("/proc/sys/kernel/hostname") {
        host = h.trim().to_string();
    }

    let desktop_env = std::env::var("XDG_CURRENT_DESKTOP")
        .or_else(|_| std::env::var("DESKTOP_SESSION"))
        .unwrap_or_else(|_| "Linux Desktop".to_string());

    let display_server = if std::env::var("WAYLAND_DISPLAY").is_ok() {
        "Wayland".to_string()
    } else if std::env::var("DISPLAY").is_ok() {
        "X11".to_string()
    } else {
        "TTY / Headless".to_string()
    };

    (os_name, kernel, host, desktop_env, display_server)
}

fn detect_gpus_initial() -> Vec<GpuInfo> {
    let mut gpus = Vec::new();
    let mut seen_slots: BTreeSet<String> = BTreeSet::new();

    if let Ok(entries) = fs::read_dir("/sys/class/drm") {
        let mut cards: Vec<_> = entries.flatten().collect();
        cards.sort_by_key(|e| e.file_name());

        for entry in cards {
            let fname = entry.file_name().to_string_lossy().to_string();
            if !fname.starts_with("card") || fname.contains('-') {
                continue;
            }
            if !fname[4..].chars().all(|c| c.is_ascii_digit()) {
                continue;
            }

            let dev_dir = entry.path().join("device");
            let uevent = fs::read_to_string(dev_dir.join("uevent")).unwrap_or_default();

            let mut driver = String::new();
            let mut pci_id = String::new();
            let mut slot = fname.clone();

            for line in uevent.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    match k.trim() {
                        "DRIVER" => driver = v.trim().to_string(),
                        "PCI_ID" => pci_id = v.trim().to_string(),
                        "PCI_SLOT_NAME" => slot = v.trim().to_string(),
                        _ => {}
                    }
                }
            }

            if !seen_slots.insert(slot.clone()) {
                continue;
            }

            let vendor_hex = pci_id.split(':').next().unwrap_or("").to_uppercase();
            let vendor = match vendor_hex.as_str() {
                "10DE" => "NVIDIA Corporation".to_string(),
                "8086" => "Intel Corporation".to_string(),
                "1002" => "AMD / ATI".to_string(),
                "1AF4" => "Red Hat (VirtIO GPU)".to_string(),
                "15AD" => "VMware SVGA".to_string(),
                "1234" => "QEMU / Bochs VGA".to_string(),
                "80EE" => "VirtualBox Graphics".to_string(),
                _ => if vendor_hex.is_empty() { "Integrated / Virtual".to_string() } else { format!("PCI Vendor {}", vendor_hex) },
            };

            // Resolve rich GPU model name
            let mut name = String::new();

            // 1. Check NVIDIA proc info if nvidia
            let nv_info_path = PathBuf::from(format!("/proc/driver/nvidia/gpus/{}/information", slot));
            if let Ok(info) = fs::read_to_string(&nv_info_path) {
                for line in info.lines() {
                    if let Some(m) = line.strip_prefix("Model:") {
                        name = m.trim().to_string();
                        break;
                    }
                }
            }

            // 2. Fallback to lspci -s <slot>
            if name.is_empty() {
                if let Ok(out) = Command::new("lspci").args(&["-s", &slot]).output() {
                    if out.status.success() {
                        let stdout = String::from_utf8_lossy(&out.stdout);
                        if let Some(idx) = stdout.find(": ") {
                            name = stdout[idx + 2..].trim().to_string();
                        }
                    }
                }
            }

            if name.is_empty() {
                name = format!("{} Graphics [{}]", vendor, pci_id);
            }

            let driver_version = if !driver.is_empty() {
                read_trimmed(&PathBuf::from(format!("/sys/module/{}/version", driver)))
            } else {
                None
            };

            let vram_total_mb = read_trimmed(&dev_dir.join("mem_info_vram_total"))
                .and_then(|s| s.parse::<u64>().ok())
                .map(|b| b / (1024 * 1024));
            let vram_used_mb = read_trimmed(&dev_dir.join("mem_info_vram_used"))
                .and_then(|s| s.parse::<u64>().ok())
                .map(|b| b / (1024 * 1024));
            let utilization_pct = read_trimmed(&dev_dir.join("gpu_busy_percent"))
                .and_then(|s| s.parse::<f32>().ok());

            let temp_c = read_gpu_hwmon_temp(&dev_dir);

            let clock_mhz = read_trimmed(&entry.path().join("gt_act_freq_mhz"))
                .or_else(|| read_trimmed(&entry.path().join("gt_cur_freq_mhz")))
                .and_then(|s| s.parse::<u32>().ok());
            let clock_max_mhz = read_trimmed(&entry.path().join("gt_max_freq_mhz"))
                .and_then(|s| s.parse::<u32>().ok());

            gpus.push(GpuInfo {
                slot,
                name,
                vendor,
                driver: if driver.is_empty() { "unknown".into() } else { driver },
                driver_version,
                vram_total_mb,
                vram_used_mb,
                utilization_pct,
                temp_c,
                clock_mhz,
                clock_max_mhz,
            });
        }
    }

    gpus
}

fn read_gpu_hwmon_temp(dev_dir: &Path) -> Option<f32> {
    let hwmon_dir = dev_dir.join("hwmon");
    if let Ok(entries) = fs::read_dir(hwmon_dir) {
        for entry in entries.flatten() {
            if let Some(milli) = read_trimmed(&entry.path().join("temp1_input")).and_then(|s| s.parse::<f32>().ok()) {
                return Some(milli / 1000.0);
            }
        }
    }
    None
}

fn refresh_gpu_live_metrics(gpus: &mut Vec<GpuInfo>) -> HashMap<u32, (f32, f32)> {
    let mut proc_gpu_load: HashMap<u32, (f32, f32)> = HashMap::new();

    // 1. Sysfs metrics (AMD & Intel)
    if let Ok(entries) = fs::read_dir("/sys/class/drm") {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().to_string();
            if !fname.starts_with("card") || fname.contains('-') {
                continue;
            }
            let dev_dir = entry.path().join("device");
            let uevent = fs::read_to_string(dev_dir.join("uevent")).unwrap_or_default();
            let slot = uevent
                .lines()
                .find_map(|l| l.strip_prefix("PCI_SLOT_NAME="))
                .unwrap_or("")
                .trim()
                .to_string();

            if let Some(gpu) = gpus.iter_mut().find(|g| g.slot == slot) {
                if let Some(used) = read_trimmed(&dev_dir.join("mem_info_vram_used")).and_then(|s| s.parse::<u64>().ok()) {
                    gpu.vram_used_mb = Some(used / (1024 * 1024));
                }
                if let Some(busy) = read_trimmed(&dev_dir.join("gpu_busy_percent")).and_then(|s| s.parse::<f32>().ok()) {
                    gpu.utilization_pct = Some(busy);
                }
                if let Some(clk) = read_trimmed(&entry.path().join("gt_act_freq_mhz"))
                    .or_else(|| read_trimmed(&entry.path().join("gt_cur_freq_mhz")))
                    .and_then(|s| s.parse::<u32>().ok())
                {
                    gpu.clock_mhz = Some(clk);
                }
                if let Some(t) = read_gpu_hwmon_temp(&dev_dir) {
                    gpu.temp_c = Some(t);
                }
            }
        }
    }

    // 2. Query nvidia-smi if any GPU uses nvidia driver
    let has_nvidia = gpus.iter().any(|g| g.driver == "nvidia");
    if has_nvidia {
        if let Ok(out) = Command::new("nvidia-smi")
            .args(&[
                "--query-gpu=pci.bus_id,name,driver_version,memory.total,memory.used,utilization.gpu,temperature.gpu,clocks.current.graphics,clocks.max.graphics",
                "--format=csv,noheader,nounits",
            ])
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    let cols: Vec<&str> = line.split(',').map(|c| c.trim()).collect();
                    if cols.len() >= 9 {
                        let bus_id = cols[0].to_lowercase();
                        let target = gpus.iter_mut().find(|g| {
                            let s = g.slot.to_lowercase();
                            bus_id.ends_with(&s) || s.ends_with(&bus_id.trim_start_matches("00000000:")) || g.driver == "nvidia"
                        });
                        if let Some(gpu) = target {
                            if !cols[1].is_empty() && !cols[1].contains("N/A") {
                                gpu.name = cols[1].to_string();
                            }
                            if !cols[2].is_empty() && !cols[2].contains("N/A") {
                                gpu.driver_version = Some(cols[2].to_string());
                            }
                            if let Ok(tot) = cols[3].parse::<u64>() {
                                gpu.vram_total_mb = Some(tot);
                            }
                            if let Ok(used) = cols[4].parse::<u64>() {
                                gpu.vram_used_mb = Some(used);
                            }
                            if let Ok(util) = cols[5].parse::<f32>() {
                                gpu.utilization_pct = Some(util);
                            }
                            if let Ok(temp) = cols[6].parse::<f32>() {
                                gpu.temp_c = Some(temp);
                            }
                            if let Ok(clk) = cols[7].parse::<u32>() {
                                gpu.clock_mhz = Some(clk);
                            }
                            if let Ok(max_clk) = cols[8].parse::<u32>() {
                                gpu.clock_max_mhz = Some(max_clk);
                            }
                        }
                    }
                }
            }
        }

        // Query active GPU processes causing GPU load & heat (nvidia-smi pmon -c 1)
        if let Ok(out) = Command::new("nvidia-smi").args(&["pmon", "-c", "1"]).output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() || trimmed.starts_with('#') {
                        continue;
                    }
                    let cols: Vec<&str> = trimmed.split_whitespace().collect();
                    // Format: gpu pid type sm mem enc dec jpg ofa command
                    if cols.len() >= 5 {
                        if let Ok(pid) = cols[1].parse::<u32>() {
                            let sm = cols[3].parse::<f32>().unwrap_or(0.0);
                            let mem = cols[4].parse::<f32>().unwrap_or(0.0);
                            let entry = proc_gpu_load.entry(pid).or_insert((0.0, 0.0));
                            entry.0 = entry.0.max(sm);
                            entry.1 = entry.1.max(mem);
                        }
                    }
                }
            }
        }
    }

    proc_gpu_load
}

fn read_board_info() -> BoardInfo {
    let dmi = Path::new("/sys/class/dmi/id");
    let sys_vendor = read_trimmed(&dmi.join("sys_vendor")).unwrap_or_else(|| "Unknown".into());
    let product_name = read_trimmed(&dmi.join("product_name")).unwrap_or_else(|| "Generic Linux PC".into());
    let chassis_code = read_trimmed(&dmi.join("chassis_type")).unwrap_or_default();
    let chassis_type = match chassis_code.as_str() {
        "3" | "4" | "6" | "7" => "Desktop / Tower".into(),
        "8" | "9" | "10" | "14" => "Laptop / Notebook".into(),
        "30" => "Tablet".into(),
        "31" => "Convertible Laptop".into(),
        "32" => "Detachable".into(),
        "17" | "23" => "Server".into(),
        _ => if chassis_code.is_empty() { "Standard".into() } else { format!("Chassis #{}", chassis_code) },
    };
    let board_vendor = read_trimmed(&dmi.join("board_vendor")).unwrap_or_else(|| sys_vendor.clone());
    let board_name = read_trimmed(&dmi.join("board_name")).unwrap_or_else(|| "Unknown Board".into());
    let bios_vendor = read_trimmed(&dmi.join("bios_vendor")).unwrap_or_else(|| "Unknown".into());
    let bios_version = read_trimmed(&dmi.join("bios_version")).unwrap_or_else(|| "N/A".into());
    let bios_date = read_trimmed(&dmi.join("bios_date")).unwrap_or_else(|| "N/A".into());

    BoardInfo {
        sys_vendor,
        product_name,
        chassis_type,
        board_vendor,
        board_name,
        bios_vendor,
        bios_version,
        bios_date,
    }
}

fn read_storage_drives() -> Vec<StorageDrive> {
    let mut drives = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/block") {
        let mut dirs: Vec<_> = entries.flatten().collect();
        dirs.sort_by_key(|e| e.file_name());

        for entry in dirs {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("loop") || name.starts_with("ram") || name.starts_with("dm-") {
                continue;
            }
            let p = entry.path();
            let sectors = read_trimmed(&p.join("size"))
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let total_bytes = sectors * 512;
            if total_bytes == 0 {
                continue;
            }

            let kind = if name.starts_with("nvme") {
                "NVMe SSD".to_string()
            } else if name.starts_with("zram") {
                "Compressed ZRAM".to_string()
            } else if read_trimmed(&p.join("queue/rotational")).as_deref() == Some("0") {
                "SSD / Flash".to_string()
            } else {
                "HDD / Rotational".to_string()
            };

            let model = read_trimmed(&p.join("device/model"))
                .unwrap_or_else(|| if name.starts_with("zram") { "Linux ZRAM Swap Device".into() } else { "Block Storage Device".into() });

            let mut temp_c = None;
            if let Ok(hwmons) = fs::read_dir(p.join("device/hwmon")) {
                for h in hwmons.flatten() {
                    if let Some(milli) = read_trimmed(&h.path().join("temp1_input")).and_then(|s| s.parse::<f32>().ok()) {
                        temp_c = Some(milli / 1000.0);
                        break;
                    }
                }
            }

            drives.push(StorageDrive {
                name,
                model,
                kind,
                total_bytes,
                temp_c,
            });
        }
    }
    drives
}

fn read_network_interfaces() -> Vec<NetInterfaceInfo> {
    let mut list = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/class/net") {
        let mut dirs: Vec<_> = entries.flatten().collect();
        dirs.sort_by_key(|e| e.file_name());

        for entry in dirs {
            let name = entry.file_name().to_string_lossy().to_string();
            if name == "lo" {
                continue;
            }
            let p = entry.path();
            let is_wifi = p.join("wireless").exists() || name.starts_with("wl");
            let is_virtual = fs::read_link(&p)
                .map(|t| t.to_string_lossy().contains("/virtual/"))
                .unwrap_or(false);

            let kind = if is_wifi {
                "Wi-Fi".into()
            } else if is_virtual {
                "Virtual / Bridge".into()
            } else {
                "Ethernet".into()
            };

            let state = read_trimmed(&p.join("operstate")).unwrap_or_else(|| "unknown".into());
            let mac = read_trimmed(&p.join("address")).unwrap_or_else(|| "00:00:00:00:00:00".into());
            let speed_mbps = read_trimmed(&p.join("speed"))
                .and_then(|s| s.parse::<i32>().ok())
                .filter(|&sp| sp > 0);
            let rx_bytes = read_trimmed(&p.join("statistics/rx_bytes"))
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let tx_bytes = read_trimmed(&p.join("statistics/tx_bytes"))
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);

            list.push(NetInterfaceInfo {
                name,
                kind,
                state,
                mac,
                speed_mbps,
                rx_bytes,
                tx_bytes,
            });
        }
    }
    list
}

fn read_batteries() -> Vec<BatteryInfo> {
    let mut list = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/class/power_supply") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let p = entry.path();
            let supply_type = read_trimmed(&p.join("type")).unwrap_or_default();
            if supply_type != "Battery" && !name.starts_with("BAT") {
                continue;
            }
            let capacity_pct = read_trimmed(&p.join("capacity"))
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            let status = read_trimmed(&p.join("status")).unwrap_or_else(|| "Unknown".into());
            let manufacturer = read_trimmed(&p.join("manufacturer")).unwrap_or_default();
            let model = read_trimmed(&p.join("model_name")).unwrap_or_else(|| name.clone());
            let cycle_count = read_trimmed(&p.join("cycle_count")).and_then(|s| s.parse::<u32>().ok());

            let full = read_trimmed(&p.join("energy_full"))
                .or_else(|| read_trimmed(&p.join("charge_full")))
                .and_then(|s| s.parse::<f32>().ok());
            let design = read_trimmed(&p.join("energy_full_design"))
                .or_else(|| read_trimmed(&p.join("charge_full_design")))
                .and_then(|s| s.parse::<f32>().ok());
            let health_pct = match (full, design) {
                (Some(f), Some(d)) if d > 0.0 => Some((f / d * 100.0).clamp(0.0, 110.0)),
                _ => None,
            };

            let power_watts = read_trimmed(&p.join("power_now"))
                .and_then(|s| s.parse::<f32>().ok())
                .map(|uw| uw / 1_000_000.0);

            list.push(BatteryInfo {
                name,
                manufacturer,
                model,
                status,
                capacity_pct,
                health_pct,
                cycle_count,
                power_watts,
            });
        }
    }
    list
}

fn read_audio_devices() -> Vec<AudioDevice> {
    let mut list = Vec::new();
    if let Ok(content) = fs::read_to_string("/proc/asound/cards") {
        let mut lines = content.lines();
        while let Some(line) = lines.next() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(first_ch) = trimmed.chars().next() {
                if first_ch.is_ascii_digit() {
                    if let Some((id_part, rest)) = trimmed.split_once(' ') {
                        let desc = lines.next().map(|l| l.trim()).unwrap_or("");
                        let full_name = if desc.is_empty() {
                            rest.trim().to_string()
                        } else {
                            desc.to_string()
                        };
                        list.push(AudioDevice {
                            id: id_part.trim().to_string(),
                            name: full_name,
                        });
                    }
                }
            }
        }
    }
    list
}

fn read_hwmon_sensors() -> Vec<SensorReading> {
    let mut sensors = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
        let mut dirs: Vec<_> = entries.flatten().collect();
        dirs.sort_by_key(|e| e.file_name());

        for entry in dirs {
            let p = entry.path();
            let chip = read_trimmed(&p.join("name")).unwrap_or_else(|| entry.file_name().to_string_lossy().to_string());
            if let Ok(files) = fs::read_dir(&p) {
                let mut temp_files: Vec<_> = files
                    .flatten()
                    .filter_map(|f| {
                        let name = f.file_name().to_string_lossy().to_string();
                        if name.starts_with("temp") && name.ends_with("_input") {
                            Some(name)
                        } else {
                            None
                        }
                    })
                    .collect();
                temp_files.sort();

                for tfile in temp_files {
                    let prefix = tfile.trim_end_matches("_input");
                    if let Some(milli) = read_trimmed(&p.join(&tfile)).and_then(|s| s.parse::<f32>().ok()) {
                        let value_c = milli / 1000.0;
                        if value_c < -50.0 || value_c > 200.0 {
                            continue;
                        }
                        let label = read_trimmed(&p.join(format!("{}_label", prefix)))
                            .unwrap_or_else(|| prefix.to_string());
                        let crit_c = read_trimmed(&p.join(format!("{}_crit", prefix)))
                            .and_then(|s| s.parse::<f32>().ok())
                            .map(|m| m / 1000.0);

                        sensors.push(SensorReading {
                            chip: chip.clone(),
                            label,
                            value_c,
                            crit_c,
                        });
                    }
                }
            }
        }
    }
    sensors
}

fn extract_cpu_package_temp(sensors: &[SensorReading]) -> Option<f32> {
    for s in sensors {
        let c = s.chip.to_lowercase();
        let l = s.label.to_lowercase();
        if (c.contains("coretemp") || c.contains("k10temp") || c.contains("zenpower"))
            && (l.contains("package") || l.contains("tctl") || l.contains("tdie"))
        {
            return Some(s.value_c);
        }
    }
    for s in sensors {
        let c = s.chip.to_lowercase();
        if c.contains("coretemp") || c.contains("k10temp") || c.contains("zenpower") || c.contains("x86_pkg_temp") {
            return Some(s.value_c);
        }
    }
    None
}

fn read_hwmon_fans() -> Vec<FanReading> {
    let mut fans = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
        let mut dirs: Vec<_> = entries.flatten().collect();
        dirs.sort_by_key(|e| e.file_name());

        for entry in dirs {
            let p = entry.path();
            let chip = read_trimmed(&p.join("name")).unwrap_or_else(|| entry.file_name().to_string_lossy().to_string());
            if let Ok(files) = fs::read_dir(&p) {
                let mut fan_files: Vec<_> = files
                    .flatten()
                    .filter_map(|f| {
                        let name = f.file_name().to_string_lossy().to_string();
                        if name.starts_with("fan") && name.ends_with("_input") {
                            Some(name)
                        } else {
                            None
                        }
                    })
                    .collect();
                fan_files.sort();

                for ffile in fan_files {
                    let prefix = ffile.trim_end_matches("_input");
                    if let Some(rpm) = read_trimmed(&p.join(&ffile)).and_then(|s| s.parse::<u32>().ok()) {
                        let label = read_trimmed(&p.join(format!("{}_label", prefix)))
                            .unwrap_or_else(|| prefix.to_string());
                        fans.push(FanReading {
                            chip: chip.clone(),
                            label,
                            rpm,
                        });
                    }
                }
            }
        }
    }
    fans
}

pub fn format_temp(temp_c: f32, fahrenheit: bool) -> String {
    if fahrenheit {
        format!("{:.1}°F", temp_c * 9.0 / 5.0 + 32.0)
    } else {
        format!("{:.1}°C", temp_c)
    }
}

fn load_user_map() -> HashMap<u32, String> {
    let mut map = HashMap::new();
    if let Ok(passwd) = fs::read_to_string("/etc/passwd") {
        for line in passwd.lines() {
            let parts: Vec<&str> = line.split(':').collect();
            if parts.len() >= 3 {
                if let Ok(uid) = parts[2].parse::<u32>() {
                    map.insert(uid, parts[0].to_string());
                }
            }
        }
    }
    map
}

fn read_process_item(
    pid: u32,
    proc_dir: &Path,
    user_map: &HashMap<u32, String>,
    mem_total: u64,
    prev_cpu: &mut HashMap<u32, u64>,
) -> Option<ProcessItem> {
    // 1. Read /proc/[pid]/stat
    let stat_str = fs::read_to_string(proc_dir.join("stat")).ok()?;
    let open_paren = stat_str.find('(')?;
    let close_paren = stat_str.rfind(')')?;
    let name = stat_str[open_paren + 1..close_paren].to_string();

    let after_paren = &stat_str[close_paren + 2..];
    let fields: Vec<&str> = after_paren.split_whitespace().collect();
    if fields.len() < 18 {
        return None;
    }

    let state_char = fields[0].chars().next().unwrap_or('?');
    let ppid = fields[1].parse::<u32>().unwrap_or(0);
    let utime = fields[11].parse::<u64>().unwrap_or(0);
    let stime = fields[12].parse::<u64>().unwrap_or(0);
    let nice = fields[16].parse::<i32>().unwrap_or(0);
    let threads = fields[17].parse::<u32>().unwrap_or(1);

    let total_time = utime + stime;
    let prev = prev_cpu.insert(pid, total_time).unwrap_or(total_time);
    let delta = total_time.saturating_sub(prev);
    let cpu_percent = (delta as f32).clamp(0.0, 100.0);

    // 2. Read /proc/[pid]/status for memory & UID
    let mut mem_bytes = 0u64;
    let mut vmsize_bytes = 0u64;
    let mut user = "root".to_string();

    if let Ok(status_str) = fs::read_to_string(proc_dir.join("status")) {
        for line in status_str.lines() {
            if line.starts_with("VmRSS:") {
                if let Some(val) = line.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok()) {
                    mem_bytes = val * 1024;
                }
            } else if line.starts_with("VmSize:") {
                if let Some(val) = line.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok()) {
                    vmsize_bytes = val * 1024;
                }
            } else if line.starts_with("Uid:") {
                if let Some(uid_val) = line.split_whitespace().nth(1).and_then(|v| v.parse::<u32>().ok()) {
                    if let Some(u) = user_map.get(&uid_val) {
                        user = u.clone();
                    } else {
                        user = uid_val.to_string();
                    }
                }
            }
        }
    }

    // 3. Read cmdline
    let cmdline = fs::read_to_string(proc_dir.join("cmdline"))
        .map(|s| s.replace('\0', " ").trim().to_string())
        .unwrap_or_default();

    let mem_percent = (mem_bytes as f32 / mem_total as f32 * 100.0).clamp(0.0, 100.0);

    Some(ProcessItem {
        pid,
        ppid,
        name,
        user,
        state: ProcessState::from_char(state_char),
        cpu_percent,
        mem_bytes,
        mem_percent,
        vmsize_bytes,
        threads,
        nice,
        cmdline,
        prev_total_time: total_time,
    })
}

fn read_partitions() -> Vec<DiskPartition> {
    let mut list = Vec::new();
    if let Ok(mounts) = fs::read_to_string("/proc/mounts") {
        for line in mounts.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 3 {
                let dev = parts[0];
                let mount = parts[1];
                let fs_type = parts[2];

                let is_disk = dev.starts_with("/dev/")
                    && !mount.starts_with("/boot")
                    && !mount.starts_with("/dev")
                    && !mount.starts_with("/proc")
                    && !mount.starts_with("/sys");

                if is_disk || mount == "/" {
                    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
                    let c_path = std::ffi::CString::new(mount).unwrap_or_default();
                    if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } == 0 {
                        let total = stat.f_blocks as u64 * stat.f_frsize as u64;
                        let free = stat.f_bfree as u64 * stat.f_frsize as u64;
                        let used = total.saturating_sub(free);

                        if total > 0 {
                            list.push(DiskPartition {
                                device: dev.to_string(),
                                mount_point: mount.to_string(),
                                fs_type: fs_type.to_string(),
                                total_bytes: total,
                                used_bytes: used,
                                free_bytes: free,
                            });
                        }
                    }
                }
            }
        }
    }
    list
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

pub fn format_uptime(secs: u64) -> String {
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    let s = secs % 60;

    if days > 0 {
        format!("{}d {}h {}m", days, hours, mins)
    } else if hours > 0 {
        format!("{}h {}m {}s", hours, mins, s)
    } else {
        format!("{}m {}s", mins, s)
    }
}

// ==========================================
// NEKO MANAGER ANIME SPARKLINE GRAPH PAINTER
// ==========================================
pub fn render_sparkline_graph(
    ui: &mut Ui,
    p: &AnimePalette,
    text_scale: f32,
    title: &str,
    current_label: &str,
    data: &VecDeque<f32>,
    max_val: f32,
    line_color: Color32,
    height: f32,
) {
    let s = text_scale.clamp(0.75, 1.60);
    let size = vec2(ui.available_width(), height);
    let (rect, _resp) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);

    // 1. Background card with subtle border
    painter.rect(
        rect,
        Rounding::same(8.0),
        p.bg_card,
        Stroke::new(1.0_f32, Color32::from_rgba_premultiplied(line_color.r(), line_color.g(), line_color.b(), 60)),
    );

    // 2. Title & Current Value Label
    painter.text(
        Pos2::new(rect.left() + 10.0, rect.top() + 8.0),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(12.5 * s),
        p.text_primary,
    );
    painter.text(
        Pos2::new(rect.right() - 10.0, rect.top() + 8.0),
        Align2::RIGHT_TOP,
        current_label,
        FontId::monospace(13.0 * s),
        line_color,
    );

    // 3. Graph area
    let graph_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 8.0, rect.top() + 28.0 * s.max(1.0)),
        Pos2::new(rect.right() - 8.0, rect.bottom() - 8.0),
    );

    // Grid horizontal lines (25%, 50%, 75%)
    for frac in [0.25, 0.5, 0.75] {
        let gy = graph_rect.bottom() - graph_rect.height() * frac;
        painter.line_segment(
            [Pos2::new(graph_rect.left(), gy), Pos2::new(graph_rect.right(), gy)],
            Stroke::new(0.5_f32, Color32::from_rgba_premultiplied(line_color.r(), line_color.g(), line_color.b(), 25)),
        );
    }

    if data.len() < 2 {
        return;
    }

    let n = data.len();
    let step_x = graph_rect.width() / (n - 1) as f32;
    let safe_max = max_val.max(0.001);

    let mut points = Vec::with_capacity(n);
    for (i, &val) in data.iter().enumerate() {
        let x = graph_rect.left() + i as f32 * step_x;
        let norm = (val / safe_max).clamp(0.0, 1.0);
        let y = graph_rect.bottom() - norm * graph_rect.height();
        points.push(Pos2::new(x, y));
    }

    // Gradient fill polygon under curve
    let mut poly_points = points.clone();
    poly_points.push(Pos2::new(graph_rect.right(), graph_rect.bottom()));
    poly_points.push(Pos2::new(graph_rect.left(), graph_rect.bottom()));

    let fill_color = Color32::from_rgba_premultiplied(
        line_color.r(),
        line_color.g(),
        line_color.b(),
        35,
    );
    painter.add(Shape::convex_polygon(poly_points, fill_color, Stroke::NONE));

    // Smooth line curve
    for pair in points.windows(2) {
        painter.line_segment([pair[0], pair[1]], Stroke::new(2.0_f32, line_color));
    }

    // Glowing dot at the newest data point
    if let Some(&last_pt) = points.last() {
        painter.circle_filled(last_pt, 4.0, line_color);
        painter.circle_filled(last_pt, 2.0, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_process_state_mapping() {
        assert_eq!(ProcessState::from_char('R'), ProcessState::Running);
        assert_eq!(ProcessState::from_char('S'), ProcessState::Sleeping);
        assert_eq!(ProcessState::from_char('D'), ProcessState::DiskSleep);
        assert_eq!(ProcessState::from_char('Z'), ProcessState::Zombie);
        assert_eq!(ProcessState::from_char('T'), ProcessState::Stopped);
        assert_eq!(ProcessState::from_char('X'), ProcessState::Other);
    }

    #[test]
    fn test_format_bytes() {
        assert_eq!(format_bytes(500), "500 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(1024 * 1024 * 2), "2.0 MB");
        assert_eq!(format_bytes(1024 * 1024 * 1024 * 4), "4.00 GB");
    }

    #[test]
    fn test_format_uptime() {
        assert_eq!(format_uptime(45), "0m 45s");
        assert_eq!(format_uptime(3665), "1h 1m 5s");
        assert_eq!(format_uptime(90065), "1d 1h 1m");
    }

    #[test]
    fn test_parse_cpu_times() {
        let sample = "cpu  100 20 50 800 30 10 5 0 0 0";
        let (non_idle, total) = parse_cpu_times(sample);
        assert_eq!(non_idle, 100 + 20 + 50 + 10 + 5 + 0);
        assert_eq!(total, 800 + 30 + non_idle);
    }

    #[test]
    fn test_task_manager_filtering_and_sorting() {
        let mut mgr = TaskManager::new();
        mgr.processes = vec![
            ProcessItem {
                pid: 100,
                ppid: 1,
                name: "systemd".into(),
                user: "root".into(),
                state: ProcessState::Sleeping,
                cpu_percent: 0.5,
                mem_bytes: 10_000_000,
                mem_percent: 1.0,
                vmsize_bytes: 20_000_000,
                threads: 1,
                nice: 0,
                cmdline: "/sbin/init".into(),
                prev_total_time: 0,
            },
            ProcessItem {
                pid: 500,
                ppid: 100,
                name: "firefox".into(),
                user: "user".into(),
                state: ProcessState::Running,
                cpu_percent: 45.2,
                mem_bytes: 500_000_000,
                mem_percent: 15.0,
                vmsize_bytes: 1_000_000_000,
                threads: 42,
                nice: 0,
                cmdline: "/usr/bin/firefox".into(),
                prev_total_time: 0,
            },
            ProcessItem {
                pid: 250,
                ppid: 100,
                name: "neko-log".into(),
                user: "user".into(),
                state: ProcessState::Running,
                cpu_percent: 5.0,
                mem_bytes: 50_000_000,
                mem_percent: 2.0,
                vmsize_bytes: 100_000_000,
                threads: 6,
                nice: 0,
                cmdline: "./neko-log".into(),
                prev_total_time: 0,
            },
        ];

        // 1. Sort by CPU descending (default)
        mgr.sort_by = ProcessSortBy::Cpu;
        mgr.sort_ascending = false;
        mgr.apply_process_filter_and_sort();
        assert_eq!(mgr.filtered_processes.len(), 3);
        assert_eq!(mgr.processes[mgr.filtered_processes[0]].name, "firefox");
        assert_eq!(mgr.processes[mgr.filtered_processes[1]].name, "neko-log");
        assert_eq!(mgr.processes[mgr.filtered_processes[2]].name, "systemd");

        // 2. Sort by Memory descending
        mgr.sort_by = ProcessSortBy::Memory;
        mgr.apply_process_filter_and_sort();
        assert_eq!(mgr.processes[mgr.filtered_processes[0]].name, "firefox");

        // 3. Search filter
        mgr.search_query = "neko".into();
        mgr.apply_process_filter_and_sort();
        assert_eq!(mgr.filtered_processes.len(), 1);
        assert_eq!(mgr.processes[mgr.filtered_processes[0]].name, "neko-log");
    }

    #[test]
    fn test_hardware_readers_non_empty() {
        let cpu = read_cpu_details();
        assert!(!cpu.model.is_empty());
        assert!(cpu.logical_threads >= 1);
        assert!(cpu.physical_cores >= 1);

        let board = read_board_info();
        assert!(!board.chassis_type.is_empty());
    }

    #[test]
    fn test_shorten_gpu_name() {
        assert_eq!(
            shorten_gpu_name("NVIDIA GeForce RTX 3050 6GB Laptop GPU"),
            "RTX 3050 6GB"
        );
    }

    #[test]
    fn test_format_temp() {
        assert_eq!(format_temp(0.0, false), "0.0°C");
        assert_eq!(format_temp(100.0, true), "212.0°F");
        assert_eq!(format_temp(50.5, false), "50.5°C");
    }
}
