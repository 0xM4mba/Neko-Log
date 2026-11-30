use egui::{
    vec2, Align, Align2, Button, Color32, FontId, Layout, Pos2, ProgressBar, Rect,
    RichText, Rounding, ScrollArea, Sense, Shape, Stroke, TextEdit, Ui,
};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::Path;
use std::time::Instant;
use crate::theme::AnimePalette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskManagerTab {
    Processes,
    Performance,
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

pub struct SystemTelemetry {
    // CPU
    pub total_cpu_percent: f32,
    pub per_core_cpu: Vec<f32>,
    pub cpu_model: String,
    pub core_count: usize,
    pub load_avg: (f32, f32, f32),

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

    // Partitions
    pub partitions: Vec<DiskPartition>,

    // General
    pub uptime_secs: u64,
    pub os_name: String,
    pub kernel_release: String,
    pub hostname: String,

    // Rolling History (60 samples)
    pub cpu_history: VecDeque<f32>,
    pub mem_history: VecDeque<f32>,
    pub net_rx_history: VecDeque<f32>,
    pub net_tx_history: VecDeque<f32>,
    pub disk_read_history: VecDeque<f32>,
    pub disk_write_history: VecDeque<f32>,

    // Internal previous counters
    prev_cpu_times: (u64, u64), // (work, total)
    prev_per_core: Vec<(u64, u64)>,
    prev_net_bytes: (u64, u64), // (rx, tx)
    prev_disk_bytes: (u64, u64), // (read, write)
    prev_sample_time: Instant,
}

impl SystemTelemetry {
    pub fn new() -> Self {
        let (cpu_model, core_count) = read_cpu_info();
        let (os_name, kernel_release, hostname) = read_host_info();

        Self {
            total_cpu_percent: 0.0,
            per_core_cpu: vec![0.0; core_count],
            cpu_model,
            core_count,
            load_avg: (0.0, 0.0, 0.0),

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

            uptime_secs: 0,
            os_name,
            kernel_release,
            hostname,

            cpu_history: VecDeque::from(vec![0.0; 60]),
            mem_history: VecDeque::from(vec![0.0; 60]),
            net_rx_history: VecDeque::from(vec![0.0; 60]),
            net_tx_history: VecDeque::from(vec![0.0; 60]),
            disk_read_history: VecDeque::from(vec![0.0; 60]),
            disk_write_history: VecDeque::from(vec![0.0; 60]),

            prev_cpu_times: (0, 0),
            prev_per_core: Vec::new(),
            prev_net_bytes: (0, 0),
            prev_disk_bytes: (0, 0),
            prev_sample_time: Instant::now(),
        }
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

        // 7. Partitions from /proc/mounts + statvfs
        self.partitions = read_partitions();

        // 8. Push to rolling history queues
        push_history(&mut self.cpu_history, self.total_cpu_percent);
        let mem_pct = (self.mem_used as f32 / self.mem_total as f32 * 100.0).clamp(0.0, 100.0);
        push_history(&mut self.mem_history, mem_pct);
        push_history(&mut self.net_rx_history, self.net_rx_rate);
        push_history(&mut self.net_tx_history, self.net_tx_rate);
        push_history(&mut self.disk_read_history, self.disk_read_rate);
        push_history(&mut self.disk_write_history, self.disk_write_rate);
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
    pub status_message: Option<(String, f32)>, // (message, timer)
    user_map: HashMap<u32, String>,
    last_refresh: Instant,
    prev_proc_cpu: HashMap<u32, u64>,
}

impl TaskManager {
    pub fn new() -> Self {
        let user_map = load_user_map();
        let telemetry = SystemTelemetry::new();

        Self {
            tab: TaskManagerTab::Processes,
            telemetry,
            processes: Vec::new(),
            filtered_processes: Vec::new(),
            selected_pid: None,
            search_query: String::new(),
            sort_by: ProcessSortBy::Cpu,
            sort_ascending: false,
            status_message: None,
            user_map,
            last_refresh: Instant::now() - std::time::Duration::from_secs(5),
            prev_proc_cpu: HashMap::new(),
        }
    }

    pub fn update(&mut self, dt: f32) {
        if let Some((_, ref mut timer)) = self.status_message {
            *timer -= dt;
            if *timer <= 0.0 {
                self.status_message = None;
            }
        }

        // Refresh stats every 1.0 second
        if self.last_refresh.elapsed().as_secs_f32() >= 1.0 {
            self.last_refresh = Instant::now();
            self.telemetry.refresh();
            self.refresh_processes();
            self.apply_process_filter_and_sort();
        }
    }

    pub fn refresh_processes(&mut self) {
        let mem_total = self.telemetry.mem_total.max(1);
        let mut new_list = Vec::new();

        if let Ok(entries) = fs::read_dir("/proc") {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                if let Ok(pid) = name_str.parse::<u32>() {
                    let proc_dir = entry.path();
                    if let Some(item) = read_process_item(pid, &proc_dir, &self.user_map, mem_total, &mut self.prev_proc_cpu) {
                        new_list.push(item);
                    }
                }
            }
        }

        self.processes = new_list;
    }

    pub fn apply_process_filter_and_sort(&mut self) {
        let query = self.search_query.to_lowercase();
        self.filtered_processes.clear();

        for (idx, proc) in self.processes.iter().enumerate() {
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

    // ==========================================
    // MAIN TASK MANAGER VIEW RENDERER
    // ==========================================
    pub fn render(&mut self, ui: &mut Ui, p: &AnimePalette, _total_time: f64) {
        // 1. Task Manager Sub-Navigation Bar
        ui.horizontal_wrapped(|ui| {
            let tabs = [
                (TaskManagerTab::Processes, "⚡ Active Processes"),
                (TaskManagerTab::Performance, "📈 TMOG Telemetry & Graphs"),
                (TaskManagerTab::Disks, "💾 Storage & Disks"),
                (TaskManagerTab::SystemInfo, "ℹ️ Hardware & Specs"),
            ];

            for (tab, title) in tabs {
                let is_active = self.tab == tab;
                let btn = if is_active {
                    Button::new(RichText::new(title).color(Color32::BLACK).strong()).fill(p.accent_cyan)
                } else {
                    Button::new(RichText::new(title).color(p.text_primary)).fill(p.bg_card)
                };

                if ui.add(btn).clicked() {
                    self.tab = tab;
                }
            }

            ui.add_space(12.0);

            // Toast / Signal Status Message
            if let Some((ref msg, _)) = self.status_message {
                ui.label(RichText::new(msg).font(FontId::proportional(12.5)).color(p.accent_pink).strong());
            }
        });

        ui.add_space(8.0);
        ui.separator();

        // 2. Render Selected Tab
        match self.tab {
            TaskManagerTab::Processes => self.render_processes_tab(ui, p),
            TaskManagerTab::Performance => self.render_performance_tab(ui, p),
            TaskManagerTab::Disks => self.render_disks_tab(ui, p),
            TaskManagerTab::SystemInfo => self.render_system_info_tab(ui, p),
        }
    }

    fn render_processes_tab(&mut self, ui: &mut Ui, p: &AnimePalette) {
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

        // B) Sortable Column Headers
        ui.horizontal(|ui| {
            let headers = [
                (ProcessSortBy::Pid, "PID", 65.0),
                (ProcessSortBy::Name, "Process Name", 180.0),
                (ProcessSortBy::User, "User", 90.0),
                (ProcessSortBy::Cpu, "CPU %", 80.0),
                (ProcessSortBy::Memory, "Memory (RSS)", 110.0),
                (ProcessSortBy::Threads, "Threads", 65.0),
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

                let resp = ui.add_sized([width, 22.0], egui::Button::new(RichText::new(label_text).color(color).font(FontId::proportional(12.0))));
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
        let row_height = 24.0;
        let num_rows = self.filtered_processes.len();
        let mut clicked_pid: Option<u32> = None;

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

                        let painter = ui.painter_at(rect);
                        if bg_tint != Color32::TRANSPARENT {
                            painter.rect_filled(rect, Rounding::same(4.0), bg_tint);
                        }
                        if is_selected {
                            painter.rect_stroke(rect, Rounding::same(4.0), Stroke::new(1.0_f32, p.accent_pink));
                        }

                        let y = rect.center().y;

                        // 1. PID
                        painter.text(Pos2::new(rect.left() + 6.0, y), Align2::LEFT_CENTER, proc.pid.to_string(), FontId::monospace(11.5), p.accent_cyan);

                        // 2. Name
                        let disp_name = if proc.name.len() > 22 {
                            format!("{}...", &proc.name[..19])
                        } else {
                            proc.name.clone()
                        };
                        painter.text(Pos2::new(rect.left() + 75.0, y), Align2::LEFT_CENTER, disp_name, FontId::proportional(12.0), p.text_primary);

                        // 3. User
                        painter.text(Pos2::new(rect.left() + 260.0, y), Align2::LEFT_CENTER, &proc.user, FontId::proportional(11.5), p.accent_yellow);

                        // 4. CPU %
                        let cpu_color = if proc.cpu_percent > 50.0 {
                            p.accent_red
                        } else if proc.cpu_percent > 15.0 {
                            p.accent_yellow
                        } else {
                            p.accent_green
                        };
                        painter.text(Pos2::new(rect.left() + 355.0, y), Align2::LEFT_CENTER, format!("{:>5.1}%", proc.cpu_percent), FontId::monospace(11.5), cpu_color);

                        // 5. Memory RSS
                        let mem_str = format!("{:<9} ({:.1}%)", format_bytes(proc.mem_bytes), proc.mem_percent);
                        painter.text(Pos2::new(rect.left() + 440.0, y), Align2::LEFT_CENTER, mem_str, FontId::monospace(11.0), p.text_primary);

                        // 6. Threads
                        painter.text(Pos2::new(rect.left() + 555.0, y), Align2::LEFT_CENTER, proc.threads.to_string(), FontId::monospace(11.0), p.text_muted);

                        // 7. State Badge
                        let state_badge = proc.state.badge();
                        let state_col = proc.state.color(p);
                        painter.text(Pos2::new(rect.left() + 625.0, y), Align2::LEFT_CENTER, state_badge, FontId::proportional(11.0), state_col);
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
    }

    fn render_performance_tab(&mut self, ui: &mut Ui, p: &AnimePalette) {
        ScrollArea::vertical().show(ui, |ui| {
            // A) Summary Cards (Top Row)
            ui.horizontal_wrapped(|ui| {
                let mem_pct = (self.telemetry.mem_used as f32 / self.telemetry.mem_total as f32 * 100.0).clamp(0.0, 100.0);
                let swap_pct = if self.telemetry.swap_total > 0 {
                    (self.telemetry.swap_used as f32 / self.telemetry.swap_total as f32 * 100.0).clamp(0.0, 100.0)
                } else {
                    0.0
                };

                render_stat_card(ui, p, "⚡ CPU Total", &format!("{:.1}%", self.telemetry.total_cpu_percent), p.accent_pink);
                render_stat_card(ui, p, "🧠 RAM Used", &format!("{:.1}% ({})", mem_pct, format_bytes(self.telemetry.mem_used)), p.accent_purple);
                render_stat_card(ui, p, "🔄 Swap", &format!("{:.1}% ({})", swap_pct, format_bytes(self.telemetry.swap_used)), p.accent_cyan);
                render_stat_card(ui, p, "🌐 Net Download", &format!("{:.1} KB/s", self.telemetry.net_rx_rate), p.accent_green);
                render_stat_card(ui, p, "🌐 Net Upload", &format!("{:.1} KB/s", self.telemetry.net_tx_rate), p.accent_yellow);
                render_stat_card(ui, p, "📖 Disk Read", &format!("{:.1} KB/s", self.telemetry.disk_read_rate), p.accent_cyan);
                render_stat_card(ui, p, "✍ Disk Write", &format!("{:.1} KB/s", self.telemetry.disk_write_rate), p.accent_pink);
            });

            ui.add_space(10.0);

            // B) Real-time Rolling Graphs (TMOG 60-second telemetry)
            ui.columns(2, |cols| {
                // Left Column: CPU & Network
                cols[0].vertical(|ui| {
                    render_sparkline_graph(
                        ui,
                        p,
                        "📈 CPU Utilization History (60s)",
                        &format!("{:.1}%", self.telemetry.total_cpu_percent),
                        &self.telemetry.cpu_history,
                        100.0,
                        p.accent_pink,
                        125.0,
                    );

                    ui.add_space(8.0);

                    let net_max = self.telemetry.net_rx_history.iter().copied().fold(100.0_f32, f32::max);
                    render_sparkline_graph(
                        ui,
                        p,
                        "🌐 Network Download Throughput (KB/s)",
                        &format!("{:.1} KB/s", self.telemetry.net_rx_rate),
                        &self.telemetry.net_rx_history,
                        net_max,
                        p.accent_green,
                        125.0,
                    );
                });

                // Right Column: Memory & Disk
                cols[1].vertical(|ui| {
                    let mem_pct = (self.telemetry.mem_used as f32 / self.telemetry.mem_total as f32 * 100.0).clamp(0.0, 100.0);
                    render_sparkline_graph(
                        ui,
                        p,
                        "🧠 Memory Usage History (60s)",
                        &format!("{:.1}% ({} / {})", mem_pct, format_bytes(self.telemetry.mem_used), format_bytes(self.telemetry.mem_total)),
                        &self.telemetry.mem_history,
                        100.0,
                        p.accent_purple,
                        125.0,
                    );

                    ui.add_space(8.0);

                    let disk_max = self.telemetry.disk_read_history.iter().copied().fold(100.0_f32, f32::max);
                    render_sparkline_graph(
                        ui,
                        p,
                        "💾 Disk Read Throughput (KB/s)",
                        &format!("{:.1} KB/s", self.telemetry.disk_read_rate),
                        &self.telemetry.disk_read_history,
                        disk_max,
                        p.accent_cyan,
                        125.0,
                    );
                });
            });

            ui.add_space(12.0);

            // C) Per-Core CPU Gauges
            ui.label(RichText::new("⚡ Per-Core Logical Processor Utilization").font(FontId::proportional(14.0)).color(p.accent_cyan).strong());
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

    fn render_disks_tab(&mut self, ui: &mut Ui, p: &AnimePalette) {
        ScrollArea::vertical().show(ui, |ui| {
            ui.label(RichText::new("💾 Mounted Storage Volumes & Partitions").font(FontId::proportional(15.0)).color(p.accent_cyan).strong());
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
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("📁 Mount: {}", part.mount_point)).font(FontId::proportional(14.0)).color(p.accent_pink).strong());
                            ui.separator();
                            ui.label(format!("Device: {}", part.device));
                            ui.separator();
                            ui.label(format!("FS: {}", part.fs_type));

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.colored_label(bar_color, format!("{:.1}% Used ({})", pct * 100.0, format_bytes(part.used_bytes)));
                            });
                        });

                        ui.add_space(4.0);
                        ui.add(ProgressBar::new(pct).fill(bar_color).desired_height(10.0));

                        ui.horizontal(|ui| {
                            ui.label(format!("Total: {}", format_bytes(part.total_bytes)));
                            ui.separator();
                            ui.colored_label(p.accent_green, format!("Free Space: {}", format_bytes(part.free_bytes)));
                        });
                    });

                ui.add_space(6.0);
            }
        });
    }

    fn render_system_info_tab(&mut self, ui: &mut Ui, p: &AnimePalette) {
        ScrollArea::vertical().show(ui, |ui| {
            ui.label(RichText::new("ℹ️ System Architecture & Hardware Specs").font(FontId::proportional(15.0)).color(p.accent_purple).strong());
            ui.add_space(10.0);

            let specs = [
                ("🐧 Operating System", self.telemetry.os_name.clone()),
                ("⚙️ Linux Kernel", self.telemetry.kernel_release.clone()),
                ("🏠 Hostname", self.telemetry.hostname.clone()),
                ("⚡ CPU Processor", self.telemetry.cpu_model.clone()),
                ("🧵 Logical CPU Cores", format!("{} Threads / Cores", self.telemetry.core_count)),
                ("🧠 Total System RAM", format_bytes(self.telemetry.mem_total)),
                ("🔄 Total Swap Space", format_bytes(self.telemetry.swap_total)),
                ("⏱️ System Uptime", format_uptime(self.telemetry.uptime_secs)),
                ("📊 Load Average (1m, 5m, 15m)", format!("{:.2}, {:.2}, {:.2}", self.telemetry.load_avg.0, self.telemetry.load_avg.1, self.telemetry.load_avg.2)),
            ];

            for (label, val) in specs {
                egui::Frame::none()
                    .fill(p.bg_card)
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.colored_label(p.accent_cyan, label);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.colored_label(p.text_primary, RichText::new(val).strong());
                            });
                        });
                    });
                ui.add_space(4.0);
            }
        });
    }
}

fn render_stat_card(ui: &mut Ui, p: &AnimePalette, title: &str, val: &str, color: Color32) {
    egui::Frame::none()
        .fill(p.bg_card)
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_premultiplied(color.r(), color.g(), color.b(), 60)))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.colored_label(p.text_muted, title);
                ui.colored_label(color, RichText::new(val).font(FontId::monospace(13.5)).strong());
            });
        });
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

fn read_cpu_info() -> (String, usize) {
    let mut model = "Unknown Processor".to_string();
    let mut count = 0;

    if let Ok(content) = fs::read_to_string("/proc/cpuinfo") {
        for line in content.lines() {
            if line.starts_with("model name") {
                if let Some(name) = line.split(':').nth(1) {
                    if model == "Unknown Processor" {
                        model = name.trim().to_string();
                    }
                }
            } else if line.starts_with("processor") {
                count += 1;
            }
        }
    }

    (model, count.max(1))
}

fn read_host_info() -> (String, String, String) {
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

    (os_name, kernel, host)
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
// TMOG-STYLE ANIME SPARKLINE GRAPH PAINTER
// ==========================================
pub fn render_sparkline_graph(
    ui: &mut Ui,
    p: &AnimePalette,
    title: &str,
    current_label: &str,
    data: &VecDeque<f32>,
    max_val: f32,
    line_color: Color32,
    height: f32,
) {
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
        FontId::proportional(12.5),
        p.text_primary,
    );
    painter.text(
        Pos2::new(rect.right() - 10.0, rect.top() + 8.0),
        Align2::RIGHT_TOP,
        current_label,
        FontId::monospace(13.0),
        line_color,
    );

    // 3. Graph area
    let graph_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 8.0, rect.top() + 28.0),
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
}
