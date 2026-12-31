use egui::{
    vec2, Align, CentralPanel, Color32, Context, FontId, Layout,
    Pos2, RichText, Rounding, ScrollArea, Stroke, TextEdit, TextStyle, TopBottomPanel,
};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use crate::config::{AppConfig, SavedPreset};
use crate::file_dialog::AnimeFileDialog;
use crate::log_analyst::{
    analyze_entries, generate_markdown_report, render_analytics_view, render_patterns_view,
    AnalystAction, LogAnalysisReport,
};
use crate::log_entry::{LogEntry, LogLevel};
use crate::log_source::{LogSourceManager, SourceKind};
use crate::mascot::AnimeMascot;
use crate::particles::ParticleSystem;
use crate::theme::{configure_egui_style, ThemeMode};
use crate::updater::{restart_application, UpdateInfo, UpdateManager, UpdateStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalystTab {
    LiveStream,
    Analytics,
    Patterns,
    Bookmarks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Appearance,
    Engine,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowDensity {
    Compact,
    Normal,
    Relaxed,
}

impl RowDensity {
    fn row_height(self, scale: f32) -> f32 {
        match self {
            RowDensity::Compact => 23.0 * scale,
            RowDensity::Normal => 30.0 * scale,
            RowDensity::Relaxed => 36.0 * scale,
        }
    }

    fn label(self) -> &'static str {
        match self {
            RowDensity::Compact => "Compact",
            RowDensity::Normal => "Normal",
            RowDensity::Relaxed => "Relaxed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct FilterPreset {
    pub name: String,
    pub query: String,
    pub exclude: String,
    pub use_regex: bool,
    pub builtin: bool,
}

fn default_filter_presets() -> Vec<FilterPreset> {
    vec![
        FilterPreset {
            name: "🔥 Crashes & Panics".into(),
            query: "panic|segfault|oom|killed|core dump|fatal|sigsegv|sigabrt".into(),
            exclude: String::new(),
            use_regex: true,
            builtin: true,
        },
        FilterPreset {
            name: "🛡️ Auth & SSH Security".into(),
            query: "failed password|invalid user|authentication fail|sudo|polkit|denied|unauthorized|ssh".into(),
            exclude: String::new(),
            use_regex: true,
            builtin: true,
        },
        FilterPreset {
            name: "🌐 Network & HTTP Errors".into(),
            query: "connection refused|timeout|unreachable|dns|tls|ssl|50[0-9]|40[134]".into(),
            exclude: String::new(),
            use_regex: true,
            builtin: true,
        },
        FilterPreset {
            name: "💾 Disk & Hardware".into(),
            query: "i/o error|ext4|nvme|btrfs|smart|read-only|no space|disk full|thermal|overheat".into(),
            exclude: String::new(),
            use_regex: true,
            builtin: true,
        },
        FilterPreset {
            name: "🔄 Service Restarts".into(),
            query: "started|stopped|restarting|failed to start|deactivated|exited".into(),
            exclude: String::new(),
            use_regex: true,
            builtin: true,
        },
    ]
}

pub struct NekoLogApp {
    // Active analyst workspace tab & UI chrome
    pub active_tab: AnalystTab,
    show_sidebar: bool,
    show_settings: bool,
    settings_tab: SettingsTab,

    // Theme & Visuals
    theme_mode: ThemeMode,
    pub text_scale: f32,
    row_density: RowDensity,
    particles: ParticleSystem,
    mascot: AnimeMascot,

    // Logs & Filter state
    entries: Vec<LogEntry>,
    filtered_indices: Vec<usize>,
    selected_entry_idx: Option<usize>,
    bookmarked_indices: HashSet<usize>,
    bookmark_notes: HashMap<usize, String>,
    show_bookmarked_only: bool,
    show_context_lines: bool,
    search_query: String,
    exclude_query: String,
    use_regex: bool,
    case_sensitive: bool,
    regex_error: Option<String>,
    level_filters: HashSet<LogLevel>,
    selected_service_filter: Option<String>,
    auto_scroll_to_bottom: bool,
    max_buffer_lines: usize,
    filter_presets: Vec<FilterPreset>,
    new_preset_name: String,

    // Cached Analytics
    analysis_cache: LogAnalysisReport,
    analysis_dirty: bool,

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
    notification: Option<(String, f32)>,
    lines_per_second: f32,
    lines_received_in_second: usize,
    second_timer: f32,
}

impl NekoLogApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let cfg = AppConfig::load();
        let theme_mode = AppConfig::str_to_theme(&cfg.theme);
        let text_scale = cfg.text_scale.clamp(0.75, 1.60);
        let row_density = match cfg.row_density.as_str() {
            "Compact" => RowDensity::Compact,
            "Relaxed" => RowDensity::Relaxed,
            _ => RowDensity::Normal,
        };
        configure_egui_style(&cc.egui_ctx, theme_mode, text_scale);

        let mut filter_presets = default_filter_presets();
        for sp in cfg.custom_presets {
            filter_presets.push(FilterPreset {
                name: sp.name,
                query: sp.query,
                exclude: sp.exclude,
                use_regex: sp.use_regex,
                builtin: false,
            });
        }

        let mut level_filters = HashSet::new();
        for lvl in [
            LogLevel::Fatal,
            LogLevel::Critical,
            LogLevel::Error,
            LogLevel::Warn,
            LogLevel::Notice,
            LogLevel::Info,
            LogLevel::Debug,
            LogLevel::Trace,
            LogLevel::Unknown,
        ] {
            level_filters.insert(lvl);
        }

        let discovered_logs = LogSourceManager::discover_system_logs();
        let mut log_mgr = LogSourceManager::new();
        log_mgr.switch_source(SourceKind::JournalAll, true);

        Self {
            active_tab: AnalystTab::LiveStream,
            show_sidebar: true,
            show_settings: false,
            settings_tab: SettingsTab::Appearance,

            theme_mode,
            text_scale,
            row_density,
            particles: {
                let mut ps = ParticleSystem::new();
                ps.enabled = cfg.particles_enabled;
                ps
            },
            mascot: AnimeMascot::new(),

            entries: Vec::new(),
            filtered_indices: Vec::new(),
            selected_entry_idx: None,
            bookmarked_indices: HashSet::new(),
            bookmark_notes: HashMap::new(),
            show_bookmarked_only: false,
            show_context_lines: cfg.show_context_lines,
            search_query: String::new(),
            exclude_query: String::new(),
            use_regex: false,
            case_sensitive: false,
            regex_error: None,
            level_filters,
            selected_service_filter: None,
            auto_scroll_to_bottom: true,
            max_buffer_lines: cfg.max_buffer_lines.clamp(5_000, 100_000),
            filter_presets,
            new_preset_name: String::new(),

            analysis_cache: LogAnalysisReport::default(),
            analysis_dirty: true,

            log_mgr,
            discovered_logs,
            file_dialog: AnimeFileDialog::new(),
            updater: {
                let mut u = UpdateManager::new();
                u.start_check();
                u
            },

            error_count: 0,
            warn_count: 0,
            last_frame_time: Instant::now(),
            total_time: 0.0,
            notification: Some((
                "🌸 Welcome to NekoLog v3.2 — Full Anime Linux Log Analyst! ✨".into(),
                5.0,
            )),
            lines_per_second: 0.0,
            lines_received_in_second: 0,
            second_timer: 0.0,
        }
    }

    fn save_config(&self) {
        let custom_presets = self
            .filter_presets
            .iter()
            .filter(|p| !p.builtin)
            .map(|p| SavedPreset {
                name: p.name.clone(),
                query: p.query.clone(),
                exclude: p.exclude.clone(),
                use_regex: p.use_regex,
            })
            .collect();
        let cfg = AppConfig {
            theme: AppConfig::theme_to_str(self.theme_mode).to_string(),
            text_scale: self.text_scale,
            row_density: self.row_density.label().to_string(),
            particles_enabled: self.particles.enabled,
            show_context_lines: self.show_context_lines,
            max_buffer_lines: self.max_buffer_lines,
            custom_presets,
        };
        cfg.save();
    }

    fn reset_entries(&mut self) {
        self.entries.clear();
        self.filtered_indices.clear();
        self.bookmarked_indices.clear();
        self.bookmark_notes.clear();
        self.error_count = 0;
        self.warn_count = 0;
        self.selected_entry_idx = None;
        self.analysis_dirty = true;
    }

    fn error_positions_in_view(&self) -> Vec<usize> {
        self.filtered_indices
            .iter()
            .copied()
            .filter(|&i| {
                self.entries
                    .get(i)
                    .map(|e| matches!(e.level, LogLevel::Error | LogLevel::Critical | LogLevel::Fatal))
                    .unwrap_or(false)
            })
            .collect()
    }

    fn jump_error(&mut self, forward: bool) {
        let errs = self.error_positions_in_view();
        if errs.is_empty() {
            self.notification = Some(("🌸 No errors in the current filtered view!".into(), 3.0));
            return;
        }
        let target_pos = match self.selected_entry_idx.and_then(|sel| errs.iter().position(|&i| i == sel)) {
            Some(cur) => {
                if forward {
                    (cur + 1) % errs.len()
                } else {
                    (cur + errs.len() - 1) % errs.len()
                }
            }
            None => {
                if forward { 0 } else { errs.len() - 1 }
            }
        };
        self.selected_entry_idx = Some(errs[target_pos]);
        self.active_tab = AnalystTab::LiveStream;
        self.notification = Some((
            format!("⚡ Error {}/{} selected (Line #{})", target_pos + 1, errs.len(), self.entries[errs[target_pos]].line_number),
            2.5,
        ));
    }

    fn clear_all_filters(&mut self) {
        self.search_query.clear();
        self.exclude_query.clear();
        self.use_regex = false;
        self.selected_service_filter = None;
        self.show_bookmarked_only = false;
        for lvl in [
            LogLevel::Fatal, LogLevel::Critical, LogLevel::Error,
            LogLevel::Warn, LogLevel::Notice, LogLevel::Info,
            LogLevel::Debug, LogLevel::Trace, LogLevel::Unknown,
        ] {
            self.level_filters.insert(lvl);
        }
        self.recompute_filters();
        self.notification = Some(("🧹 Cleared all filters (Ctrl+K)".into(), 2.5));
    }

    fn ensure_analysis_up_to_date(&mut self) {
        if self.analysis_dirty {
            self.analysis_cache = analyze_entries(&self.entries, &self.filtered_indices);
            self.analysis_dirty = false;
        }
    }

    fn recompute_filters(&mut self) {
        self.regex_error = None;
        let regex_opt = if self.use_regex && !self.search_query.is_empty() {
            let pattern = if self.case_sensitive {
                self.search_query.clone()
            } else {
                format!("(?i){}", self.search_query)
            };
            match Regex::new(&pattern) {
                Ok(re) => Some(re),
                Err(e) => {
                    self.regex_error = Some(e.to_string());
                    None
                }
            }
        } else {
            None
        };

        let query_cmp = if self.case_sensitive {
            self.search_query.clone()
        } else {
            self.search_query.to_lowercase()
        };
        let exclude_terms: Vec<String> = self
            .exclude_query
            .split(',')
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();

        self.filtered_indices.clear();
        for (idx, entry) in self.entries.iter().enumerate() {
            if self.show_bookmarked_only && !self.bookmarked_indices.contains(&idx) {
                continue;
            }

            if !self.level_filters.contains(&entry.level) {
                continue;
            }

            if let Some(ref svc) = self.selected_service_filter {
                if !entry.service.eq_ignore_ascii_case(svc) {
                    continue;
                }
            }

            // Exclude filter (comma-separated terms)
            if !exclude_terms.is_empty() {
                let raw_lower = entry.raw.to_lowercase();
                if exclude_terms.iter().any(|t| raw_lower.contains(t)) {
                    continue;
                }
            }

            // Include search query
            if !self.search_query.is_empty() && self.regex_error.is_none() {
                if let Some(ref re) = regex_opt {
                    if !re.is_match(&entry.message) && !re.is_match(&entry.service) && !re.is_match(&entry.raw) {
                        continue;
                    }
                } else if self.case_sensitive {
                    if !entry.message.contains(&query_cmp) && !entry.service.contains(&query_cmp) && !entry.raw.contains(&query_cmp) {
                        continue;
                    }
                } else {
                    let msg_match = entry.message.to_lowercase().contains(&query_cmp);
                    let svc_match = entry.service.to_lowercase().contains(&query_cmp);
                    let raw_match = entry.raw.to_lowercase().contains(&query_cmp);
                    if !msg_match && !svc_match && !raw_match {
                        continue;
                    }
                }
            }

            self.filtered_indices.push(idx);
        }
        self.analysis_dirty = true;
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
                self.notification = Some(("⚠️ Failed to write JSON export file".into(), 4.0));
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
            self.notification = Some(("⚠️ Failed to write TXT export file".into(), 4.0));
        }
    }

    fn export_logs_csv(&mut self) {
        let mut out = String::from("line_number,level,timestamp,service,message\n");
        for &idx in &self.filtered_indices {
            if let Some(e) = self.entries.get(idx) {
                let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
                out.push_str(&format!(
                    "{},{},{},{},{}\n",
                    e.line_number,
                    e.level.label(),
                    esc(&e.timestamp),
                    esc(&e.service),
                    esc(&e.message),
                ));
            }
        }
        let export_path = "nekolog_export.csv";
        if std::fs::write(export_path, out).is_ok() {
            self.notification = Some((
                format!("📊 Exported {} rows to {}! ✨", self.filtered_indices.len(), export_path),
                5.0,
            ));
        } else {
            self.notification = Some(("⚠️ Failed to write CSV export file".into(), 4.0));
        }
    }

    fn export_analysis_markdown(&mut self) {
        self.ensure_analysis_up_to_date();
        let md = generate_markdown_report(
            &self.log_mgr.current_source.display_name(),
            &self.analysis_cache,
            &self.entries,
            &self.bookmarked_indices,
            &self.bookmark_notes,
        );
        let export_path = "nekolog_analysis_report.md";
        if std::fs::write(export_path, md).is_ok() {
            self.notification = Some((
                format!("📝 Saved analysis report to {}! ✨", export_path),
                5.0,
            ));
        } else {
            self.notification = Some(("⚠️ Failed to write Markdown report".into(), 4.0));
        }
    }

    fn apply_analyst_action(&mut self, action: AnalystAction, ctx: &Context) {
        match action {
            AnalystAction::FilterByService(svc) => {
                self.selected_service_filter = Some(svc.clone());
                self.active_tab = AnalystTab::LiveStream;
                self.recompute_filters();
                self.notification = Some((format!("🍙 Filtered to unit `{}`", svc), 3.0));
            }
            AnalystAction::FilterByQuery(q) => {
                self.search_query = q.clone();
                self.use_regex = false;
                self.active_tab = AnalystTab::LiveStream;
                self.recompute_filters();
                self.notification = Some((format!("🔍 Filtered to `{}`", q), 3.0));
            }
            AnalystAction::JumpToEntry(idx) => {
                self.selected_entry_idx = Some(idx);
                self.active_tab = AnalystTab::LiveStream;
                self.notification = Some(("⚡ Opened matching log entry in Inspector!".into(), 3.0));
            }
            AnalystAction::CopyText(text, msg) => {
                ctx.copy_text(text);
                self.notification = Some((format!("📋 {}", msg), 3.0));
            }
            AnalystAction::ExportMarkdownReport => {
                self.export_analysis_markdown();
            }
        }
    }
}

impl eframe::App for NekoLogApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = (now - self.last_frame_time).as_secs_f32().min(0.1);
        self.last_frame_time = now;
        self.total_time += dt as f64;

        self.particles.update(dt, ctx.screen_rect(), self.total_time);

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

        // Poll new log entries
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
            // Enforce buffer cap to keep memory tidy during long live streams
            if self.entries.len() > self.max_buffer_lines {
                let drain_n = self.entries.len() - self.max_buffer_lines;
                self.entries.drain(0..drain_n);
                self.bookmarked_indices = self
                    .bookmarked_indices
                    .iter()
                    .filter_map(|&i| i.checked_sub(drain_n))
                    .collect();
                self.bookmark_notes = self
                    .bookmark_notes
                    .drain()
                    .filter_map(|(k, v)| k.checked_sub(drain_n).map(|nk| (nk, v)))
                    .collect();
                self.selected_entry_idx = self.selected_entry_idx.and_then(|i| i.checked_sub(drain_n));
                self.error_count = self
                    .entries
                    .iter()
                    .filter(|e| matches!(e.level, LogLevel::Error | LogLevel::Critical | LogLevel::Fatal))
                    .count();
                self.warn_count = self.entries.iter().filter(|e| e.level == LogLevel::Warn).count();
            }
            self.recompute_filters();
        }

        // Update mascot & auto-updater
        self.mascot.update(dt, self.error_count, self.warn_count, self.entries.len());
        self.updater.update();

        // Keyboard shortcuts: Ctrl + Plus/Minus/0, Ctrl+K, F8 / Shift+F8
        let mut scale_changed = false;
        let mut clear_filters_hotkey = false;
        let mut jump_err_hotkey: Option<bool> = None;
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
                } else if i.key_pressed(egui::Key::K) {
                    clear_filters_hotkey = true;
                }
            }
            if i.key_pressed(egui::Key::F8) {
                jump_err_hotkey = Some(!i.modifiers.shift);
            }
        });
        if scale_changed {
            configure_egui_style(ctx, self.theme_mode, self.text_scale);
        }
        if clear_filters_hotkey {
            self.clear_all_filters();
        }
        if let Some(forward) = jump_err_hotkey {
            self.jump_error(forward);
        }

        let s = self.text_scale.clamp(0.75, 1.60);
        let p = self.theme_mode.palette();

        // 1. TOP HEADER PANEL
        TopBottomPanel::top("top_header_panel")
            .frame(egui::Frame::none().fill(p.bg_panel).inner_margin(egui::Margin::symmetric(14.0, 8.0)))
            .show(ctx, |ui| {
                // Row 1: Brand + Analyst Tabs + Text Scale + Updater + Theme
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("🌸 NEKO-LOG // ログニャン")
                            .font(FontId::proportional(17.0 * s))
                            .color(p.accent_pink)
                            .strong(),
                    );
                    ui.add_space(6.0);

                    let tabs = [
                        (AnalystTab::LiveStream, "📜 Live Stream", p.accent_pink),
                        (AnalystTab::Analytics, "📊 Analytics", p.accent_cyan),
                        (AnalystTab::Patterns, "🔍 Patterns & IoCs", p.accent_purple),
                        (AnalystTab::Bookmarks, "⭐ Bookmarks", p.accent_yellow),
                    ];
                    for (tab, label, accent) in tabs {
                        let active = self.active_tab == tab;
                        let text = if tab == AnalystTab::Bookmarks && !self.bookmarked_indices.is_empty() {
                            format!("{} ({})", label, self.bookmarked_indices.len())
                        } else {
                            label.to_string()
                        };
                        let btn = egui::Button::new(
                            RichText::new(text)
                                .color(if active { Color32::BLACK } else { p.text_primary })
                                .font(FontId::proportional(12.0 * s))
                                .strong(),
                        )
                        .fill(if active { accent } else { p.bg_card });
                        if ui.add(btn).clicked() {
                            self.active_tab = tab;
                            if matches!(tab, AnalystTab::Analytics | AnalystTab::Patterns) {
                                self.analysis_dirty = true;
                            }
                        }
                    }

                    ui.separator();

                    // Text Size Controls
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

                    // Auto-Updater Button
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
                            )
                            .fill(btn_color);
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
                                RichText::new("🔄 Restart App!").color(Color32::BLACK).strong(),
                            )
                            .fill(p.accent_cyan);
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

                    egui::ComboBox::from_id_salt("theme_selector")
                        .selected_text(self.theme_mode.name())
                        .show_ui(ui, |ui| {
                            for theme in ThemeMode::ALL {
                                if ui.selectable_value(&mut self.theme_mode, theme, theme.name()).clicked() {
                                    configure_egui_style(ctx, self.theme_mode, self.text_scale);
                                }
                            }
                        });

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

                // Row 2: Stream Controls & Export Ribbon
                ui.horizontal_wrapped(|ui| {
                    let is_streaming = self.log_mgr.is_streaming;
                    let pulse = ((self.total_time * 4.0).sin().abs()) as f32;
                    let beacon_color = if is_streaming {
                        Color32::from_rgb((80.0 + 175.0 * pulse) as u8, 250, (120.0 + 130.0 * pulse) as u8)
                    } else {
                        Color32::from_rgb(255, 120, 120)
                    };
                    ui.label(
                        RichText::new(if is_streaming { "● LIVE STREAMING" } else { "■ PAUSED" })
                            .font(FontId::proportional(11.5 * s))
                            .color(beacon_color)
                            .strong(),
                    );

                    if ui.button(if is_streaming { "⏸ Pause Stream" } else { "▶ Follow Live" }).clicked() {
                        let new_state = !self.log_mgr.is_streaming;
                        let src = self.log_mgr.current_source.clone();
                        self.log_mgr.switch_source(src, new_state);
                    }

                    if ui.button("🔄 Reload").clicked() {
                        let src = self.log_mgr.current_source.clone();
                        let stream = self.log_mgr.is_streaming;
                        self.reset_entries();
                        self.log_mgr.switch_source(src, stream);
                    }

                    if ui.button("🧹 Clear").clicked() {
                        self.reset_entries();
                    }

                    ui.separator();

                    if ui.button("💾 Export JSON").clicked() {
                        self.export_logs_json();
                    }
                    if ui.button("📄 Export TXT").clicked() {
                        self.export_logs_text();
                    }
                    if ui.button("📊 Export CSV").clicked() {
                        self.export_logs_csv();
                    }
                    if ui.button("📝 Report (.md)").clicked() {
                        self.export_analysis_markdown();
                    }

                    ui.separator();

                    let sb_icon = if self.show_sidebar { "◀" } else { "▶" };
                    if ui.button(RichText::new(sb_icon).font(FontId::proportional(12.0 * s)))
                        .on_hover_text(if self.show_sidebar { "Hide Sidebar" } else { "Show Sidebar" })
                        .clicked()
                    {
                        self.show_sidebar = !self.show_sidebar;
                    }

                    if ui.button(RichText::new("⚙ Settings").font(FontId::proportional(11.5 * s)))
                        .on_hover_text("Open Settings dialog")
                        .clicked()
                    {
                        self.show_settings = !self.show_settings;
                    }

                    ui.separator();

                    let is_menu = crate::updater::is_installed_in_menu();
                    let menu_btn_text = if is_menu { "📌 In App Menu ✓" } else { "📌 Add to App Menu" };
                    if ui.button(menu_btn_text)
                        .on_hover_text("Install or update NekoLog shortcut in your Linux Application Launcher menu")
                        .clicked()
                    {
                        match crate::updater::install_to_desktop_menu() {
                            Ok(msg) => self.notification = Some((msg, 5.0)),
                            Err(e) => self.notification = Some((format!("⚠️ {}", e), 5.0)),
                        }
                    }
                });
            });

        // 2. BOTTOM STATUS BAR
        TopBottomPanel::bottom("bottom_status_panel")
            .frame(egui::Frame::none().fill(p.bg_panel).inner_margin(egui::Margin::symmetric(14.0, 6.0)))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("📊 Total: {} lines", self.entries.len())).font(FontId::proportional(12.0)).color(p.text_primary));
                    ui.separator();
                    ui.label(RichText::new(format!("🔍 Showing: {} lines", self.filtered_indices.len())).font(FontId::proportional(12.0)).color(p.accent_cyan));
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
                    ui.label(RichText::new(format!("⚡ Rate: {:.1} lines/s", self.lines_per_second)).font(FontId::proportional(12.0)).color(p.accent_green));

                    if let Some((ref msg, _)) = self.notification {
                        ui.separator();
                        ui.label(RichText::new(msg).font(FontId::proportional(12.0)).color(p.accent_pink).strong());
                    }

                    ui.separator();
                    let kaomoji = if self.error_count > 0 {
                        "(ノ°Д°）ノ [Critical Alert!]"
                    } else if self.warn_count > 0 {
                        "(；^ω^) [Checking Warnings]"
                    } else {
                        "(✿◠‿◠) [All Nominal Nya~]"
                    };
                    ui.label(RichText::new(kaomoji).font(FontId::proportional(12.0)).color(p.accent_purple));
                    ui.separator();
                    ui.label(
                        RichText::new(format!("Source: {}", self.log_mgr.current_source.display_name()))
                            .font(FontId::proportional(11.5))
                            .color(p.text_muted),
                    );
                });
            });

        // 3. LEFT SIDEBAR (Mascot + Filters + Log Sources + Active Units)
        if self.show_sidebar {
            egui::SidePanel::left("left_sidebar_panel")
                .default_width(300.0)
                .width_range(250.0..=380.0)
                .frame(egui::Frame::none().fill(p.bg_dark).inner_margin(egui::Margin::symmetric(12.0, 10.0)))
                .show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        self.mascot.render(ui, &p, self.error_count, self.warn_count, self.total_time, dt);
                        ui.add_space(10.0);
                        ui.separator();

                        ui.label(RichText::new("🎀 LOG SEVERITY FILTERS").font(FontId::proportional(12.5)).color(p.accent_purple).strong());
                        ui.horizontal_wrapped(|ui| {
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
                        let level_list = [
                            (LogLevel::Error, "🔥 [ERROR / CRIT]", p.accent_red),
                            (LogLevel::Warn, "⚡ [WARN / ALERT]", p.accent_yellow),
                            (LogLevel::Notice, "✨ [NOTICE / START]", p.accent_green),
                            (LogLevel::Info, "🌸 [INFO / NOMINAL]", p.accent_cyan),
                            (LogLevel::Debug, "🐾 [DEBUG TRACE]", p.accent_purple),
                        ];
                        for (lvl, label, color) in level_list {
                            let mut checked = self.level_filters.contains(&lvl);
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
                        }

                        ui.add_space(10.0);
                        ui.separator();

                        ui.label(RichText::new("⚡ INVESTIGATION PRESETS").font(FontId::proportional(12.5)).color(p.accent_pink).strong());
                        let mut apply_preset: Option<FilterPreset> = None;
                        let mut delete_preset_idx: Option<usize> = None;
                        for (idx, preset) in self.filter_presets.iter().enumerate() {
                            ui.horizontal(|ui| {
                                if ui.selectable_label(
                                    self.search_query == preset.query && self.use_regex == preset.use_regex && !preset.query.is_empty(),
                                    &preset.name,
                                ).clicked() {
                                    apply_preset = Some(preset.clone());
                                }
                                if !preset.builtin && ui.small_button("✖").on_hover_text("Remove custom preset").clicked() {
                                    delete_preset_idx = Some(idx);
                                }
                            });
                        }
                        if let Some(preset) = apply_preset {
                            self.search_query = preset.query;
                            self.exclude_query = preset.exclude;
                            self.use_regex = preset.use_regex;
                            self.active_tab = AnalystTab::LiveStream;
                            self.recompute_filters();
                            self.notification = Some((format!("⚡ Applied preset: {}", preset.name), 3.0));
                        }
                        if let Some(idx) = delete_preset_idx {
                            self.filter_presets.remove(idx);
                            self.save_config();
                        }
                        if !self.search_query.trim().is_empty() {
                            ui.horizontal(|ui| {
                                ui.add(
                                    TextEdit::singleline(&mut self.new_preset_name)
                                        .hint_text("Preset name...")
                                        .desired_width(140.0),
                                );
                                if ui.small_button("💾 Save").clicked() {
                                    let name = if self.new_preset_name.trim().is_empty() {
                                        format!("★ {}", truncate_chars(&self.search_query, 18))
                                    } else {
                                        format!("★ {}", self.new_preset_name.trim())
                                    };
                                    self.filter_presets.push(FilterPreset {
                                        name: name.clone(),
                                        query: self.search_query.clone(),
                                        exclude: self.exclude_query.clone(),
                                        use_regex: self.use_regex,
                                        builtin: false,
                                    });
                                    self.new_preset_name.clear();
                                    self.save_config();
                                    self.notification = Some((format!("💾 Saved preset `{}`", name), 3.0));
                                }
                            });
                        }

                        ui.add_space(10.0);
                        ui.separator();

                        ui.label(RichText::new("📁 LOG SOURCES").font(FontId::proportional(12.5)).color(p.accent_purple).strong());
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
                                    self.reset_entries();
                                    self.log_mgr.switch_source(src, true);
                                }
                            }
                        });

                        ui.collapsing("📄 Linux Log Files (/var/log/)", |ui| {
                            if self.discovered_logs.is_empty() {
                                ui.colored_label(p.text_muted, "No standard /var/log readable without root");
                            } else {
                                let discovered = self.discovered_logs.clone();
                                for path in discovered {
                                    let src = SourceKind::SystemFile(path.clone());
                                    let is_active = self.log_mgr.current_source == src;
                                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                                    if ui.selectable_label(is_active, format!("📄 {}", name)).clicked() && !is_active {
                                        self.reset_entries();
                                        self.log_mgr.switch_source(src, true);
                                    }
                                }
                            }
                        });

                        if ui.button("📂 Open Custom Log File...").clicked() {
                            self.file_dialog.open();
                        }

                        let demo_src = SourceKind::AnimeDemo;
                        let is_demo_active = self.log_mgr.current_source == demo_src;
                        if ui.selectable_label(is_demo_active, "✨ NekoOS Kawaii Demo Logs").clicked() && !is_demo_active {
                            self.reset_entries();
                            self.log_mgr.switch_source(demo_src, true);
                        }

                        ui.add_space(10.0);
                        ui.separator();

                        ui.label(RichText::new("🍙 ACTIVE UNITS / SERVICES").font(FontId::proportional(12.5)).color(p.accent_purple).strong());
                        if self.selected_service_filter.is_some() && ui.button("✖ Clear Service Filter").clicked() {
                            self.selected_service_filter = None;
                            self.recompute_filters();
                        }

                        let mut top_services: Vec<String> = self
                            .entries
                            .iter()
                            .take(600)
                            .map(|e| e.service.clone())
                            .filter(|s| !s.is_empty())
                            .collect();
                        top_services.sort();
                        top_services.dedup();
                        for svc in top_services.iter().take(15) {
                            let is_sel = self.selected_service_filter.as_ref() == Some(svc);
                            if ui.selectable_label(is_sel, format!("🍙 {}", svc)).clicked() {
                                self.selected_service_filter = if is_sel { None } else { Some(svc.clone()) };
                                self.recompute_filters();
                            }
                        }
                    });
                });
        }

        // 4. MAIN CENTRAL PANEL
        CentralPanel::default()
            .frame(egui::Frame::none().fill(p.bg_dark).inner_margin(egui::Margin::symmetric(14.0, 10.0)))
            .show(ctx, |ui| {
                let bg_rect = ui.available_rect_before_wrap();
                let painter = ui.painter_at(bg_rect);
                self.particles.paint(&painter);

                match self.active_tab {
                    AnalystTab::LiveStream => self.render_live_stream_tab(ui, &p, s),
                    AnalystTab::Analytics => {
                        self.ensure_analysis_up_to_date();
                        if let Some(action) = render_analytics_view(ui, &self.analysis_cache, &p, s) {
                            self.apply_analyst_action(action, ctx);
                        }
                    }
                    AnalystTab::Patterns => {
                        self.ensure_analysis_up_to_date();
                        if let Some(action) = render_patterns_view(ui, &self.analysis_cache, &p, s) {
                            self.apply_analyst_action(action, ctx);
                        }
                    }
                    AnalystTab::Bookmarks => self.render_bookmarks_tab(ui, &p, s),
                }
            });

        // 5. FILE DIALOG
        if let Some(chosen) = self.file_dialog.render(ctx, &p) {
            self.reset_entries();
            self.log_mgr.switch_source(SourceKind::CustomFile(chosen), true);
        }

        // 6. AUTO-UPDATER MODAL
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
                    ui.vertical(|ui| match &self.updater.status {
                        UpdateStatus::Checking => {
                            ui.add_space(20.0);
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(RichText::new("Checking GitHub for the latest release...").font(FontId::proportional(14.0)).color(p.accent_cyan));
                            });
                            ui.add_space(20.0);
                        }
                        UpdateStatus::UpToDate => {
                            ui.add_space(10.0);
                            ui.label(RichText::new("✨ NekoLog is up to date! (✿◠‿◠)").font(FontId::proportional(15.0)).color(p.accent_green).strong());
                            ui.add_space(6.0);
                            ui.label(format!("You are running the newest version: v{}", current_v));
                            ui.colored_label(p.text_muted, "Your log analyst engine is running the latest release.");
                            ui.add_space(15.0);
                            if ui.button("✓ Close").clicked() {
                                close_dialog = true;
                            }
                        }
                        UpdateStatus::UpdateAvailable(info) => {
                            ui.label(RichText::new(format!("🎉 New Version Available: v{}! ✨", info.version)).font(FontId::proportional(16.0)).color(p.accent_pink).strong());
                            ui.label(format!("Current version: v{} ➔ New version: v{}", current_v, info.version));
                            ui.separator();
                            ui.label(RichText::new("Release Notes:").font(FontId::proportional(13.0)).color(p.accent_purple).strong());
                            ScrollArea::vertical().max_height(110.0).show(ui, |ui| {
                                let notes = if info.release_notes.is_empty() {
                                    "Bug fixes, log analyst upgrades, and visual enhancements nya~"
                                } else {
                                    &info.release_notes
                                };
                                ui.label(notes);
                            });
                            ui.add_space(10.0);
                            ui.separator();
                            ui.horizontal(|ui| {
                                if info.download_url.is_some() {
                                    let btn = egui::Button::new(RichText::new("🚀 Install Update Now").color(Color32::BLACK).font(FontId::proportional(13.0)).strong()).fill(p.accent_green);
                                    if ui.add(btn).clicked() {
                                        start_download_info = Some(info.clone());
                                    }
                                }
                                if !info.html_url.is_empty() && ui.button("🌐 View on GitHub").clicked() {
                                    let _ = Command::new("xdg-open").arg(&info.html_url).spawn();
                                }
                                if ui.button("❌ Later").clicked() {
                                    close_dialog = true;
                                }
                            });
                        }
                        UpdateStatus::Downloading { progress, message } => {
                            ui.add_space(15.0);
                            ui.label(RichText::new("⬇️ Downloading Update...").font(FontId::proportional(15.0)).color(p.accent_cyan).strong());
                            ui.add_space(8.0);
                            ui.add(egui::ProgressBar::new(*progress).show_percentage().animate(true));
                            ui.add_space(6.0);
                            ui.label(message);
                        }
                        UpdateStatus::ReadyToRestart { path, version } => {
                            ui.add_space(10.0);
                            ui.label(RichText::new(format!("🌸 Update to v{} Complete! (★ω★)", version)).font(FontId::proportional(16.0)).color(p.accent_green).strong());
                            ui.add_space(6.0);
                            ui.label("The new version has been installed and your App Menu entry updated.");
                            ui.add_space(15.0);
                            ui.horizontal(|ui| {
                                let btn = egui::Button::new(RichText::new("🔄 Restart NekoLog Now").color(Color32::BLACK).font(FontId::proportional(13.0)).strong()).fill(p.accent_cyan);
                                if ui.add(btn).clicked() {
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

        // 7. FLOATING SETTINGS DIALOG
        if self.show_settings {
            let mut open = self.show_settings;
            egui::Window::new("⚙ NekoLog Analyst Settings // 設定")
                .open(&mut open)
                .collapsible(true)
                .resizable(true)
                .default_size(vec2(500.0, 340.0))
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (tab, label) in [
                            (SettingsTab::Appearance, "🎨 Appearance"),
                            (SettingsTab::Engine, "🔧 Log Engine"),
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
                                        self.save_config();
                                    }
                                }
                            });
                            ui.add_space(10.0);
                            ui.label(RichText::new("UI Text Scale").color(p.accent_cyan).strong());
                            if ui.add(egui::Slider::new(&mut self.text_scale, 0.75..=1.60).suffix("x")).changed() {
                                configure_egui_style(ctx, self.theme_mode, self.text_scale);
                                self.save_config();
                            }
                            if ui.button("Reset Text Scale to 100%").clicked() {
                                self.text_scale = 1.0;
                                configure_egui_style(ctx, self.theme_mode, self.text_scale);
                                self.save_config();
                            }
                            ui.add_space(10.0);
                            ui.label(RichText::new("Log Row Density").color(p.accent_yellow).strong());
                            ui.horizontal(|ui| {
                                for density in [RowDensity::Compact, RowDensity::Normal, RowDensity::Relaxed] {
                                    if ui.selectable_value(&mut self.row_density, density, density.label()).clicked() {
                                        self.save_config();
                                    }
                                }
                            });
                            ui.add_space(10.0);
                            if ui.checkbox(&mut self.particles.enabled, "🌸 Enable Sakura Blossom & Sparkle Particles").changed() {
                                self.save_config();
                            }
                        }
                        SettingsTab::Engine => {
                            ui.checkbox(&mut self.show_sidebar, "Show Left Sidebar (Mascot, Filters & Sources)");
                            ui.checkbox(&mut self.auto_scroll_to_bottom, "Auto-scroll to newest log line (Follow Tail)");
                            if ui.checkbox(&mut self.show_context_lines, "Show ±3 surrounding context lines in Inspector Drawer").changed() {
                                self.save_config();
                            }
                            ui.add_space(8.0);
                            ui.label(RichText::new("Max In-Memory Log Buffer").color(p.accent_cyan).strong());
                            if ui.add(egui::Slider::new(&mut self.max_buffer_lines, 5_000..=100_000).suffix(" lines")).changed() {
                                self.save_config();
                            }
                            ui.add_space(8.0);
                            ui.colored_label(p.text_muted, "Settings & custom presets persist automatically in ~/.config/nekolog/config.json");
                            ui.add_space(8.0);
                            if ui.button("📌 Install / Update Desktop Menu Entry").clicked() {
                                match crate::updater::install_to_desktop_menu() {
                                    Ok(msg) => self.notification = Some((msg, 5.0)),
                                    Err(e) => self.notification = Some((format!("⚠️ {}", e), 5.0)),
                                }
                            }
                        }
                        SettingsTab::About => {
                            ui.label(RichText::new(format!("🌸 NekoLog v{} — Full Anime Linux Log Analyst", self.updater.current_version)).font(FontId::proportional(15.0 * s)).color(p.accent_pink).strong());
                            ui.label("Pure-Rust Linux Log Analyst featuring real-time journalctl & file tailing, analytics dashboard, recurring error signature grouping, IoC/pattern extraction, bookmarks with notes, and structured report exports.");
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

        ctx.request_repaint();
    }
}

impl NekoLogApp {
    fn render_live_stream_tab(&mut self, ui: &mut egui::Ui, p: &crate::theme::AnimePalette, s: f32) {
        // A) KPI Strip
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

            if !self.entries.is_empty() {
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

        // B) Search, Exclude, Regex & Quick Jump HUD Bar
        egui::Frame::none()
            .fill(Color32::from_rgba_unmultiplied(p.bg_card.r(), p.bg_card.g(), p.bg_card.b(), 210))
            .rounding(Rounding::same(8.0))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(p.accent_pink.r(), p.accent_pink.g(), p.accent_pink.b(), 80)))
            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("🔍 NEKO SCAN:").font(FontId::proportional(12.0 * s)).color(p.accent_pink).strong());
                    let search_resp = ui.add(
                        TextEdit::singleline(&mut self.search_query)
                            .hint_text("Include: keyword, PID, IP, unit...")
                            .desired_width(210.0),
                    );
                    if search_resp.changed() {
                        self.recompute_filters();
                    }

                    if ui.checkbox(&mut self.use_regex, ".* Regex").changed() {
                        self.recompute_filters();
                    }
                    if ui.checkbox(&mut self.case_sensitive, "Aa").on_hover_text("Case-sensitive search").changed() {
                        self.recompute_filters();
                    }
                    if let Some(ref err) = self.regex_error {
                        ui.label(RichText::new("⚠ Invalid regex").font(FontId::proportional(11.0 * s)).color(p.accent_red).strong())
                            .on_hover_text(err);
                    }

                    ui.label(RichText::new("🚫 NOT:").font(FontId::proportional(11.5 * s)).color(p.accent_purple).strong());
                    let excl_resp = ui.add(
                        TextEdit::singleline(&mut self.exclude_query)
                            .hint_text("Exclude (comma-sep)...")
                            .desired_width(150.0),
                    );
                    if excl_resp.changed() {
                        self.recompute_filters();
                    }

                    if (!self.search_query.is_empty() || !self.exclude_query.is_empty()) && ui.button("✖ Clear").clicked() {
                        self.search_query.clear();
                        self.exclude_query.clear();
                        self.recompute_filters();
                    }

                    ui.separator();
                    ui.checkbox(&mut self.auto_scroll_to_bottom, "📌 Follow Tail");

                    let bm_btn = egui::Button::new(
                        RichText::new(format!("⭐ Pinned ({})", self.bookmarked_indices.len()))
                            .font(FontId::proportional(11.5 * s))
                            .color(if self.show_bookmarked_only { Color32::BLACK } else { p.accent_yellow })
                            .strong(),
                    )
                    .fill(if self.show_bookmarked_only { p.accent_yellow } else { p.bg_dark });
                    if ui.add(bm_btn).on_hover_text("Show only bookmarked/pinned log lines").clicked() {
                        self.show_bookmarked_only = !self.show_bookmarked_only;
                        self.recompute_filters();
                    }

                    let err_positions = self.error_positions_in_view();
                    if ui.button(RichText::new("⬆ Prev Err").font(FontId::proportional(11.0 * s)).color(p.accent_red))
                        .on_hover_text("Jump to previous error (Shift+F8)")
                        .clicked()
                    {
                        self.jump_error(false);
                    }
                    if ui.button(RichText::new("⬇ Next Err").font(FontId::proportional(11.0 * s)).color(p.accent_red))
                        .on_hover_text("Jump to next error (F8)")
                        .clicked()
                    {
                        self.jump_error(true);
                    }
                    if !err_positions.is_empty() {
                        let cur_pos = self
                            .selected_entry_idx
                            .and_then(|sel| err_positions.iter().position(|&i| i == sel))
                            .map(|idx| format!("{}/{}", idx + 1, err_positions.len()))
                            .unwrap_or_else(|| format!("{}", err_positions.len()));
                        ui.label(
                            RichText::new(format!("Err {}", cur_pos))
                                .font(FontId::monospace(10.5 * s))
                                .color(p.accent_red),
                        );
                    }
                    if ui.button(RichText::new("⚡ Latest Error").font(FontId::proportional(11.5 * s)).color(p.accent_red).strong())
                        .on_hover_text("Jump to and inspect the newest error/critical/fatal log entry")
                        .clicked()
                    {
                        if let Some(&err_idx) = err_positions.last() {
                            self.selected_entry_idx = Some(err_idx);
                            self.notification = Some(("⚡ Jumped to latest error entry!".into(), 3.0));
                        } else {
                            self.notification = Some(("🌸 No errors in the current filtered view!".into(), 3.0));
                        }
                    }
                    if !err_positions.is_empty() && ui.button(RichText::new("📋 Copy Errors").font(FontId::proportional(11.0 * s)).color(p.accent_yellow))
                        .on_hover_text("Copy all error/critical/fatal lines from the current view")
                        .clicked()
                    {
                        let text: String = err_positions
                            .iter()
                            .filter_map(|&i| self.entries.get(i).map(|e| e.raw.as_str()))
                            .collect::<Vec<_>>()
                            .join("\n");
                        ui.ctx().copy_text(text);
                        self.notification = Some((format!("📋 Copied {} error lines!", err_positions.len()), 3.0));
                    }
                });
            });

        ui.add_space(6.0);

        // C) Exact-aligned column header ribbon + virtualized log cards
        let row_height = self.row_density.row_height(s);
        let col_s = s.max(1.0);
        let num_rows = self.filtered_indices.len();
        let mut clicked_entry_idx: Option<usize> = None;
        let mut toggle_bookmark_idx: Option<usize> = None;

        let (hdr_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0 * s), egui::Sense::hover());
        let hp = ui.painter_at(hdr_rect);
        let hy = hdr_rect.center().y;
        hp.text(Pos2::new(hdr_rect.left() + 11.0, hy), egui::Align2::LEFT_CENTER, "#", FontId::monospace(10.5 * s), p.accent_purple);
        hp.text(Pos2::new(hdr_rect.left() + 66.0 * col_s, hy), egui::Align2::LEFT_CENTER, "LEVEL", FontId::monospace(10.5 * s), p.accent_pink);
        hp.text(Pos2::new(hdr_rect.left() + 159.0 * col_s, hy), egui::Align2::LEFT_CENTER, "TIMESTAMP", FontId::monospace(10.5 * s), p.accent_cyan);
        hp.text(Pos2::new(hdr_rect.left() + 308.0 * col_s, hy), egui::Align2::LEFT_CENTER, "UNIT / SOURCE", FontId::monospace(10.5 * s), p.accent_yellow);
        hp.text(Pos2::new(hdr_rect.left() + 458.0 * col_s, hy), egui::Align2::LEFT_CENTER, "TELEMETRY MESSAGE", FontId::monospace(10.5 * s), p.text_muted);
        ui.add_space(2.0);

        let inspector_reserve = if self.selected_entry_idx.is_some() { 210.0 } else { 0.0 };
        let list_max_h = (ui.available_height() - inspector_reserve).max(120.0);

        ScrollArea::vertical()
            .id_salt("live_stream_scroll")
            .max_height(list_max_h)
            .auto_shrink([false; 2])
            .stick_to_bottom(self.auto_scroll_to_bottom)
            .show_rows(ui, row_height, num_rows, |ui, row_range| {
                for row_idx in row_range {
                    let entry_idx = self.filtered_indices[row_idx];
                    if let Some(entry) = self.entries.get(entry_idx) {
                        let is_selected = self.selected_entry_idx == Some(entry_idx);
                        let is_bookmarked = self.bookmarked_indices.contains(&entry_idx);
                        let level_color = entry.level.color(p);

                        let (rect, row_resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_height), egui::Sense::click());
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

                        let is_search_active = !self.search_query.is_empty();
                        let base_bg = if is_selected {
                            Color32::from_rgba_unmultiplied(p.accent_pink.r(), p.accent_pink.g(), p.accent_pink.b(), 52)
                        } else if row_resp.hovered() {
                            p.bg_card_hover
                        } else if is_search_active {
                            Color32::from_rgba_unmultiplied(p.accent_cyan.r(), p.accent_cyan.g(), p.accent_cyan.b(), 30)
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

                        if is_selected {
                            row_painter.rect_stroke(card_rect, Rounding::same(6.0), Stroke::new(1.5_f32, p.accent_pink));
                        } else if row_resp.hovered() {
                            row_painter.rect_stroke(card_rect, Rounding::same(6.0), Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(level_color.r(), level_color.g(), level_color.b(), 130)));
                        }

                        let stripe = egui::Rect::from_min_max(
                            Pos2::new(card_rect.left(), card_rect.top() + 3.0),
                            Pos2::new(card_rect.left() + 3.5, card_rect.bottom() - 3.0),
                        );
                        row_painter.rect_filled(stripe, Rounding::same(2.0), level_color);

                        let y = card_rect.center().y;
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

                        let pill_rect = egui::Rect::from_min_size(Pos2::new(card_rect.left() + 64.0 * col_s, y - 9.5 * s), vec2(82.0 * col_s, 19.0 * s));
                        row_painter.rect_filled(pill_rect, Rounding::same(9.0), Color32::from_rgba_unmultiplied(level_color.r(), level_color.g(), level_color.b(), 42));
                        row_painter.rect_stroke(pill_rect, Rounding::same(9.0), Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(level_color.r(), level_color.g(), level_color.b(), 130)));
                        row_painter.text(pill_rect.center(), egui::Align2::CENTER_CENTER, entry.level.anime_badge(), FontId::proportional(10.5 * s), level_color);

                        let ts_str = if entry.timestamp.is_empty() { "--:--:--".to_string() } else { truncate_chars(&entry.timestamp, 19) };
                        row_painter.text(Pos2::new(card_rect.left() + 158.0 * col_s, y), egui::Align2::LEFT_CENTER, ts_str, FontId::monospace(10.8 * s), p.accent_cyan);

                        let svc_hash = entry.service.bytes().fold(0usize, |acc, b| acc.wrapping_add(b as usize));
                        let svc_palette = [p.accent_yellow, p.accent_purple, p.accent_green, p.accent_pink, p.accent_cyan];
                        let svc_color = svc_palette[svc_hash % svc_palette.len()];
                        let svc_pill = egui::Rect::from_min_size(Pos2::new(card_rect.left() + 306.0 * col_s, y - 9.0 * s), vec2(138.0 * col_s, 18.0 * s));
                        row_painter.rect_filled(svc_pill, Rounding::same(5.0), Color32::from_rgba_unmultiplied(svc_color.r(), svc_color.g(), svc_color.b(), 26));
                        row_painter.rect_stroke(svc_pill, Rounding::same(5.0), Stroke::new(0.6_f32, Color32::from_rgba_unmultiplied(svc_color.r(), svc_color.g(), svc_color.b(), 85)));
                        row_painter.text(Pos2::new(svc_pill.left() + 6.0, y), egui::Align2::LEFT_CENTER, truncate_chars(&entry.service, 18), FontId::proportional(11.0 * s), svc_color);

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
                        row_painter.text(
                            Pos2::new(card_rect.left() + 456.0 * col_s, y),
                            egui::Align2::LEFT_CENTER,
                            truncate_chars(&entry.message, 160),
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
            } else {
                self.bookmark_notes.remove(&idx);
            }
            if self.show_bookmarked_only {
                self.recompute_filters();
            }
        }

        // D) Holographic Inspector Drawer (with optional ±3 context lines!)
        if let Some(sel_idx) = self.selected_entry_idx {
            let is_pinned = self.bookmarked_indices.contains(&sel_idx);
            let mut toggle_sel_pin = false;
            let mut filter_this_unit: Option<String> = None;

            if let Some(entry) = self.entries.get(sel_idx) {
                let ec = entry.level.color(p);
                let svc_name = entry.service.clone();
                let ctx_start = sel_idx.saturating_sub(3);
                let ctx_end = (sel_idx + 4).min(self.entries.len());

                ui.add_space(4.0);
                ui.push_id("inspector_drawer", |ui| {
                    egui::Frame::none()
                        .fill(p.bg_card)
                        .rounding(Rounding::same(10.0))
                        .stroke(Stroke::new(1.4_f32, ec))
                        .inner_margin(egui::Margin::symmetric(14.0, 10.0))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("🔮 HOLOGRAPHIC LOG INSPECTOR").font(FontId::proportional(13.5 * s)).color(p.accent_pink).strong());
                                ui.colored_label(ec, RichText::new(format!("{}  {}", entry.level.anime_badge(), entry.level.anime_kaomoji())).strong());

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.button("✖ Close").clicked() {
                                        self.selected_entry_idx = None;
                                    }
                                    if ui.button(if is_pinned { "★ Unpin" } else { "⭐ Pin" }).clicked() {
                                        toggle_sel_pin = true;
                                    }
                                    if ui.button("🍙 Filter Unit").clicked() {
                                        filter_this_unit = Some(svc_name.clone());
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

                            ui.horizontal_wrapped(|ui| {
                                ui.colored_label(p.accent_purple, format!("LINE #{}", entry.line_number));
                                ui.separator();
                                ui.colored_label(p.accent_cyan, format!("TIME: {}", entry.timestamp));
                                ui.separator();
                                ui.colored_label(p.accent_yellow, format!("UNIT: {}", entry.service));
                                ui.separator();
                                ui.checkbox(&mut self.show_context_lines, "±3 Context Lines");
                            });

                            ui.add_space(4.0);
                            ScrollArea::vertical().max_height(110.0).show(ui, |ui| {
                                if self.show_context_lines {
                                    for i in ctx_start..ctx_end {
                                        if let Some(ce) = self.entries.get(i) {
                                            let is_cur = i == sel_idx;
                                            let col = if is_cur { ce.level.color(p) } else { p.text_muted };
                                            let prefix = if is_cur { "▶" } else { " " };
                                            ui.label(
                                                RichText::new(format!("{} #{:>5} | {}", prefix, ce.line_number, ce.raw))
                                                    .font(FontId::monospace(10.8 * s))
                                                    .color(col),
                                            );
                                        }
                                    }
                                } else {
                                    ui.add(
                                        TextEdit::multiline(&mut entry.raw.as_str())
                                            .font(TextStyle::Monospace)
                                            .desired_width(ui.available_width()),
                                    );
                                }
                            });
                        });
                });
            }

            if toggle_sel_pin {
                if !self.bookmarked_indices.remove(&sel_idx) {
                    self.bookmarked_indices.insert(sel_idx);
                } else {
                    self.bookmark_notes.remove(&sel_idx);
                }
                if self.show_bookmarked_only {
                    self.recompute_filters();
                }
            }
            if let Some(unit) = filter_this_unit {
                self.selected_service_filter = Some(unit);
                self.recompute_filters();
            }
        }
    }

    fn render_bookmarks_tab(&mut self, ui: &mut egui::Ui, p: &crate::theme::AnimePalette, s: f32) {
        egui::Frame::none()
            .fill(Color32::from_rgba_unmultiplied(p.bg_card.r(), p.bg_card.g(), p.bg_card.b(), 220))
            .rounding(Rounding::same(10.0))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(p.accent_yellow.r(), p.accent_yellow.g(), p.accent_yellow.b(), 120)))
            .inner_margin(egui::Margin::symmetric(12.0, 10.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("⭐ PINNED BOOKMARKS & ANALYST NOTES ({})", self.bookmarked_indices.len()))
                            .font(FontId::proportional(15.0 * s))
                            .color(p.accent_yellow)
                            .strong(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("📝 Export Report (.md)").clicked() {
                            self.export_analysis_markdown();
                        }
                        if !self.bookmarked_indices.is_empty() && ui.button("📋 Copy Markdown").clicked() {
                            let mut sorted: Vec<usize> = self.bookmarked_indices.iter().copied().collect();
                            sorted.sort_unstable();
                            let mut md = String::from("## ⭐ NekoLog Pinned Bookmarks\n\n");
                            for idx in sorted {
                                if let Some(entry) = self.entries.get(idx) {
                                    md.push_str(&format!("- **Line #{}** [{}] `{}` — `{}`\n", entry.line_number, entry.level.label(), entry.service, entry.raw));
                                    if let Some(note) = self.bookmark_notes.get(&idx) {
                                        if !note.trim().is_empty() {
                                            md.push_str(&format!("  - *Note:* {}\n", note.trim()));
                                        }
                                    }
                                }
                            }
                            ui.ctx().copy_text(md);
                            self.notification = Some(("📋 Copied pinned bookmarks as Markdown!".into(), 3.0));
                        }
                        if !self.bookmarked_indices.is_empty() && ui.button("🧹 Clear All Pins").clicked() {
                            self.bookmarked_indices.clear();
                            self.bookmark_notes.clear();
                        }
                    });
                });
            });

        ui.add_space(8.0);

        if self.bookmarked_indices.is_empty() {
            ui.colored_label(p.text_muted, "No bookmarks pinned yet. Right-click any line in Live Stream or click ⭐ Pin inside the Inspector Drawer.");
            return;
        }

        let mut sorted: Vec<usize> = self.bookmarked_indices.iter().copied().collect();
        sorted.sort_unstable();
        let mut to_unpin: Option<usize> = None;
        let mut to_jump: Option<usize> = None;

        ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            for idx in sorted {
                let Some(entry) = self.entries.get(idx) else {
                    continue;
                };
                let ec = entry.level.color(p);
                egui::Frame::none()
                    .fill(Color32::from_rgba_unmultiplied(p.bg_card.r(), p.bg_card.g(), p.bg_card.b(), 210))
                    .rounding(Rounding::same(8.0))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(ec.r(), ec.g(), ec.b(), 110)))
                    .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(format!("★ Line #{}", entry.line_number)).font(FontId::monospace(11.5 * s)).color(p.accent_yellow).strong());
                            ui.label(RichText::new(entry.level.anime_badge()).font(FontId::proportional(10.5 * s)).color(ec));
                            ui.label(RichText::new(&entry.timestamp).font(FontId::monospace(10.5 * s)).color(p.accent_cyan));
                            ui.label(RichText::new(&entry.service).font(FontId::monospace(11.0 * s)).color(p.accent_purple));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("☆ Unpin").clicked() {
                                    to_unpin = Some(idx);
                                }
                                if ui.small_button("Jump to Stream").clicked() {
                                    to_jump = Some(idx);
                                }
                            });
                        });
                        ui.label(RichText::new(&entry.raw).font(FontId::monospace(11.0 * s)).color(p.text_primary));
                        ui.add_space(4.0);
                        let note = self.bookmark_notes.entry(idx).or_default();
                        ui.add(
                            TextEdit::singleline(note)
                                .hint_text("Add analyst note for this log entry...")
                                .desired_width(ui.available_width()),
                        );
                    });
                ui.add_space(6.0);
            }
        });

        if let Some(idx) = to_unpin {
            self.bookmarked_indices.remove(&idx);
            self.bookmark_notes.remove(&idx);
        }
        if let Some(idx) = to_jump {
            self.selected_entry_idx = Some(idx);
            self.active_tab = AnalystTab::LiveStream;
        }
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
