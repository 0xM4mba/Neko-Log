use egui::{
    vec2, Align, CentralPanel, Color32, Context, FontId, Layout,
    Pos2, RichText, Rounding, ScrollArea, Stroke, TextEdit, TextStyle, TopBottomPanel,
};
use regex::Regex;
use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use crate::file_dialog::AnimeFileDialog;
use crate::log_entry::{LogLevel, LogEntry};
use crate::log_source::{LogSourceManager, SourceKind};
use crate::mascot::AnimeMascot;
use crate::particles::ParticleSystem;
use crate::task_manager::{TaskManager, TaskManagerTab};
use crate::theme::{configure_egui_style, ThemeMode};
use crate::updater::{restart_application, UpdateInfo, UpdateManager, UpdateStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Logs,
    TaskManager,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Appearance,
    General,
    Performance,
    Processes,
    About,
}

pub struct NekoLogApp {
    // Mode & UI chrome
    pub mode: AppMode,
    pub task_mgr: TaskManager,
    show_sidebar: bool,
    show_settings: bool,
    settings_tab: SettingsTab,
    show_run_task: bool,
    run_task_cmd: String,
    default_mode: AppMode,

    // Theme & Visuals
    theme_mode: ThemeMode,
    pub text_scale: f32,
    particles: ParticleSystem,
    mascot: AnimeMascot,

    // Logs & Filter state
    entries: Vec<LogEntry>,
    filtered_indices: Vec<usize>,
    selected_entry_idx: Option<usize>,
    bookmarked_indices: HashSet<usize>,
    show_bookmarked_only: bool,
    search_query: String,
    use_regex: bool,
    level_filters: HashSet<LogLevel>,
    selected_service_filter: Option<String>,
    auto_scroll_to_bottom: bool,

    // Log Source
    log_mgr: LogSourceManager,
    discovered_logs: Vec<PathBuf>,
    file_dialog: AnimeFileDialog,

    // Auto-Updater
    pub updater: UpdateManager,

    // Statistics & Timing
    error_count: usize,
    warn_count: usize,
    last_frame_time: Instant,
    total_time: f64,
    notification: Option<(String, f32)>, // (message, remaining_seconds)
    lines_per_second: f32,
    lines_received_in_second: usize,
    second_timer: f32,
}

impl NekoLogApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let theme_mode = ThemeMode::SakuraCyberpunk;
        let text_scale = 1.0_f32;
        configure_egui_style(&cc.egui_ctx, theme_mode, text_scale);

        let mut level_filters = HashSet::new();
        level_filters.insert(LogLevel::Fatal);
        level_filters.insert(LogLevel::Critical);
        level_filters.insert(LogLevel::Error);
        level_filters.insert(LogLevel::Warn);
        level_filters.insert(LogLevel::Notice);
        level_filters.insert(LogLevel::Info);
        level_filters.insert(LogLevel::Debug);
        level_filters.insert(LogLevel::Trace);
        level_filters.insert(LogLevel::Unknown);

        let discovered_logs = LogSourceManager::discover_system_logs();
        let mut log_mgr = LogSourceManager::new();

        // Default to journalctl if available, or first readable log, or anime demo
        let initial_source = SourceKind::JournalAll;
        log_mgr.switch_source(initial_source, true);

        let mut task_mgr = TaskManager::new();
        task_mgr.telemetry.refresh();
        task_mgr.refresh_processes();
        task_mgr.apply_process_filter_and_sort();

        Self {
            mode: AppMode::Logs,
            task_mgr,
            show_sidebar: true,
            show_settings: false,
            settings_tab: SettingsTab::Appearance,
            show_run_task: false,
            run_task_cmd: String::new(),
            default_mode: AppMode::Logs,

            theme_mode,
            text_scale,
            particles: ParticleSystem::new(),
            mascot: AnimeMascot::new(),

            entries: Vec::new(),
            filtered_indices: Vec::new(),
            selected_entry_idx: None,
            bookmarked_indices: HashSet::new(),
            show_bookmarked_only: false,
            search_query: String::new(),
            use_regex: false,
            level_filters,
            selected_service_filter: None,
            auto_scroll_to_bottom: true,

            log_mgr,
            discovered_logs,
            file_dialog: AnimeFileDialog::new(),
            updater: {
                let mut u = UpdateManager::new();
                u.start_check(); // Auto-check updates on startup in background
                u
            },

            error_count: 0,
            warn_count: 0,
            last_frame_time: Instant::now(),
            total_time: 0.0,
            notification: Some(("🌸 Welcome to NekoLog! Streaming live system logs nya~ ✨".into(), 5.0)),
            lines_per_second: 0.0,
            lines_received_in_second: 0,
            second_timer: 0.0,
        }
    }

    fn recompute_filters(&mut self) {
        let regex_opt = if self.use_regex && !self.search_query.is_empty() {
            Regex::new(&format!("(?i){}", self.search_query)).ok()
        } else {
            None
        };

        let query_lower = self.search_query.to_lowercase();

        self.filtered_indices.clear();
        for (idx, entry) in self.entries.iter().enumerate() {
            // Bookmark-only filter
            if self.show_bookmarked_only && !self.bookmarked_indices.contains(&idx) {
                continue;
            }

            // Level filter
            if !self.level_filters.contains(&entry.level) {
                continue;
            }

            // Service filter
            if let Some(ref svc) = self.selected_service_filter {
                if !entry.service.eq_ignore_ascii_case(svc) {
                    continue;
                }
            }

            // Search query filter
            if !self.search_query.is_empty() {
                if let Some(ref re) = regex_opt {
                    if !re.is_match(&entry.message) && !re.is_match(&entry.service) {
                        continue;
                    }
                } else {
                    let msg_match = entry.message.to_lowercase().contains(&query_lower);
                    let svc_match = entry.service.to_lowercase().contains(&query_lower);
                    let raw_match = entry.raw.to_lowercase().contains(&query_lower);
                    if !msg_match && !svc_match && !raw_match {
                        continue;
                    }
                }
            }

            self.filtered_indices.push(idx);
        }
    }

    fn export_logs_json(&mut self) {
        let logs_to_export: Vec<&LogEntry> = self
            .filtered_indices
            .iter()
            .filter_map(|&idx| self.entries.get(idx))
            .collect();

        if let Ok(json_str) = serde_json::to_string_pretty(&logs_to_export) {
            let export_path = "nekolog_export.json";
            if std::fs::write(export_path, json_str).is_ok() {
                self.notification = Some((
                    format!("🌸 Exported {} logs to {}! ✨", logs_to_export.len(), export_path),
                    5.0,
                ));
            } else {
                self.notification = Some(("⚠️ Failed to write export file".into(), 4.0));
            }
        }
    }

    fn export_logs_text(&mut self) {
        let mut out = String::new();
        for &idx in &self.filtered_indices {
            if let Some(entry) = self.entries.get(idx) {
                out.push_str(&entry.raw);
                out.push('\n');
            }
        }

        let export_path = "nekolog_export.txt";
        if std::fs::write(export_path, out).is_ok() {
            self.notification = Some((
                format!("📄 Exported {} lines to {}! ✨", self.filtered_indices.len(), export_path),
                5.0,
            ));
        } else {
            self.notification = Some(("⚠️ Failed to write export file".into(), 4.0));
        }
    }
}

impl eframe::App for NekoLogApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = (now - self.last_frame_time).as_secs_f32().min(0.1);
        self.last_frame_time = now;
        self.total_time += dt as f64;

        // Animate particles & background
        self.particles.update(dt, ctx.screen_rect(), self.total_time);

        // Update notification timer
        if let Some((_, ref mut timer)) = self.notification {
            *timer -= dt;
            if *timer <= 0.0 {
                self.notification = None;
            }
        }

        // Velocity tracking
        self.second_timer += dt;
        if self.second_timer >= 1.0 {
            self.lines_per_second = self.lines_received_in_second as f32 / self.second_timer;
            self.lines_received_in_second = 0;
            self.second_timer = 0.0;
        }

        // Poll new log entries from background worker
        let new_entries = self.log_mgr.poll_new_entries();
        if !new_entries.is_empty() {
            self.lines_received_in_second += new_entries.len();
            for entry in new_entries {
                if matches!(entry.level, LogLevel::Error | LogLevel::Critical | LogLevel::Fatal) {
                    self.error_count += 1;
                } else if entry.level == LogLevel::Warn {
                    self.warn_count += 1;
                }
                self.entries.push(entry);
            }
            self.recompute_filters();
        }

        // Update mascot state and task manager
        self.task_mgr.update(dt);

        let (mascot_err, mascot_warn) = if self.mode == AppMode::TaskManager {
            let cpu = self.task_mgr.telemetry.total_cpu_percent;
            let mem_pct = (self.task_mgr.telemetry.mem_used as f32 / self.task_mgr.telemetry.mem_total as f32 * 100.0).clamp(0.0, 100.0);
            let proc_count = self.task_mgr.processes.len();
            let cpu_temp = self.task_mgr.telemetry.cpu_details.package_temp_c.unwrap_or(0.0);
            let max_gpu_temp = self.task_mgr.telemetry.gpus.iter().filter_map(|g| g.temp_c).fold(0.0_f32, f32::max);
            let peak_temp = cpu_temp.max(max_gpu_temp);

            let errs = if cpu > 85.0 || mem_pct > 90.0 || peak_temp >= 85.0 { 1 } else { 0 };
            let warns = if cpu > 65.0 || mem_pct > 75.0 || peak_temp >= 72.0 { 1 } else { 0 };

            self.mascot.update(dt, errs, warns, proc_count);
            if self.mascot.speech_timer >= 7.8 {
                if peak_temp >= 85.0 {
                    self.mascot.speech_text = format!("Hyaaa! System temp is {:.1}°C! Check Thermals & Heat to cool down! 🔥ヽ(ﾟДﾟ)ﾉ", peak_temp);
                } else if cpu > 85.0 {
                    self.mascot.speech_text = format!("Hyaaa! CPU is at {:.1}%! Tasks are cooking nya~ (ノ°Д°）ノ", cpu);
                } else if mem_pct > 85.0 {
                    self.mascot.speech_text = format!("RAM usage is at {:.1}%! Don't let OOM killer wake up! ヽ(ﾟДﾟ)ﾉ", mem_pct);
                } else if peak_temp >= 72.0 {
                    self.mascot.speech_text = format!("Warm system alert ({:.1}°C)! Keeping an eye on cooling sensors~ (；^ω^)", peak_temp);
                } else {
                    self.mascot.speech_text = format!("All {} processes running cool! CPU: {:.1}% | {:.1}°C nya~ ✨", proc_count, cpu, peak_temp);
                }
            }
            (errs, warns)
        } else {
            self.mascot.update(dt, self.error_count, self.warn_count, self.entries.len());
            (self.error_count, self.warn_count)
        };

        // Update auto-updater background tasks
        self.updater.update();

        // Keyboard shortcuts for text size adjustment: Ctrl + Plus/Minus/0
        let mut scale_changed = false;
        ctx.input(|i| {
            if i.modifiers.ctrl {
                if i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals) {
                    self.text_scale = (self.text_scale + 0.1).clamp(0.75, 1.60);
                    scale_changed = true;
                } else if i.key_pressed(egui::Key::Minus) {
                    self.text_scale = (self.text_scale - 0.1).clamp(0.75, 1.60);
                    scale_changed = true;
                } else if i.key_pressed(egui::Key::Num0) {
                    self.text_scale = 1.0;
                    scale_changed = true;
                }
            }
        });
        if scale_changed {
            configure_egui_style(ctx, self.theme_mode, self.text_scale);
        }

        let s = self.text_scale.clamp(0.75, 1.60);
        let p = self.theme_mode.palette();

        // 1. TOP HEADER PANEL (Responsive multi-row layout without overlapping)
        TopBottomPanel::top("top_header_panel")
            .frame(egui::Frame::none().fill(p.bg_panel).inner_margin(egui::Margin::symmetric(14.0, 8.0)))
            .show(ctx, |ui| {
                // Row 1: Brand, Mode Switcher, Text Size, and Theme/Updater Controls (Wrapped to prevent overlap!)
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("🌸 NEKO-LOG // ログニャン")
                            .font(FontId::proportional(17.0 * s))
                            .color(p.accent_pink)
                            .strong(),
                    );

                    ui.add_space(6.0);

                    // Mode Switcher Buttons
                    let logs_active = self.mode == AppMode::Logs;
                    let tm_active = self.mode == AppMode::TaskManager;

                    let logs_btn = egui::Button::new(
                        RichText::new("📜 Logs Viewer")
                            .color(if logs_active { Color32::BLACK } else { p.text_primary })
                            .font(FontId::proportional(12.0 * s))
                            .strong(),
                    ).fill(if logs_active { p.accent_pink } else { p.bg_card });

                    let tm_btn = egui::Button::new(
                        RichText::new("⚡ Neko Manager")
                            .color(if tm_active { Color32::BLACK } else { p.text_primary })
                            .font(FontId::proportional(12.0 * s))
                            .strong(),
                    ).fill(if tm_active { p.accent_cyan } else { p.bg_card });

                    if ui.add(logs_btn).clicked() {
                        self.mode = AppMode::Logs;
                    }
                    if ui.add(tm_btn).clicked() {
                        self.mode = AppMode::TaskManager;
                    }

                    // Show subtitle only if width is sufficient to avoid crowding
                    if ui.available_width() > 540.0 {
                        let sub = if self.mode == AppMode::Logs {
                            "Linux System Log Inspector"
                        } else {
                            "Neko Manager & Hardware Monitor"
                        };
                        ui.label(
                            RichText::new(sub)
                                .font(FontId::proportional(11.5 * s))
                                .color(p.text_muted),
                        );
                    }

                    ui.separator();

                    // Text Size Controls (A- / % / A+)
                    if ui.button(RichText::new("A-").font(FontId::proportional(11.5 * s)).strong())
                        .on_hover_text("Decrease text size (Ctrl + -)")
                        .clicked()
                    {
                        self.text_scale = ((self.text_scale - 0.1).clamp(0.75, 1.60) * 100.0).round() / 100.0;
                        configure_egui_style(ctx, self.theme_mode, self.text_scale);
                    }
                    if ui.button(RichText::new(format!("{:.0}%", s * 100.0)).font(FontId::monospace(11.5 * s)))
                        .on_hover_text("Reset text size to 100% (Ctrl + 0)")
                        .clicked()
                    {
                        self.text_scale = 1.0;
                        configure_egui_style(ctx, self.theme_mode, self.text_scale);
                    }
                    if ui.button(RichText::new("A+").font(FontId::proportional(12.5 * s)).strong())
                        .on_hover_text("Increase text size (Ctrl + +)")
                        .clicked()
                    {
                        self.text_scale = ((self.text_scale + 0.1).clamp(0.75, 1.60) * 100.0).round() / 100.0;
                        configure_egui_style(ctx, self.theme_mode, self.text_scale);
                    }

                    ui.separator();

                    // Update Indicator Button
                    match &self.updater.status {
                        UpdateStatus::UpdateAvailable(info) => {
                            let pulse = ((self.total_time * 5.0).sin().abs()) as f32;
                            let btn_color = Color32::from_rgb(
                                (100.0 + 155.0 * pulse) as u8,
                                255,
                                (150.0 + 105.0 * pulse) as u8,
                            );
                            let btn = egui::Button::new(
                                RichText::new(format!("✨ Update: v{}!", info.version))
                                    .color(Color32::BLACK)
                                    .strong(),
                            ).fill(btn_color);
                            if ui.add(btn).clicked() {
                                self.updater.show_update_dialog = true;
                            }
                        }
                        UpdateStatus::Downloading { progress, .. } => {
                            let btn = egui::Button::new(format!("⬇️ {:.0}%", progress * 100.0)).fill(p.accent_purple);
                            if ui.add(btn).clicked() {
                                self.updater.show_update_dialog = true;
                            }
                        }
                        UpdateStatus::ReadyToRestart { .. } => {
                            let btn = egui::Button::new(
                                RichText::new("🔄 Restart App!")
                                    .color(Color32::BLACK)
                                    .strong(),
                            ).fill(p.accent_cyan);
                            if ui.add(btn).clicked() {
                                self.updater.show_update_dialog = true;
                            }
                        }
                        _ => {
                            if ui.button("🔄 Check Update").clicked() {
                                self.updater.start_check();
                                self.updater.show_update_dialog = true;
                            }
                        }
                    }

                    // Theme Mode Selector
                    egui::ComboBox::from_id_salt("theme_selector")
                        .selected_text(self.theme_mode.name())
                        .show_ui(ui, |ui| {
                            for theme in ThemeMode::ALL {
                                if ui.selectable_value(&mut self.theme_mode, theme, theme.name()).clicked() {
                                    configure_egui_style(ctx, self.theme_mode, self.text_scale);
                                }
                            }
                        });

                    // Particle Toggle
                    let petal_label = if self.particles.enabled {
                        "🌸 Petals: ON"
                    } else {
                        "🌸 Petals: OFF"
                    };
                    if ui.button(petal_label).clicked() {
                        self.particles.enabled = !self.particles.enabled;
                    }
                });

                ui.add_space(5.0);

                // Row 2: Mode-Specific Actions (horizontal_wrapped prevents ANY collision/overlap on resize!)
                ui.horizontal_wrapped(|ui| {
                    if self.mode == AppMode::Logs {
                        // Animated Live Status Beacon
                        let is_streaming = self.log_mgr.is_streaming;
                        let pulse = ((self.total_time * 4.0).sin().abs()) as f32;
                        let beacon_color = if is_streaming {
                            Color32::from_rgb(
                                (80.0 + 175.0 * pulse) as u8,
                                250,
                                (120.0 + 130.0 * pulse) as u8,
                            )
                        } else {
                            Color32::from_rgb(255, 120, 120)
                        };

                        let status_badge = if is_streaming {
                            "● LIVE STREAMING"
                        } else {
                            "■ PAUSED"
                        };
                        ui.label(
                            RichText::new(status_badge)
                                .font(FontId::proportional(11.5 * s))
                                .color(beacon_color)
                                .strong(),
                        );

                        // Live Follow Toggle Button
                        let follow_label = if self.log_mgr.is_streaming {
                            "⏸ Pause Stream"
                        } else {
                            "▶ Follow Live"
                        };
                        if ui.button(follow_label).clicked() {
                            let new_state = !self.log_mgr.is_streaming;
                            let src = self.log_mgr.current_source.clone();
                            self.log_mgr.switch_source(src, new_state);
                        }

                        // Refresh Button
                        if ui.button("🔄 Reload").clicked() {
                            let src = self.log_mgr.current_source.clone();
                            let stream = self.log_mgr.is_streaming;
                            self.entries.clear();
                            self.bookmarked_indices.clear();
                            self.error_count = 0;
                            self.warn_count = 0;
                            self.log_mgr.switch_source(src, stream);
                        }

                        // Clear Button
                        if ui.button("🧹 Clear").clicked() {
                            self.entries.clear();
                            self.filtered_indices.clear();
                            self.bookmarked_indices.clear();
                            self.error_count = 0;
                            self.warn_count = 0;
                            self.selected_entry_idx = None;
                        }

                        ui.separator();

                        // Export Options
                        if ui.button("💾 Export JSON").clicked() {
                            self.export_logs_json();
                        }
                        if ui.button("📄 Export TXT").clicked() {
                            self.export_logs_text();
                        }
                    } else {
                        // Neko Manager Action & Quick Telemetry Ribbon
                        let cpu = self.task_mgr.telemetry.total_cpu_percent;
                        let mem_used_gib = self.task_mgr.telemetry.mem_used as f64 / 1024.0 / 1024.0 / 1024.0;
                        let mem_tot_gib = self.task_mgr.telemetry.mem_total as f64 / 1024.0 / 1024.0 / 1024.0;
                        let mem_pct = (self.task_mgr.telemetry.mem_used as f32 / self.task_mgr.telemetry.mem_total as f32 * 100.0).clamp(0.0, 100.0);

                        ui.label(
                            RichText::new("● NEKO MANAGER ACTIVE")
                                .font(FontId::proportional(11.5 * s))
                                .color(p.accent_green)
                                .strong(),
                        );

                        ui.separator();

                        let cpu_color = if cpu > 80.0 { p.accent_red } else if cpu > 50.0 { p.accent_yellow } else { p.accent_cyan };
                        ui.label(
                            RichText::new(format!("🖥️ CPU: {:.1}%", cpu))
                                .font(FontId::proportional(12.0 * s))
                                .color(cpu_color)
                                .strong(),
                        );

                        ui.separator();

                        ui.label(
                            RichText::new(format!("🧠 RAM: {:.1} / {:.1} GiB ({:.0}%)", mem_used_gib, mem_tot_gib, mem_pct))
                                .font(FontId::proportional(12.0 * s))
                                .color(p.accent_purple),
                        );

                        ui.separator();

                        if ui.button("🔄 Refresh Stats").clicked() {
                            self.task_mgr.telemetry.refresh();
                            self.task_mgr.refresh_processes();
                            self.task_mgr.apply_process_filter_and_sort();
                        }

                        if let Some(pid) = self.task_mgr.selected_pid {
                            ui.separator();
                            ui.colored_label(p.accent_pink, format!("Target PID: {}", pid));

                            if ui.button("🛑 Terminate (SIGTERM)").clicked() {
                                self.task_mgr.send_signal_to_process(pid, 15, "SIGTERM (15)");
                            }
                            if ui.button("🔥 Force Kill (SIGKILL)").clicked() {
                                self.task_mgr.send_signal_to_process(pid, 9, "SIGKILL (9)");
                            }
                        }
                    }

                    ui.separator();

                    // Sidebar Collapse Toggle
                    let sb_icon = if self.show_sidebar { "◀" } else { "▶" };
                    if ui.button(RichText::new(sb_icon).font(FontId::proportional(12.0 * s)))
                        .on_hover_text(if self.show_sidebar { "Hide Sidebar" } else { "Show Sidebar" })
                        .clicked()
                    {
                        self.show_sidebar = !self.show_sidebar;
                    }

                    // Run New Task button
                    if ui.button(RichText::new("▶ Run Task").font(FontId::proportional(11.5 * s)))
                        .on_hover_text("Launch a new command or application")
                        .clicked()
                    {
                        self.show_run_task = true;
                    }

                    // Floating Settings button
                    if ui.button(RichText::new("⚙ Settings").font(FontId::proportional(11.5 * s)))
                        .on_hover_text("Open floating Settings dialog")
                        .clicked()
                    {
                        self.show_settings = !self.show_settings;
                    }

                    ui.separator();

                    // Desktop Application Menu integration button
                    let is_menu = crate::updater::is_installed_in_menu();
                    let menu_btn_text = if is_menu {
                        "📌 In App Menu ✓"
                    } else {
                        "📌 Add to App Menu"
                    };
                    if ui.button(menu_btn_text).on_hover_text("Install or update NekoLog shortcut in your Linux Application Launcher menu").clicked() {
                        match crate::updater::install_to_desktop_menu() {
                            Ok(msg) => self.notification = Some((msg, 5.0)),
                            Err(e) => self.notification = Some((format!("⚠️ {}", e), 5.0)),
                        }
                    }
                });
            });

        // 2. BOTTOM STATUS BAR (Wrapped to prevent overlap on small screens)
        TopBottomPanel::bottom("bottom_status_panel")
            .frame(egui::Frame::none().fill(p.bg_panel).inner_margin(egui::Margin::symmetric(14.0, 6.0)))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if self.mode == AppMode::Logs {
                        ui.label(
                            RichText::new(format!("📊 Total: {} lines", self.entries.len()))
                                .font(FontId::proportional(12.0))
                                .color(p.text_primary),
                        );

                        ui.separator();

                        ui.label(
                            RichText::new(format!("🔍 Showing: {} lines", self.filtered_indices.len()))
                                .font(FontId::proportional(12.0))
                                .color(p.accent_cyan),
                        );

                        ui.separator();

                        ui.label(
                            RichText::new(format!("🔥 Errors: {}", self.error_count))
                                .font(FontId::proportional(12.0))
                                .color(if self.error_count > 0 { p.accent_red } else { p.text_muted }),
                        );

                        ui.separator();

                        ui.label(
                            RichText::new(format!("⚡ Warnings: {}", self.warn_count))
                                .font(FontId::proportional(12.0))
                                .color(if self.warn_count > 0 { p.accent_yellow } else { p.text_muted }),
                        );

                        ui.separator();

                        ui.label(
                            RichText::new(format!("⚡ Rate: {:.1} lines/s", self.lines_per_second))
                                .font(FontId::proportional(12.0))
                                .color(p.accent_green),
                        );

                        // Toast Notification Banner
                        if let Some((ref msg, _)) = self.notification {
                            ui.separator();
                            ui.label(
                                RichText::new(msg)
                                    .font(FontId::proportional(12.0))
                                    .color(p.accent_pink)
                                    .strong(),
                            );
                        }

                        ui.separator();

                        let kaomoji = if self.error_count > 0 {
                            "(ノ°Д°）ノ [Critical Alert!]"
                        } else if self.warn_count > 0 {
                            "(；^ω^) [Checking Warnings]"
                        } else {
                            "(✿◠‿◠) [All Nominal Nya~]"
                        };
                        ui.label(
                            RichText::new(kaomoji)
                                .font(FontId::proportional(12.0))
                                .color(p.accent_purple),
                        );

                        ui.separator();

                        ui.label(
                            RichText::new(format!("Source: {}", self.log_mgr.current_source.display_name()))
                                .font(FontId::proportional(11.5))
                                .color(p.text_muted),
                        );
                    } else {
                        // Task Manager Status Bar
                        let cpu = self.task_mgr.telemetry.total_cpu_percent;
                        let mem_used_gib = self.task_mgr.telemetry.mem_used as f64 / 1024.0 / 1024.0 / 1024.0;
                        let mem_tot_gib = self.task_mgr.telemetry.mem_total as f64 / 1024.0 / 1024.0 / 1024.0;

                        ui.label(
                            RichText::new(format!("📊 Processes: {} total ({} shown)", self.task_mgr.processes.len(), self.task_mgr.filtered_processes.len()))
                                .font(FontId::proportional(12.0))
                                .color(p.text_primary),
                        );

                        ui.separator();

                        ui.label(
                            RichText::new(format!("🖥️ CPU: {:.1}%", cpu))
                                .font(FontId::proportional(12.0))
                                .color(if cpu > 80.0 { p.accent_red } else if cpu > 50.0 { p.accent_yellow } else { p.accent_cyan }),
                        );

                        ui.separator();

                        ui.label(
                            RichText::new(format!("🧠 RAM: {:.1} / {:.1} GiB", mem_used_gib, mem_tot_gib))
                                .font(FontId::proportional(12.0))
                                .color(p.accent_purple),
                        );

                        ui.separator();

                        ui.label(
                            RichText::new(format!("🌐 Net: ↓ {:.1} KB/s  ↑ {:.1} KB/s", self.task_mgr.telemetry.net_rx_rate, self.task_mgr.telemetry.net_tx_rate))
                                .font(FontId::proportional(12.0))
                                .color(p.accent_green),
                        );

                        ui.separator();

                        ui.label(
                            RichText::new(format!("💾 Disk: R {:.1} KB/s  W {:.1} KB/s", self.task_mgr.telemetry.disk_read_rate, self.task_mgr.telemetry.disk_write_rate))
                                .font(FontId::proportional(12.0))
                                .color(p.accent_yellow),
                        );

                        if let Some((ref msg, _)) = self.task_mgr.status_message {
                            ui.separator();
                            ui.label(
                                RichText::new(msg)
                                    .font(FontId::proportional(12.0))
                                    .color(p.accent_pink)
                                    .strong(),
                            );
                        }

                        ui.separator();

                        let tm_kaomoji = if cpu > 85.0 {
                            "ヽ(ﾟДﾟ)ﾉ [High CPU Load!]"
                        } else if cpu > 60.0 {
                            "(；^ω^) [Working Hard!]"
                        } else {
                            "(★ω★) [System Cool & Fluffy]"
                        };
                        ui.label(
                            RichText::new(tm_kaomoji)
                                .font(FontId::proportional(12.0))
                                .color(p.accent_cyan),
                        );
                    }
                });
            });

        // 3. LEFT SIDEBAR PANEL (Collapsible: Sources, Filters, and Mascot)
        if self.show_sidebar {
        egui::SidePanel::left("left_sidebar_panel")
            .default_width(305.0)
            .width_range(260.0..=390.0)
            .frame(egui::Frame::none().fill(p.bg_dark).inner_margin(egui::Margin::symmetric(12.0, 10.0)))
            .show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    // A) Mascot Card Widget (common to both modes!)
                    self.mascot.render(
                        ui,
                        &p,
                        mascot_err,
                        mascot_warn,
                        self.total_time,
                        dt,
                    );

                    ui.add_space(10.0);
                    ui.separator();

                    if self.mode == AppMode::Logs {
                        // B) Quick Level Filter Badges
                        ui.label(
                            RichText::new("🎀 LOG SEVERITY FILTERS")
                                .font(FontId::proportional(12.5))
                                .color(p.accent_purple)
                                .strong(),
                        );

                        ui.horizontal(|ui| {
                            if ui.button("Select All").clicked() {
                                for lvl in [
                                    LogLevel::Fatal, LogLevel::Critical, LogLevel::Error,
                                    LogLevel::Warn, LogLevel::Notice, LogLevel::Info,
                                    LogLevel::Debug, LogLevel::Trace, LogLevel::Unknown,
                                ] {
                                    self.level_filters.insert(lvl);
                                }
                                self.recompute_filters();
                            }
                            if ui.button("🔥 Only Errors").clicked() {
                                self.level_filters.clear();
                                self.level_filters.insert(LogLevel::Error);
                                self.level_filters.insert(LogLevel::Critical);
                                self.level_filters.insert(LogLevel::Fatal);
                                self.recompute_filters();
                            }
                            if ui.button("⚡ Warn+Error").clicked() {
                                self.level_filters.clear();
                                self.level_filters.insert(LogLevel::Warn);
                                self.level_filters.insert(LogLevel::Error);
                                self.level_filters.insert(LogLevel::Critical);
                                self.level_filters.insert(LogLevel::Fatal);
                                self.recompute_filters();
                            }
                        });

                        ui.add_space(4.0);

                        // Level checkboxes with kawaii anime badges
                        let level_list = [
                            (LogLevel::Error, "🔥 [ERROR / CRIT]", p.accent_red),
                            (LogLevel::Warn, "⚡ [WARN / ALERT]", p.accent_yellow),
                            (LogLevel::Notice, "✨ [NOTICE / START]", p.accent_green),
                            (LogLevel::Info, "🌸 [INFO / NOMINAL]", p.accent_cyan),
                            (LogLevel::Debug, "🐾 [DEBUG TRACE]", p.accent_purple),
                        ];

                        for (lvl, label, color) in level_list {
                            let mut checked = self.level_filters.contains(&lvl);
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut checked, RichText::new(label).color(color)).changed() {
                                    if checked {
                                        self.level_filters.insert(lvl);
                                        if lvl == LogLevel::Error {
                                            self.level_filters.insert(LogLevel::Critical);
                                            self.level_filters.insert(LogLevel::Fatal);
                                        }
                                    } else {
                                        self.level_filters.remove(&lvl);
                                        if lvl == LogLevel::Error {
                                            self.level_filters.remove(&LogLevel::Critical);
                                            self.level_filters.remove(&LogLevel::Fatal);
                                        }
                                    }
                                    self.recompute_filters();
                                }
                            });
                        }

                        ui.add_space(10.0);
                        ui.separator();

                        // C) Log Sources Tree
                        ui.label(
                            RichText::new("📁 LOG SOURCES")
                                .font(FontId::proportional(12.5))
                                .color(p.accent_purple)
                                .strong(),
                        );

                        // Systemd Journal sources
                        ui.collapsing("📜 Systemd Journal (journalctl)", |ui| {
                            let sources = [
                                (SourceKind::JournalAll, "📜 All System Logs"),
                                (SourceKind::JournalErrors, "🔥 Errors Only (-p err)"),
                                (SourceKind::JournalCurrentBoot, "🚀 Current Boot (-b)"),
                                (SourceKind::JournalKernel, "🐧 Kernel Buffer (dmesg)"),
                            ];

                            for (src, title) in sources {
                                let is_active = self.log_mgr.current_source == src;
                                if ui.selectable_label(is_active, title).clicked() && !is_active {
                                    self.entries.clear();
                                    self.error_count = 0;
                                    self.warn_count = 0;
                                    self.selected_entry_idx = None;
                                    self.log_mgr.switch_source(src, true);
                                }
                            }
                        });

                        // Discovered /var/log/ files
                        ui.collapsing("📄 Linux Log Files (/var/log/)", |ui| {
                            if self.discovered_logs.is_empty() {
                                ui.colored_label(p.text_muted, "No standard /var/log readable without root");
                            } else {
                                for path in &self.discovered_logs {
                                    let src = SourceKind::SystemFile(path.clone());
                                    let is_active = self.log_mgr.current_source == src;
                                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                                    if ui.selectable_label(is_active, format!("📄 {}", name)).clicked() && !is_active {
                                        self.entries.clear();
                                        self.error_count = 0;
                                        self.warn_count = 0;
                                        self.selected_entry_idx = None;
                                        self.log_mgr.switch_source(src, true);
                                    }
                                }
                            }
                        });

                        // Custom file button
                        ui.horizontal(|ui| {
                            if ui.button("📂 Open Custom Log File...").clicked() {
                                self.file_dialog.open();
                            }
                        });

                        // Anime Demo Logs (Always available for testing & fun!)
                        let demo_src = SourceKind::AnimeDemo;
                        let is_demo_active = self.log_mgr.current_source == demo_src;
                        if ui.selectable_label(is_demo_active, "✨ NekoOS Kawaii Demo Logs").clicked() && !is_demo_active {
                            self.entries.clear();
                            self.error_count = 0;
                            self.warn_count = 0;
                            self.selected_entry_idx = None;
                            self.log_mgr.switch_source(demo_src, true);
                        }

                        ui.add_space(10.0);
                        ui.separator();

                        // D) Service Filter (Top Services)
                        ui.label(
                            RichText::new("🍙 ACTIVE UNITS / SERVICES")
                                .font(FontId::proportional(12.5))
                                .color(p.accent_purple)
                                .strong(),
                        );

                        if self.selected_service_filter.is_some() {
                            if ui.button("✖ Clear Service Filter").clicked() {
                                self.selected_service_filter = None;
                                self.recompute_filters();
                            }
                        }

                        // Extract unique services from recent entries
                        let mut top_services: Vec<String> = self
                            .entries
                            .iter()
                            .take(500)
                            .map(|e| e.service.clone())
                            .filter(|s| !s.is_empty())
                            .collect();
                        top_services.sort();
                        top_services.dedup();

                        for svc in top_services.iter().take(12) {
                            let is_sel = self.selected_service_filter.as_ref() == Some(svc);
                            if ui.selectable_label(is_sel, format!("🍙 {}", svc)).clicked() {
                                if is_sel {
                                    self.selected_service_filter = None;
                                } else {
                                    self.selected_service_filter = Some(svc.clone());
                                }
                                self.recompute_filters();
                            }
                        }
                    } else {
                        // Neko Manager Navigation & Telemetry Widgets
                        ui.label(
                            RichText::new("⚡ NEKO MANAGER NAVIGATION")
                                .font(FontId::proportional(12.5 * s))
                                .color(p.accent_purple)
                                .strong(),
                        );

                        let tabs = [
                            (TaskManagerTab::Summary, "🏠 Summary Dashboard"),
                            (TaskManagerTab::Processes, "⚡ Active Processes"),
                            (TaskManagerTab::Performance, "📈 CPU, GPU & Graphs"),
                            (TaskManagerTab::Thermals, "🌡️ Thermals & Heat"),
                            (TaskManagerTab::StartupApps, "🚀 Startup Apps"),
                            (TaskManagerTab::Users, "👥 Users & Sessions"),
                            (TaskManagerTab::Details, "🔬 Process Details"),
                            (TaskManagerTab::Services, "⚙️ System Services"),
                            (TaskManagerTab::Disks, "💾 Storage & Disks"),
                            (TaskManagerTab::SystemInfo, "ℹ️ CPU, GPU & Hardware"),
                        ];

                        for (tab, title) in tabs {
                            let is_active = self.task_mgr.tab == tab;
                            if ui.selectable_label(is_active, title).clicked() {
                                self.task_mgr.tab = tab;
                            }
                        }

                        ui.add_space(10.0);
                        ui.separator();

                        // Telemetry Quick Gauges
                        ui.label(
                            RichText::new("📊 SYSTEM GAUGES")
                                .font(FontId::proportional(12.5 * s))
                                .color(p.accent_cyan)
                                .strong(),
                        );

                        let cpu = self.task_mgr.telemetry.total_cpu_percent;
                        ui.horizontal(|ui| {
                            ui.label("CPU Total:");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.colored_label(if cpu > 80.0 { p.accent_red } else if cpu > 50.0 { p.accent_yellow } else { p.accent_green }, format!("{:.1}%", cpu));
                            });
                        });
                        ui.add(egui::ProgressBar::new(cpu / 100.0).fill(p.accent_cyan).desired_height(6.0));

                        if let Some(temp) = self.task_mgr.telemetry.cpu_details.package_temp_c {
                            ui.horizontal(|ui| {
                                ui.label("CPU Temp:");
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let t_col = if temp > 85.0 { p.accent_red } else if temp > 70.0 { p.accent_yellow } else { p.accent_green };
                                    ui.colored_label(t_col, format!("{:.1} °C", temp));
                                });
                            });
                        }

                        if let Some(mhz) = self.task_mgr.telemetry.cpu_details.cur_freq_mhz {
                            ui.horizontal(|ui| {
                                ui.label("CPU Clock:");
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.colored_label(p.accent_yellow, format!("{:.2} GHz", mhz / 1000.0));
                                });
                            });
                        }

                        ui.add_space(6.0);

                        let mem_pct = (self.task_mgr.telemetry.mem_used as f32 / self.task_mgr.telemetry.mem_total as f32).clamp(0.0, 1.0);
                        ui.horizontal(|ui| {
                            ui.label("Memory (RAM):");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.colored_label(p.accent_purple, format!("{:.1}%", mem_pct * 100.0));
                            });
                        });
                        ui.add(egui::ProgressBar::new(mem_pct).fill(p.accent_purple).desired_height(6.0));

                        ui.add_space(6.0);

                        if self.task_mgr.telemetry.swap_total > 0 {
                            let swap_pct = (self.task_mgr.telemetry.swap_used as f32 / self.task_mgr.telemetry.swap_total as f32).clamp(0.0, 1.0);
                            ui.horizontal(|ui| {
                                ui.label("Swap Space:");
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.colored_label(p.accent_yellow, format!("{:.1}%", swap_pct * 100.0));
                                });
                            });
                            ui.add(egui::ProgressBar::new(swap_pct).fill(p.accent_yellow).desired_height(6.0));
                        }

                        if !self.task_mgr.telemetry.gpus.is_empty() {
                            ui.add_space(8.0);
                            ui.separator();
                            ui.label(
                                RichText::new("🎮 GPU TELEMETRY")
                                    .font(FontId::proportional(12.5 * s))
                                    .color(p.accent_pink)
                                    .strong(),
                            );
                            for gpu in &self.task_mgr.telemetry.gpus {
                                let label = gpu.name.replace("NVIDIA GeForce ", "").replace("Laptop GPU", "");
                                ui.colored_label(p.accent_cyan, label.trim());
                                let mut stats = Vec::new();
                                if let Some(u) = gpu.utilization_pct {
                                    stats.push(format!("Load: {:.0}%", u));
                                }
                                if let Some(t) = gpu.temp_c {
                                    stats.push(format!("Temp: {:.0}°C", t));
                                }
                                if let (Some(used), Some(tot)) = (gpu.vram_used_mb, gpu.vram_total_mb) {
                                    stats.push(format!("VRAM: {}/{}MB", used, tot));
                                }
                                if !stats.is_empty() {
                                    ui.colored_label(p.text_muted, stats.join(" | "));
                                }
                            }
                        }

                        ui.add_space(10.0);
                        ui.separator();

                        // Quick Process Filters
                        ui.label(
                            RichText::new("🍙 PROCESS QUICK FILTERS")
                                .font(FontId::proportional(12.5 * s))
                                .color(p.accent_pink)
                                .strong(),
                        );

                        if ui.button("🔥 Top CPU Consumers").clicked() {
                            self.task_mgr.tab = TaskManagerTab::Processes;
                            self.task_mgr.sort_by = crate::task_manager::ProcessSortBy::Cpu;
                            self.task_mgr.sort_ascending = false;
                            self.task_mgr.apply_process_filter_and_sort();
                        }

                        if ui.button("🧠 Top Memory Consumers").clicked() {
                            self.task_mgr.tab = TaskManagerTab::Processes;
                            self.task_mgr.sort_by = crate::task_manager::ProcessSortBy::Memory;
                            self.task_mgr.sort_ascending = false;
                            self.task_mgr.apply_process_filter_and_sort();
                        }

                        if ui.button("🧵 Most Threads").clicked() {
                            self.task_mgr.tab = TaskManagerTab::Processes;
                            self.task_mgr.sort_by = crate::task_manager::ProcessSortBy::Threads;
                            self.task_mgr.sort_ascending = false;
                            self.task_mgr.apply_process_filter_and_sort();
                        }

                        if !self.task_mgr.search_query.is_empty() {
                            if ui.button("✖ Reset Search").clicked() {
                                self.task_mgr.search_query.clear();
                                self.task_mgr.apply_process_filter_and_sort();
                            }
                        }
                    }
                });
            });
        }

        // 4. MAIN CENTRAL PANEL (Logs Viewer or Task Manager)
        CentralPanel::default()
            .frame(egui::Frame::none().fill(p.bg_dark).inner_margin(egui::Margin::symmetric(14.0, 10.0)))
            .show(ctx, |ui| {
                // Background Sakura Particle Canvas
                let bg_rect = ui.available_rect_before_wrap();
                let painter = ui.painter_at(bg_rect);
                self.particles.paint(&painter);

                match self.mode {
                    AppMode::Logs => {
                        // A) FUTURISTIC CYBER-ANIME KPI STRIP
                        ui.horizontal_wrapped(|ui| {
                            let render_kpi = |ui: &mut egui::Ui, label: &str, val: String, color: Color32| {
                                egui::Frame::none()
                                    .fill(Color32::from_rgba_unmultiplied(p.bg_card.r(), p.bg_card.g(), p.bg_card.b(), 230))
                                    .rounding(Rounding::same(8.0))
                                    .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 120)))
                                    .inner_margin(egui::Margin::symmetric(10.0, 5.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(label).font(FontId::proportional(10.5 * s)).color(p.text_muted).strong());
                                            ui.label(RichText::new(val).font(FontId::monospace(12.5 * s)).color(color).strong());
                                        });
                                    });
                            };
                            render_kpi(ui, "TOTAL", format!("{}", self.entries.len()), p.text_primary);
                            render_kpi(ui, "SHOWING", format!("{}", self.filtered_indices.len()), p.accent_cyan);
                            render_kpi(ui, "ERRORS", format!("{}", self.error_count), if self.error_count > 0 { p.accent_red } else { p.text_muted });
                            render_kpi(ui, "WARN", format!("{}", self.warn_count), if self.warn_count > 0 { p.accent_yellow } else { p.text_muted });
                            render_kpi(ui, "RATE", format!("{:.1}/s", self.lines_per_second), p.accent_green);

                            if self.error_count > 0 || self.warn_count > 0 || !self.entries.is_empty() {
                                let total_f = self.entries.len().max(1) as f32;
                                let err_frac = (self.error_count as f32 / total_f).clamp(0.0, 1.0);
                                let warn_frac = (self.warn_count as f32 / total_f).clamp(0.0, 1.0);
                                let ok_frac = (1.0 - err_frac - warn_frac).max(0.0);
                                let bar_w = (ui.available_width().min(180.0)).max(80.0);
                                let (bar_rect, _) = ui.allocate_exact_size(vec2(bar_w, 10.0), egui::Sense::hover());
                                let bp = ui.painter_at(bar_rect);
                                bp.rect_filled(bar_rect, Rounding::same(5.0), p.bg_card);
                                let mut x = bar_rect.left();
                                if ok_frac > 0.0 {
                                    let w = bar_rect.width() * ok_frac;
                                    bp.rect_filled(egui::Rect::from_min_max(Pos2::new(x, bar_rect.top()), Pos2::new(x + w, bar_rect.bottom())), Rounding::same(3.0), p.accent_cyan);
                                    x += w;
                                }
                                if warn_frac > 0.0 {
                                    let w = bar_rect.width() * warn_frac;
                                    bp.rect_filled(egui::Rect::from_min_max(Pos2::new(x, bar_rect.top()), Pos2::new(x + w, bar_rect.bottom())), Rounding::same(3.0), p.accent_yellow);
                                    x += w;
                                }
                                if err_frac > 0.0 {
                                    let w = bar_rect.width() * err_frac;
                                    bp.rect_filled(egui::Rect::from_min_max(Pos2::new(x, bar_rect.top()), Pos2::new(x + w, bar_rect.bottom())), Rounding::same(3.0), p.accent_red);
                                }
                            }
                        });

                        ui.add_space(6.0);

                        // B) Futuristic Search & Control HUD Bar
                        egui::Frame::none()
                            .fill(Color32::from_rgba_unmultiplied(p.bg_card.r(), p.bg_card.g(), p.bg_card.b(), 210))
                            .rounding(Rounding::same(8.0))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(p.accent_pink.r(), p.accent_pink.g(), p.accent_pink.b(), 80)))
                            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new("🔍 NEKO SCAN:")
                                            .font(FontId::proportional(12.0 * s))
                                            .color(p.accent_pink)
                                            .strong(),
                                    );

                                    let search_resp = ui.add(
                                        TextEdit::singleline(&mut self.search_query)
                                            .hint_text("Search keywords, PID, IP, unit, error...")
                                            .desired_width(240.0),
                                    );
                                    if search_resp.changed() {
                                        self.recompute_filters();
                                    }

                                    if ui.checkbox(&mut self.use_regex, ".* Regex").changed() {
                                        self.recompute_filters();
                                    }

                                    if !self.search_query.is_empty() {
                                        if ui.button("✖ Clear").clicked() {
                                            self.search_query.clear();
                                            self.recompute_filters();
                                        }

                                        let match_badge = format!("🌸 {} matched", self.filtered_indices.len());
                                        ui.label(
                                            RichText::new(match_badge)
                                                .font(FontId::proportional(12.0 * s))
                                                .color(p.accent_green)
                                                .strong(),
                                        );
                                    }

                                    ui.separator();
                                    ui.checkbox(&mut self.auto_scroll_to_bottom, "📌 Follow Tail");

                                    // Bookmarked Filter Toggle
                                    let bm_label = format!("⭐ Pinned ({})", self.bookmarked_indices.len());
                                    let bm_btn = egui::Button::new(
                                        RichText::new(bm_label)
                                            .font(FontId::proportional(11.5 * s))
                                            .color(if self.show_bookmarked_only { Color32::BLACK } else { p.accent_yellow })
                                            .strong(),
                                    )
                                    .fill(if self.show_bookmarked_only { p.accent_yellow } else { p.bg_dark });
                                    if ui.add(bm_btn).on_hover_text("Show only bookmarked/pinned log lines").clicked() {
                                        self.show_bookmarked_only = !self.show_bookmarked_only;
                                        self.recompute_filters();
                                    }

                                    // Jump to Latest Error Button
                                    if ui.button(RichText::new("⚡ Latest Error").font(FontId::proportional(11.5 * s)).color(p.accent_red).strong())
                                        .on_hover_text("Jump to and inspect the newest error/critical/fatal log entry")
                                        .clicked()
                                    {
                                        if let Some(&err_idx) = self.filtered_indices.iter().rev().find(|&&i| {
                                            self.entries.get(i).map(|e| matches!(e.level, LogLevel::Error | LogLevel::Critical | LogLevel::Fatal)).unwrap_or(false)
                                        }) {
                                            self.selected_entry_idx = Some(err_idx);
                                            self.notification = Some(("⚡ Jumped to latest error entry!".into(), 3.0));
                                        } else {
                                            self.notification = Some(("🌸 No errors in the current filtered view!".into(), 3.0));
                                        }
                                    }
                                });
                            });

                        ui.add_space(6.0);

                        // C) Virtualized Cyber-Anime Card Rows
                        let row_height = 30.0 * s;
                        let col_s = s.max(1.0);
                        let num_rows = self.filtered_indices.len();
                        let mut clicked_entry_idx: Option<usize> = None;
                        let mut toggle_bookmark_idx: Option<usize> = None;

                        let scroll_area = ScrollArea::vertical()
                            .auto_shrink([false; 2])
                            .stick_to_bottom(self.auto_scroll_to_bottom);

                        // Exact-aligned neon column header ribbon
                        let (hdr_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0 * s), egui::Sense::hover());
                        let hp = ui.painter_at(hdr_rect);
                        let hy = hdr_rect.center().y;
                        hp.text(Pos2::new(hdr_rect.left() + 11.0, hy), egui::Align2::LEFT_CENTER, "#", FontId::monospace(10.5 * s), p.accent_purple);
                        hp.text(Pos2::new(hdr_rect.left() + 66.0 * col_s, hy), egui::Align2::LEFT_CENTER, "LEVEL", FontId::monospace(10.5 * s), p.accent_pink);
                        hp.text(Pos2::new(hdr_rect.left() + 159.0 * col_s, hy), egui::Align2::LEFT_CENTER, "TIMESTAMP", FontId::monospace(10.5 * s), p.accent_cyan);
                        hp.text(Pos2::new(hdr_rect.left() + 308.0 * col_s, hy), egui::Align2::LEFT_CENTER, "UNIT / SOURCE", FontId::monospace(10.5 * s), p.accent_yellow);
                        hp.text(Pos2::new(hdr_rect.left() + 458.0 * col_s, hy), egui::Align2::LEFT_CENTER, "TELEMETRY MESSAGE", FontId::monospace(10.5 * s), p.text_muted);
                        ui.add_space(2.0);

                        scroll_area.show_rows(ui, row_height, num_rows, |ui, row_range| {
                            for row_idx in row_range {
                                let entry_idx = self.filtered_indices[row_idx];
                                if let Some(entry) = self.entries.get(entry_idx) {
                                    let is_selected = self.selected_entry_idx == Some(entry_idx);
                                    let is_bookmarked = self.bookmarked_indices.contains(&entry_idx);
                                    let level_color = entry.level.color(&p);

                                    let (rect, row_resp) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), row_height),
                                        egui::Sense::click(),
                                    );

                                    if row_resp.clicked() {
                                        clicked_entry_idx = Some(entry_idx);
                                    }
                                    let raw_for_ctx = entry.raw.clone();
                                    let bm_for_ctx = is_bookmarked;
                                    row_resp.context_menu(|ui| {
                                        let label = if bm_for_ctx { "☆ Unpin Bookmark" } else { "⭐ Pin Bookmark" };
                                        if ui.button(label).clicked() {
                                            toggle_bookmark_idx = Some(entry_idx);
                                            ui.close_menu();
                                        }
                                        if ui.button("📄 Copy Raw Line").clicked() {
                                            ui.output_mut(|o| o.copied_text = raw_for_ctx.clone());
                                            ui.close_menu();
                                        }
                                    });

                                    let card_rect = rect.shrink2(vec2(1.0, 2.0));
                                    let row_painter = ui.painter_at(rect);

                                    // Translucent cyber-glass card fill
                                    let base_bg = if is_selected {
                                        Color32::from_rgba_unmultiplied(p.accent_pink.r(), p.accent_pink.g(), p.accent_pink.b(), 52)
                                    } else if row_resp.hovered() {
                                        p.bg_card_hover
                                    } else if matches!(entry.level, LogLevel::Error | LogLevel::Critical | LogLevel::Fatal) {
                                        Color32::from_rgba_unmultiplied(255, 55, 85, 34)
                                    } else if entry.level == LogLevel::Warn {
                                        Color32::from_rgba_unmultiplied(255, 200, 60, 24)
                                    } else if row_idx % 2 == 0 {
                                        Color32::from_rgba_unmultiplied(p.bg_card.r(), p.bg_card.g(), p.bg_card.b(), 145)
                                    } else {
                                        Color32::from_rgba_unmultiplied(p.bg_panel.r(), p.bg_panel.g(), p.bg_panel.b(), 110)
                                    };

                                    row_painter.rect_filled(card_rect, Rounding::same(6.0), base_bg);

                                    // Subtle border glow on hover / selected
                                    if is_selected {
                                        row_painter.rect_stroke(card_rect, Rounding::same(6.0), Stroke::new(1.5_f32, p.accent_pink));
                                    } else if row_resp.hovered() {
                                        row_painter.rect_stroke(card_rect, Rounding::same(6.0), Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(level_color.r(), level_color.g(), level_color.b(), 130)));
                                    }

                                    // Left glowing neon severity stripe
                                    let stripe = egui::Rect::from_min_max(
                                        Pos2::new(card_rect.left(), card_rect.top() + 3.0),
                                        Pos2::new(card_rect.left() + 3.5, card_rect.bottom() - 3.0),
                                    );
                                    row_painter.rect_filled(stripe, Rounding::same(2.0), level_color);

                                    let y = card_rect.center().y;

                                    // 1. Line Number (+ gold star if bookmarked)
                                    let line_label = if is_bookmarked {
                                        format!("★{:>4}", entry.line_number)
                                    } else {
                                        format!("{:>5}", entry.line_number)
                                    };
                                    row_painter.text(
                                        Pos2::new(card_rect.left() + 10.0, y),
                                        egui::Align2::LEFT_CENTER,
                                        line_label,
                                        FontId::monospace(10.8 * s),
                                        if is_bookmarked { p.accent_yellow } else { p.text_muted },
                                    );

                                    // 2. Severity Pill Badge
                                    let pill_rect = egui::Rect::from_min_size(
                                        Pos2::new(card_rect.left() + 64.0 * col_s, y - 9.5 * s),
                                        vec2(82.0 * col_s, 19.0 * s),
                                    );
                                    row_painter.rect_filled(
                                        pill_rect,
                                        Rounding::same(9.0),
                                        Color32::from_rgba_unmultiplied(level_color.r(), level_color.g(), level_color.b(), 42),
                                    );
                                    row_painter.rect_stroke(
                                        pill_rect,
                                        Rounding::same(9.0),
                                        Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(level_color.r(), level_color.g(), level_color.b(), 130)),
                                    );
                                    row_painter.text(
                                        pill_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        entry.level.anime_badge(),
                                        FontId::proportional(10.5 * s),
                                        level_color,
                                    );

                                    // 3. Timestamp Chip (UTF-8 safe)
                                    let ts_str = if entry.timestamp.is_empty() {
                                        "--:--:--".to_string()
                                    } else {
                                        truncate_chars(&entry.timestamp, 19)
                                    };
                                    row_painter.text(
                                        Pos2::new(card_rect.left() + 158.0 * col_s, y),
                                        egui::Align2::LEFT_CENTER,
                                        ts_str,
                                        FontId::monospace(10.8 * s),
                                        p.accent_cyan,
                                    );

                                    // 4. Deterministic Neon Service Tag (UTF-8 safe)
                                    let svc_hash = entry.service.bytes().fold(0usize, |acc, b| acc.wrapping_add(b as usize));
                                    let svc_palette = [p.accent_yellow, p.accent_purple, p.accent_green, p.accent_pink, p.accent_cyan];
                                    let svc_color = svc_palette[svc_hash % svc_palette.len()];
                                    let svc_str = truncate_chars(&entry.service, 18);
                                    let svc_pill = egui::Rect::from_min_size(
                                        Pos2::new(card_rect.left() + 306.0 * col_s, y - 9.0 * s),
                                        vec2(138.0 * col_s, 18.0 * s),
                                    );
                                    row_painter.rect_filled(
                                        svc_pill,
                                        Rounding::same(5.0),
                                        Color32::from_rgba_unmultiplied(svc_color.r(), svc_color.g(), svc_color.b(), 26),
                                    );
                                    row_painter.rect_stroke(
                                        svc_pill,
                                        Rounding::same(5.0),
                                        Stroke::new(0.6_f32, Color32::from_rgba_unmultiplied(svc_color.r(), svc_color.g(), svc_color.b(), 85)),
                                    );
                                    row_painter.text(
                                        Pos2::new(svc_pill.left() + 6.0, y),
                                        egui::Align2::LEFT_CENTER,
                                        svc_str,
                                        FontId::proportional(11.0 * s),
                                        svc_color,
                                    );

                                    // 5. Message (with subtle semantic color highlight & UTF-8 safe truncation)
                                    let msg_lower = entry.message.to_lowercase();
                                    let msg_color = if msg_lower.contains("panic") || msg_lower.contains("fatal") || msg_lower.contains("segfault") {
                                        Color32::from_rgb(255, 110, 140)
                                    } else if msg_lower.contains("fail") || msg_lower.contains("error") || msg_lower.contains("denied") {
                                        Color32::from_rgb(255, 165, 175)
                                    } else if msg_lower.contains("warn") || msg_lower.contains("timeout") || msg_lower.contains("retry") {
                                        p.accent_yellow
                                    } else if msg_lower.contains("started") || msg_lower.contains("ready") || msg_lower.contains("success") || msg_lower.contains("ok") {
                                        Color32::from_rgb(175, 255, 210)
                                    } else {
                                        p.text_primary
                                    };
                                    let msg_clip_x = card_rect.left() + 456.0 * col_s;
                                    let msg_str = truncate_chars(&entry.message, 160);
                                    row_painter.text(
                                        Pos2::new(msg_clip_x, y),
                                        egui::Align2::LEFT_CENTER,
                                        msg_str,
                                        FontId::monospace(11.5 * s),
                                        msg_color,
                                    );
                                }
                            }
                        });

                        if let Some(idx) = clicked_entry_idx {
                            self.selected_entry_idx = Some(idx);
                        }
                        if let Some(idx) = toggle_bookmark_idx {
                            if !self.bookmarked_indices.remove(&idx) {
                                self.bookmarked_indices.insert(idx);
                            }
                            if self.show_bookmarked_only {
                                self.recompute_filters();
                            }
                        }

                        // D) HOLOGRAPHIC INSPECTOR DRAWER
                        if let Some(sel_idx) = self.selected_entry_idx {
                            let is_pinned = self.bookmarked_indices.contains(&sel_idx);
                            let mut toggle_sel_pin = false;
                            if let Some(entry) = self.entries.get(sel_idx) {
                                let ec = entry.level.color(&p);
                                ui.add_space(4.0);
                                ui.push_id("inspector_drawer", |ui| {
                                    egui::Frame::none()
                                        .fill(p.bg_card)
                                        .rounding(Rounding::same(10.0))
                                        .stroke(Stroke::new(1.4_f32, ec))
                                        .inner_margin(egui::Margin::symmetric(14.0, 10.0))
                                        .show(ui, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    RichText::new("🔮 HOLOGRAPHIC LOG INSPECTOR")
                                                        .font(FontId::proportional(13.5 * s))
                                                        .color(p.accent_pink)
                                                        .strong(),
                                                );
                                                ui.colored_label(ec, RichText::new(format!("{}  {}", entry.level.anime_badge(), entry.level.anime_kaomoji())).strong());

                                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                    if ui.button("✖ Close").clicked() {
                                                        self.selected_entry_idx = None;
                                                    }
                                                    if ui.button(if is_pinned { "★ Unpin" } else { "⭐ Pin" }).clicked() {
                                                        toggle_sel_pin = true;
                                                    }
                                                    if ui.button("📋 Copy JSON").clicked() {
                                                        if let Ok(j) = serde_json::to_string_pretty(entry) {
                                                            ui.output_mut(|o| o.copied_text = j);
                                                            self.notification = Some(("🌸 Copied JSON entry to clipboard!".into(), 3.0));
                                                        }
                                                    }
                                                    if ui.button("📄 Copy Raw").clicked() {
                                                        ui.output_mut(|o| o.copied_text = entry.raw.clone());
                                                        self.notification = Some(("🌸 Copied raw log line to clipboard!".into(), 3.0));
                                                    }
                                                });
                                            });

                                            ui.add_space(4.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.colored_label(p.accent_purple, format!("LINE #{}", entry.line_number));
                                                ui.separator();
                                                ui.colored_label(p.accent_cyan, format!("TIME: {}", entry.timestamp));
                                                ui.separator();
                                                ui.colored_label(p.accent_yellow, format!("UNIT: {}", entry.service));
                                            });

                                            ui.add_space(4.0);

                                            let anime_analysis = match entry.level {
                                                LogLevel::Fatal | LogLevel::Critical => {
                                                    "💥 (ノ°Д°）ノ Neko-chan: \"Critical crash or kernel panic detected! Inspect daemon dependencies and memory right away!\""
                                                }
                                                LogLevel::Error => {
                                                    "🔥 (ノ°Д°）ノ Neko-chan: \"Service error detected! Check permissions, sockets, or config syntax.\""
                                                }
                                                LogLevel::Warn => {
                                                    "⚡ (；^ω^) Neko-chan: \"Warning! Not crashing yet, keep an eye on resources or retries.\""
                                                }
                                                _ => {
                                                    "🌸 (✿◠‿◠) Neko-chan: \"System message nominal and healthy nya~\""
                                                }
                                            };
                                            ui.colored_label(ec, anime_analysis);

                                            ui.add_space(4.0);

                                            ScrollArea::vertical().max_height(95.0).show(ui, |ui| {
                                                ui.add(
                                                    TextEdit::multiline(&mut entry.raw.as_str())
                                                        .font(TextStyle::Monospace)
                                                        .desired_width(ui.available_width()),
                                                );
                                            });
                                        });
                                });
                            }
                            if toggle_sel_pin {
                                if !self.bookmarked_indices.remove(&sel_idx) {
                                    self.bookmarked_indices.insert(sel_idx);
                                }
                                if self.show_bookmarked_only {
                                    self.recompute_filters();
                                }
                            }
                        }
                    }
                    AppMode::TaskManager => {
                        self.task_mgr.render(ui, &p, self.total_time, self.text_scale);
                    }
                }
            });

        // 6. RENDER FILE DIALOG MODAL (If open)
        if let Some(chosen) = self.file_dialog.render(ctx, &p) {
            let src = SourceKind::CustomFile(chosen);
            self.entries.clear();
            self.bookmarked_indices.clear();
            self.error_count = 0;
            self.warn_count = 0;
            self.selected_entry_idx = None;
            self.log_mgr.switch_source(src, true);
        }

        // 7. RENDER SOFTWARE UPDATE MODAL DIALOG
        if self.updater.show_update_dialog {
            let mut close_dialog = false;
            let mut start_download_info: Option<UpdateInfo> = None;
            let mut trigger_check = false;
            let current_v = self.updater.current_version.clone();

            egui::Window::new("🌸 NekoLog Software Update // ソフトウェア更新")
                .collapsible(false)
                .resizable(false)
                .default_size(vec2(500.0, 320.0))
                .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.vertical(|ui| {
                        match &self.updater.status {
                            UpdateStatus::Checking => {
                                ui.add_space(20.0);
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new("Checking GitHub for the latest release...")
                                            .font(FontId::proportional(14.0))
                                            .color(p.accent_cyan),
                                    );
                                });
                                ui.add_space(20.0);
                            }
                            UpdateStatus::UpToDate => {
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new("✨ NekoLog is up to date! (✿◠‿◠)")
                                        .font(FontId::proportional(15.0))
                                        .color(p.accent_green)
                                        .strong(),
                                );
                                ui.add_space(6.0);
                                ui.label(format!("You are running the newest version: v{}", current_v));
                                ui.colored_label(
                                    p.text_muted,
                                    "All system monitors and anime engines are running the latest code.",
                                );
                                ui.add_space(15.0);
                                if ui.button("✓ Close").clicked() {
                                    close_dialog = true;
                                }
                            }
                            UpdateStatus::UpdateAvailable(info) => {
                                ui.label(
                                    RichText::new(format!("🎉 New Version Available: v{}! ✨", info.version))
                                        .font(FontId::proportional(16.0))
                                        .color(p.accent_pink)
                                        .strong(),
                                );
                                ui.label(format!("Current version: v{} ➔ New version: v{}", current_v, info.version));
                                ui.separator();

                                ui.label(
                                    RichText::new("Release Notes:")
                                        .font(FontId::proportional(13.0))
                                        .color(p.accent_purple)
                                        .strong(),
                                );
                                ScrollArea::vertical().max_height(110.0).show(ui, |ui| {
                                    let notes = if info.release_notes.is_empty() {
                                        "Bug fixes, performance boosts, and visual enhancements nya~"
                                    } else {
                                        &info.release_notes
                                    };
                                    ui.label(notes);
                                });

                                ui.add_space(10.0);
                                ui.separator();

                                ui.horizontal(|ui| {
                                    if info.download_url.is_some() {
                                        let update_btn = egui::Button::new(
                                            RichText::new("🚀 Install Update Now")
                                                .color(Color32::BLACK)
                                                .font(FontId::proportional(13.0))
                                                .strong(),
                                        )
                                        .fill(p.accent_green);

                                        if ui.add(update_btn).clicked() {
                                            start_download_info = Some(info.clone());
                                        }
                                    }

                                    if !info.html_url.is_empty() {
                                        if ui.button("🌐 View on GitHub").clicked() {
                                            let _ = Command::new("xdg-open").arg(&info.html_url).spawn();
                                        }
                                    }

                                    if ui.button("❌ Later").clicked() {
                                        close_dialog = true;
                                    }
                                });
                            }
                            UpdateStatus::Downloading { progress, message } => {
                                ui.add_space(15.0);
                                ui.label(
                                    RichText::new("⬇️ Downloading Update...")
                                        .font(FontId::proportional(15.0))
                                        .color(p.accent_cyan)
                                        .strong(),
                                );
                                ui.add_space(8.0);
                                ui.add(egui::ProgressBar::new(*progress).show_percentage().animate(true));
                                ui.add_space(6.0);
                                ui.label(message);
                                ui.colored_label(
                                    p.text_muted,
                                    "Please wait while the new AppImage is downloaded and verified.",
                                );
                            }
                            UpdateStatus::ReadyToRestart { path, version } => {
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new(format!("🌸 Update to v{} Complete! (★ω★)", version))
                                        .font(FontId::proportional(16.0))
                                        .color(p.accent_green)
                                        .strong(),
                                );
                                ui.add_space(6.0);
                                ui.label("The new version has been installed to your file system.");
                                ui.label("Your Desktop Application Menu entry has been updated automatically.");
                                ui.label("Restart NekoLog to apply the update immediately.");
                                ui.add_space(15.0);

                                ui.horizontal(|ui| {
                                    let restart_btn = egui::Button::new(
                                        RichText::new("🔄 Restart NekoLog Now")
                                            .color(Color32::BLACK)
                                            .font(FontId::proportional(13.0))
                                            .strong(),
                                    )
                                    .fill(p.accent_cyan);

                                    if ui.add(restart_btn).clicked() {
                                        restart_application(path);
                                    }

                                    if ui.button("Close (Restart Later)").clicked() {
                                        close_dialog = true;
                                    }
                                });
                            }
                            UpdateStatus::Error(e) => {
                                ui.add_space(10.0);
                                ui.colored_label(p.accent_red, format!("⚠️ Update check error: {}", e));
                                ui.add_space(6.0);
                                ui.label("Make sure your internet connection is active or try checking again.");
                                ui.add_space(15.0);
                                ui.horizontal(|ui| {
                                    if ui.button("🔄 Retry").clicked() {
                                        trigger_check = true;
                                    }
                                    if ui.button("Close").clicked() {
                                        close_dialog = true;
                                    }
                                });
                            }
                            UpdateStatus::Idle => {
                                if ui.button("🔄 Check for Updates Now").clicked() {
                                    trigger_check = true;
                                }
                            }
                        }
                    });
                });

            if let Some(info) = start_download_info {
                self.updater.start_download(&info);
            }
            if trigger_check {
                self.updater.start_check();
            }
            if close_dialog {
                self.updater.show_update_dialog = false;
            }
        }

        // 8. RUN NEW TASK MODAL DIALOG
        if self.show_run_task {
            let mut close_run = false;
            egui::Window::new("▶ Run New Task // 新規タスク実行")
                .collapsible(false)
                .resizable(false)
                .default_size(vec2(420.0, 150.0))
                .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.label(RichText::new("Enter a Linux command or application to launch:").color(p.text_primary));
                    ui.add_space(6.0);
                    let resp = ui.add(
                        TextEdit::singleline(&mut self.run_task_cmd)
                            .hint_text("e.g. firefox, kitty, htop, xterm...")
                            .desired_width(ui.available_width()),
                    );
                    let enter_pressed = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let launch_clicked = ui.button(RichText::new("🚀 Launch").color(Color32::BLACK).strong()).clicked();
                        if (launch_clicked || enter_pressed) && !self.run_task_cmd.trim().is_empty() {
                            let cmd = self.run_task_cmd.trim().to_string();
                            match Command::new("sh").arg("-c").arg(&cmd).spawn() {
                                Ok(_) => self.notification = Some((format!("🚀 Launched: {}", cmd), 4.0)),
                                Err(e) => self.notification = Some((format!("⚠️ Launch failed: {}", e), 5.0)),
                            }
                            self.run_task_cmd.clear();
                            close_run = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close_run = true;
                        }
                    });
                });
            if close_run {
                self.show_run_task = false;
            }
        }

        // 9. FLOATING SETTINGS DIALOG (App remains usable while open!)
        if self.show_settings {
            let mut open = self.show_settings;
            egui::Window::new("⚙ NekoLog & Neko Manager Settings // 設定")
                .open(&mut open)
                .collapsible(true)
                .resizable(true)
                .default_size(vec2(520.0, 380.0))
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (tab, label) in [
                            (SettingsTab::Appearance, "🎨 Appearance"),
                            (SettingsTab::General, "🏠 General"),
                            (SettingsTab::Performance, "📈 Performance"),
                            (SettingsTab::Processes, "⚡ Processes"),
                            (SettingsTab::About, "ℹ️ About"),
                        ] {
                            let active = self.settings_tab == tab;
                            let btn = if active {
                                egui::Button::new(RichText::new(label).color(Color32::BLACK).strong()).fill(p.accent_cyan)
                            } else {
                                egui::Button::new(label).fill(p.bg_card)
                            };
                            if ui.add(btn).clicked() {
                                self.settings_tab = tab;
                            }
                        }
                    });
                    ui.separator();
                    ui.add_space(6.0);

                    match self.settings_tab {
                        SettingsTab::Appearance => {
                            ui.label(RichText::new("Theme Palette").color(p.accent_pink).strong());
                            ui.horizontal_wrapped(|ui| {
                                for theme in ThemeMode::ALL {
                                    if ui.selectable_value(&mut self.theme_mode, theme, theme.name()).clicked() {
                                        configure_egui_style(ctx, self.theme_mode, self.text_scale);
                                    }
                                }
                            });
                            ui.add_space(10.0);
                            ui.label(RichText::new("UI Text Scale").color(p.accent_cyan).strong());
                            if ui.add(egui::Slider::new(&mut self.text_scale, 0.75..=1.60).suffix("x")).changed() {
                                configure_egui_style(ctx, self.theme_mode, self.text_scale);
                            }
                            if ui.button("Reset Text Scale to 100%").clicked() {
                                self.text_scale = 1.0;
                                configure_egui_style(ctx, self.theme_mode, self.text_scale);
                            }
                            ui.add_space(10.0);
                            ui.checkbox(&mut self.particles.enabled, "🌸 Enable Sakura Blossom & Sparkle Particles");
                        }
                        SettingsTab::General => {
                            ui.checkbox(&mut self.show_sidebar, "Show Left Sidebar Navigation");
                            ui.add_space(6.0);
                            ui.label(RichText::new("Default Workspace Mode:").color(p.accent_purple).strong());
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut self.default_mode, AppMode::Logs, "📜 Logs Viewer");
                                ui.selectable_value(&mut self.default_mode, AppMode::TaskManager, "⚡ Neko Manager");
                            });
                            ui.add_space(8.0);
                            if ui.button("📌 Install / Update Desktop Menu Entry").clicked() {
                                match crate::updater::install_to_desktop_menu() {
                                    Ok(msg) => self.notification = Some((msg, 5.0)),
                                    Err(e) => self.notification = Some((format!("⚠️ {}", e), 5.0)),
                                }
                            }
                        }
                        SettingsTab::Performance => {
                            ui.label(RichText::new("Telemetry Refresh Interval").color(p.accent_cyan).strong());
                            ui.add(egui::Slider::new(&mut self.task_mgr.refresh_interval_secs, 0.5..=3.0).suffix(" s"));
                            ui.add_space(8.0);
                            ui.checkbox(&mut self.task_mgr.temp_fahrenheit, "Display Temperatures in Fahrenheit (°F)");
                            ui.add_space(8.0);
                            if ui.button("🔄 Rescan All Hardware Now").clicked() {
                                self.task_mgr.telemetry.refresh_hardware_inventory();
                                self.notification = Some(("✨ Hardware inventory rescanned!".into(), 3.0));
                            }
                        }
                        SettingsTab::Processes => {
                            if ui.checkbox(&mut self.task_mgr.hide_kernel_threads, "Hide Kernel Threads (kworker / ppid=2)").changed() {
                                self.task_mgr.apply_process_filter_and_sort();
                            }
                            ui.add_space(6.0);
                            ui.colored_label(p.text_muted, "Tip: Right-click any process in Neko Manager for End Task, Force Kill, Pause, Resume, Priority (nice), and Copy Info.");
                        }
                        SettingsTab::About => {
                            ui.label(RichText::new(format!("🌸 NekoLog & Neko Manager v{}", self.updater.current_version)).font(FontId::proportional(15.0 * s)).color(p.accent_pink).strong());
                            ui.label("Free, open-source, pure-Rust Linux Log Viewer, System Monitor & Hardware Inspector.");
                            ui.colored_label(p.text_muted, format!("Architecture: {} · Repo: github.com/0xM4mba/Neko-Log", std::env::consts::ARCH));
                            ui.add_space(8.0);
                            if ui.button("🔄 Check for Updates").clicked() {
                                self.updater.start_check();
                                self.updater.show_update_dialog = true;
                            }
                        }
                    }
                });
            self.show_settings = open;
        }

        // Request repaint for smooth 60 FPS animations (mascot blinking, breathing, tail sway, sakura particles)
        ctx.request_repaint();
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let keep = max_chars.saturating_sub(3);
        let prefix: String = s.chars().take(keep).collect();
        format!("{}...", prefix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_truncate_chars_utf8_safe() {
        assert_eq!(truncate_chars("systemd", 10), "systemd");
        assert_eq!(truncate_chars("🌸ログニャンログニャン", 6), "🌸ログ...");
        assert_eq!(truncate_chars("abcdefghijklmnop", 8), "abcde...");
    }
}
