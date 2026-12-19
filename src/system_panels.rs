use egui::{
    Align, Color32, FontId, Layout, ProgressBar, RichText, Rounding, ScrollArea, Stroke,
    TextEdit, Ui,
};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::task_manager::{format_bytes, ProcessItem};
use crate::theme::AnimePalette;

// ==========================================
// 1. STARTUP APPS PANEL (XDG Autostart)
// ==========================================

#[derive(Debug, Clone)]
pub struct StartupEntry {
    pub file_name: String,
    pub path: PathBuf,
    pub name: String,
    pub exec: String,
    pub comment: String,
    pub enabled: bool,
    pub is_user: bool,
}

pub struct StartupAppsState {
    pub entries: Vec<StartupEntry>,
    pub search_query: String,
    pub status_msg: Option<(String, f32)>,
    loaded: bool,
}

impl StartupAppsState {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            search_query: String::new(),
            status_msg: None,
            loaded: false,
        }
    }

    pub fn ensure_loaded(&mut self) {
        if !self.loaded {
            self.refresh();
        }
    }

    pub fn refresh(&mut self) {
        self.loaded = true;
        let mut by_file: BTreeMap<String, StartupEntry> = BTreeMap::new();

        // System entries first
        let sys_dir = Path::new("/etc/xdg/autostart");
        if let Ok(dir) = fs::read_dir(sys_dir) {
            for ent in dir.flatten() {
                let p = ent.path();
                if p.extension().and_then(|s| s.to_str()) == Some("desktop") {
                    if let Some(parsed) = parse_desktop_entry(&p, false) {
                        by_file.insert(parsed.file_name.clone(), parsed);
                    }
                }
            }
        }

        // User entries override system entries
        if let Ok(home) = std::env::var("HOME") {
            let user_dir = PathBuf::from(home).join(".config/autostart");
            if let Ok(dir) = fs::read_dir(user_dir) {
                for ent in dir.flatten() {
                    let p = ent.path();
                    if p.extension().and_then(|s| s.to_str()) == Some("desktop") {
                        if let Some(parsed) = parse_desktop_entry(&p, true) {
                            by_file.insert(parsed.file_name.clone(), parsed);
                        }
                    }
                }
            }
        }

        self.entries = by_file.into_values().collect();
    }

    pub fn set_enabled(&mut self, idx: usize, enable: bool) {
        let Some(entry) = self.entries.get(idx).cloned() else {
            return;
        };

        let Ok(home) = std::env::var("HOME") else {
            self.status_msg = Some(("⚠️ Could not locate $HOME directory.".into(), 4.0));
            return;
        };
        let user_dir = PathBuf::from(home).join(".config/autostart");
        let _ = fs::create_dir_all(&user_dir);
        let target_path = user_dir.join(&entry.file_name);

        let base_content = fs::read_to_string(&target_path)
            .or_else(|_| fs::read_to_string(&entry.path))
            .unwrap_or_else(|_| {
                format!(
                    "[Desktop Entry]\nType=Application\nName={}\nExec={}\nComment={}\n",
                    entry.name, entry.exec, entry.comment
                )
            });

        let mut new_lines = Vec::new();
        let mut saw_hidden = false;
        let mut saw_gnome = false;
        for line in base_content.lines() {
            if line.starts_with("Hidden=") {
                new_lines.push(format!("Hidden={}", if enable { "false" } else { "true" }));
                saw_hidden = true;
            } else if line.starts_with("X-GNOME-Autostart-enabled=") {
                new_lines.push(format!(
                    "X-GNOME-Autostart-enabled={}",
                    if enable { "true" } else { "false" }
                ));
                saw_gnome = true;
            } else {
                new_lines.push(line.to_string());
            }
        }
        if !saw_hidden {
            new_lines.push(format!("Hidden={}", if enable { "false" } else { "true" }));
        }
        if !saw_gnome {
            new_lines.push(format!(
                "X-GNOME-Autostart-enabled={}",
                if enable { "true" } else { "false" }
            ));
        }

        let content = format!("{}\n", new_lines.join("\n"));
        match fs::write(&target_path, content) {
            Ok(_) => {
                self.status_msg = Some((
                    format!(
                        "✨ {} startup app: {}",
                        if enable { "Enabled" } else { "Disabled" },
                        entry.name
                    ),
                    4.0,
                ));
                self.refresh();
            }
            Err(e) => {
                self.status_msg = Some((format!("⚠️ Failed updating {}: {}", entry.name, e), 5.0));
            }
        }
    }

    pub fn render(&mut self, ui: &mut Ui, p: &AnimePalette, s: f32) {
        self.ensure_loaded();

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("🚀 Startup Applications (XDG Autostart)")
                    .font(FontId::proportional(15.0 * s))
                    .color(p.accent_cyan)
                    .strong(),
            );
            ui.separator();
            ui.add(
                TextEdit::singleline(&mut self.search_query)
                    .hint_text("Search startup apps...")
                    .desired_width(200.0),
            );
            if ui.button("🔄 Refresh").clicked() {
                self.refresh();
            }
            if let Some((ref msg, _)) = self.status_msg {
                ui.colored_label(p.accent_pink, msg);
            }
        });

        ui.add_space(6.0);

        let q = self.search_query.to_lowercase();
        let mut toggle_action: Option<(usize, bool)> = None;

        ScrollArea::vertical().show(ui, |ui| {
            let mut shown = 0usize;
            for (idx, entry) in self.entries.iter().enumerate() {
                if !q.is_empty()
                    && !entry.name.to_lowercase().contains(&q)
                    && !entry.exec.to_lowercase().contains(&q)
                    && !entry.comment.to_lowercase().contains(&q)
                {
                    continue;
                }
                shown += 1;

                let accent = if entry.enabled {
                    p.accent_green
                } else {
                    p.text_muted
                };

                egui::Frame::none()
                    .fill(p.bg_card)
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                    .stroke(Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_premultiplied(accent.r(), accent.g(), accent.b(), 70),
                    ))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let dot = if entry.enabled {
                                "● ENABLED"
                            } else {
                                "○ DISABLED"
                            };
                            ui.colored_label(
                                accent,
                                RichText::new(dot)
                                    .font(FontId::monospace(11.0 * s))
                                    .strong(),
                            );
                            ui.label(
                                RichText::new(&entry.name)
                                    .font(FontId::proportional(13.5 * s))
                                    .color(p.text_primary)
                                    .strong(),
                            );
                            let src_badge = if entry.is_user {
                                "USER"
                            } else {
                                "SYSTEM"
                            };
                            ui.colored_label(
                                p.accent_purple,
                                RichText::new(format!("[{}]", src_badge))
                                    .font(FontId::monospace(10.5 * s)),
                            );

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let label = if entry.enabled {
                                    "⏸ Disable"
                                } else {
                                    "▶ Enable"
                                };
                                if ui.button(label).clicked() {
                                    toggle_action = Some((idx, !entry.enabled));
                                }
                            });
                        });

                        if !entry.comment.is_empty() {
                            ui.colored_label(
                                p.text_muted,
                                RichText::new(&entry.comment).font(FontId::proportional(11.5 * s)),
                            );
                        }
                        if !entry.exec.is_empty() {
                            ui.colored_label(
                                p.accent_cyan,
                                RichText::new(format!("Exec: {}", entry.exec))
                                    .font(FontId::monospace(11.0 * s)),
                            );
                        }
                    });
                ui.add_space(5.0);
            }

            if shown == 0 {
                ui.colored_label(
                    p.text_muted,
                    "No matching startup entries found in ~/.config/autostart or /etc/xdg/autostart.",
                );
            }
        });

        if let Some((idx, en)) = toggle_action {
            self.set_enabled(idx, en);
        }
    }
}

fn parse_desktop_entry(path: &Path, is_user: bool) -> Option<StartupEntry> {
    let content = fs::read_to_string(path).ok()?;
    let file_name = path.file_name()?.to_string_lossy().to_string();
    let mut name = String::new();
    let mut exec = String::new();
    let mut comment = String::new();
    let mut hidden = false;
    let mut gnome_enabled = true;
    let mut in_main_section = false;

    for line in content.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_main_section = t == "[Desktop Entry]";
            continue;
        }
        if !in_main_section {
            continue;
        }
        if let Some(v) = t.strip_prefix("Name=") {
            if name.is_empty() {
                name = v.to_string();
            }
        } else if let Some(v) = t.strip_prefix("Exec=") {
            if exec.is_empty() {
                exec = v.to_string();
            }
        } else if let Some(v) = t.strip_prefix("Comment=") {
            if comment.is_empty() {
                comment = v.to_string();
            }
        } else if let Some(v) = t.strip_prefix("Hidden=") {
            hidden = v.eq_ignore_ascii_case("true");
        } else if let Some(v) = t.strip_prefix("X-GNOME-Autostart-enabled=") {
            gnome_enabled = !v.eq_ignore_ascii_case("false");
        }
    }

    if name.is_empty() {
        name = file_name.trim_end_matches(".desktop").to_string();
    }

    Some(StartupEntry {
        file_name,
        path: path.to_path_buf(),
        name,
        exec,
        comment,
        enabled: !hidden && gnome_enabled,
        is_user,
    })
}

// ==========================================
// 2. USERS & SESSIONS PANEL
// ==========================================

#[derive(Debug, Clone)]
pub struct UserSessionRow {
    pub user: String,
    pub session_id: String,
    pub seat_or_tty: String,
    #[allow(dead_code)]
    pub status: String,
}

pub fn read_active_sessions() -> Vec<UserSessionRow> {
    let mut rows = Vec::new();
    if let Ok(out) = Command::new("loginctl")
        .args(["list-sessions", "--no-legend", "--no-pager"])
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 3 {
                    let sid = parts[0].to_string();
                    let user = parts[2].to_string();
                    let seat = parts.get(3).copied().unwrap_or("local").to_string();
                    let tty = parts.get(4).copied().unwrap_or("session").to_string();
                    rows.push(UserSessionRow {
                        user,
                        session_id: sid,
                        seat_or_tty: format!("{} / {}", seat, tty),
                        status: "ACTIVE".into(),
                    });
                }
            }
        }
    }
    if rows.is_empty() {
        if let Ok(out) = Command::new("who").output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                for (i, line) in text.lines().enumerate() {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if parts.len() >= 2 {
                        rows.push(UserSessionRow {
                            user: parts[0].to_string(),
                            session_id: format!("tty{}", i),
                            seat_or_tty: parts[1].to_string(),
                            status: "LOGGED IN".into(),
                        });
                    }
                }
            }
        }
    }
    rows
}

pub fn render_users_tab(
    ui: &mut Ui,
    p: &AnimePalette,
    s: f32,
    processes: &[ProcessItem],
    sessions: &[UserSessionRow],
    mem_total: u64,
) -> Option<(u32, i32, &'static str)> {
    let mut signal_action = None;

    ScrollArea::vertical().show(ui, |ui| {
        ui.label(
            RichText::new("👥 Logged-In Users & Resource Ownership")
                .font(FontId::proportional(15.0 * s))
                .color(p.accent_cyan)
                .strong(),
        );
        ui.add_space(6.0);

        // Group processes by user
        let mut by_user: BTreeMap<String, Vec<&ProcessItem>> = BTreeMap::new();
        for proc in processes {
            by_user.entry(proc.user.clone()).or_default().push(proc);
        }

        let mut session_map: HashMap<String, Vec<&UserSessionRow>> = HashMap::new();
        for sess in sessions {
            session_map.entry(sess.user.clone()).or_default().push(sess);
        }

        for (user, mut u_procs) in by_user {
            u_procs.sort_by(|a, b| {
                b.cpu_percent
                    .partial_cmp(&a.cpu_percent)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });

            let total_cpu: f32 = u_procs.iter().map(|pr| pr.cpu_percent).sum();
            let total_mem: u64 = u_procs.iter().map(|pr| pr.mem_bytes).sum();
            let mem_pct = (total_mem as f32 / mem_total.max(1) as f32).clamp(0.0, 1.0);
            let is_logged = session_map.contains_key(&user);
            let border = if is_logged {
                p.accent_pink
            } else {
                p.accent_purple
            };

            egui::Frame::none()
                .fill(p.bg_card)
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::symmetric(12.0, 9.0))
                .stroke(Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_premultiplied(border.r(), border.g(), border.b(), 80),
                ))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let badge = if is_logged { "🌸 ACTIVE USER" } else { "⚙️ SYSTEM" };
                        ui.colored_label(
                            border,
                            RichText::new(badge).font(FontId::monospace(10.5 * s)).strong(),
                        );
                        ui.label(
                            RichText::new(&user)
                                .font(FontId::proportional(14.0 * s))
                                .color(p.text_primary)
                                .strong(),
                        );
                        ui.separator();
                        ui.colored_label(
                            p.accent_cyan,
                            format!("{} processes", u_procs.len()),
                        );
                        ui.separator();
                        ui.colored_label(
                            p.accent_green,
                            format!("CPU: {:.1}%", total_cpu),
                        );
                        ui.separator();
                        ui.colored_label(
                            p.accent_purple,
                            format!("RAM: {} ({:.1}%)", format_bytes(total_mem), mem_pct * 100.0),
                        );
                        if let Some(sess_list) = session_map.get(&user) {
                            let sinfo: Vec<String> = sess_list
                                .iter()
                                .map(|sr| format!("{} [{}]", sr.session_id, sr.seat_or_tty))
                                .collect();
                            ui.separator();
                            ui.colored_label(p.accent_yellow, sinfo.join(", "));
                        }
                    });

                    ui.add_space(3.0);
                    ui.add(ProgressBar::new(mem_pct).fill(p.accent_purple).desired_height(5.0));

                    ui.collapsing(
                        RichText::new(format!("Show top processes for {}", user))
                            .font(FontId::proportional(11.5 * s)),
                        |ui| {
                            for pr in u_procs.iter().take(12) {
                                ui.horizontal_wrapped(|ui| {
                                    ui.colored_label(
                                        p.accent_cyan,
                                        RichText::new(format!("PID {:>6}", pr.pid))
                                            .font(FontId::monospace(11.0 * s)),
                                    );
                                    ui.label(
                                        RichText::new(&pr.name)
                                            .font(FontId::proportional(12.0 * s))
                                            .color(p.text_primary)
                                            .strong(),
                                    );
                                    ui.colored_label(
                                        p.accent_green,
                                        format!("{:.1}% CPU", pr.cpu_percent),
                                    );
                                    ui.colored_label(
                                        p.accent_purple,
                                        format_bytes(pr.mem_bytes),
                                    );
                                    if ui.small_button("🛑 End").clicked() {
                                        signal_action = Some((pr.pid, 15, "SIGTERM (15)"));
                                    }
                                });
                            }
                        },
                    );
                });
            ui.add_space(5.0);
        }
    });

    signal_action
}

// ==========================================
// 3. SYSTEM SERVICES PANEL (systemd / runit / openrc / sysvinit)
// ==========================================

#[derive(Debug, Clone)]
pub struct ServiceItem {
    pub name: String,
    pub description: String,
    pub active_state: String,
    pub sub_state: String,
    #[allow(dead_code)]
    pub manager: String,
}

pub struct ServicesState {
    pub services: Vec<ServiceItem>,
    pub manager_name: String,
    pub search_query: String,
    pub only_active: bool,
    pub status_msg: Option<(String, f32)>,
    loaded: bool,
}

impl ServicesState {
    pub fn new() -> Self {
        Self {
            services: Vec::new(),
            manager_name: "Unknown".into(),
            search_query: String::new(),
            only_active: false,
            status_msg: None,
            loaded: false,
        }
    }

    pub fn ensure_loaded(&mut self) {
        if !self.loaded {
            self.refresh();
        }
    }

    pub fn refresh(&mut self) {
        self.loaded = true;
        self.services.clear();

        // 1. Try systemd
        if let Ok(out) = Command::new("systemctl")
            .args([
                "list-units",
                "--type=service",
                "--all",
                "--no-pager",
                "--no-legend",
            ])
            .output()
        {
            if out.status.success() {
                self.manager_name = "systemd".into();
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    let trimmed = line.trim().trim_start_matches('●').trim();
                    let parts: Vec<&str> = trimmed.split_whitespace().collect();
                    if parts.len() >= 4 {
                        let name = parts[0].to_string();
                        let active_state = parts[2].to_string();
                        let sub_state = parts[3].to_string();
                        let description = if parts.len() > 4 {
                            parts[4..].join(" ")
                        } else {
                            String::new()
                        };
                        self.services.push(ServiceItem {
                            name,
                            description,
                            active_state,
                            sub_state,
                            manager: "systemd".into(),
                        });
                    }
                }
                return;
            }
        }

        // 2. Fallback: runit (/var/service)
        if Path::new("/var/service").is_dir() {
            self.manager_name = "runit".into();
            if let Ok(entries) = fs::read_dir("/var/service") {
                for e in entries.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    self.services.push(ServiceItem {
                        name,
                        description: "runit supervised service".into(),
                        active_state: "active".into(),
                        sub_state: "running".into(),
                        manager: "runit".into(),
                    });
                }
            }
            return;
        }

        // 3. Fallback: SysVinit (/etc/init.d)
        if Path::new("/etc/init.d").is_dir() {
            self.manager_name = "sysvinit".into();
            if let Ok(entries) = fs::read_dir("/etc/init.d") {
                for e in entries.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name == "README" || name.starts_with('.') {
                        continue;
                    }
                    self.services.push(ServiceItem {
                        name,
                        description: "SysVinit service script".into(),
                        active_state: "unknown".into(),
                        sub_state: "installed".into(),
                        manager: "sysvinit".into(),
                    });
                }
            }
        }
    }

    pub fn control_service(&mut self, name: &str, action: &str) {
        let res = match self.manager_name.as_str() {
            "systemd" => Command::new("systemctl").args([action, name]).output(),
            "runit" => Command::new("sv").args([action, name]).output(),
            _ => Command::new("service").args([name, action]).output(),
        };

        match res {
            Ok(out) if out.status.success() => {
                self.status_msg = Some((format!("✨ {} {} succeeded!", action, name), 4.0));
                self.refresh();
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                self.status_msg = Some((
                    format!(
                        "⚠️ {} {} failed ({})",
                        action,
                        name,
                        if err.is_empty() {
                            "permission denied or error"
                        } else {
                            &err
                        }
                    ),
                    6.0,
                ));
            }
            Err(e) => {
                self.status_msg = Some((format!("⚠️ Command error: {}", e), 5.0));
            }
        }
    }

    pub fn render(&mut self, ui: &mut Ui, p: &AnimePalette, s: f32) {
        self.ensure_loaded();

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("⚙️ System Services [{}]", self.manager_name))
                    .font(FontId::proportional(15.0 * s))
                    .color(p.accent_cyan)
                    .strong(),
            );
            ui.separator();
            ui.add(
                TextEdit::singleline(&mut self.search_query)
                    .hint_text("Search service name or description...")
                    .desired_width(220.0),
            );
            ui.checkbox(&mut self.only_active, "Only Active");
            if ui.button("🔄 Refresh").clicked() {
                self.refresh();
            }
            if let Some((ref msg, _)) = self.status_msg {
                ui.colored_label(p.accent_pink, msg);
            }
        });

        ui.add_space(6.0);

        let q = self.search_query.to_lowercase();
        let mut pending_action: Option<(String, &'static str)> = None;

        ScrollArea::vertical().show(ui, |ui| {
            for svc in &self.services {
                if self.only_active && svc.active_state != "active" {
                    continue;
                }
                if !q.is_empty()
                    && !svc.name.to_lowercase().contains(&q)
                    && !svc.description.to_lowercase().contains(&q)
                {
                    continue;
                }

                let is_active = svc.active_state == "active";
                let is_failed = svc.active_state == "failed";
                let col = if is_failed {
                    p.accent_red
                } else if is_active {
                    p.accent_green
                } else {
                    p.text_muted
                };

                egui::Frame::none()
                    .fill(p.bg_card)
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                    .stroke(Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_premultiplied(col.r(), col.g(), col.b(), 55),
                    ))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let badge = if is_failed {
                                "✖ FAILED"
                            } else if is_active {
                                "● ACTIVE"
                            } else {
                                "○ INACTIVE"
                            };
                            ui.colored_label(
                                col,
                                RichText::new(badge).font(FontId::monospace(10.5 * s)).strong(),
                            );
                            ui.label(
                                RichText::new(&svc.name)
                                    .font(FontId::proportional(13.0 * s))
                                    .color(p.text_primary)
                                    .strong(),
                            );
                            ui.colored_label(
                                p.accent_purple,
                                RichText::new(format!("({})", svc.sub_state))
                                    .font(FontId::monospace(10.5 * s)),
                            );

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("🔄 Restart").clicked() {
                                    pending_action = Some((svc.name.clone(), "restart"));
                                }
                                if is_active {
                                    if ui.small_button("⏹ Stop").clicked() {
                                        pending_action = Some((svc.name.clone(), "stop"));
                                    }
                                } else if ui.small_button("▶ Start").clicked() {
                                    pending_action = Some((svc.name.clone(), "start"));
                                }
                            });
                        });

                        if !svc.description.is_empty() {
                            ui.colored_label(
                                p.text_muted,
                                RichText::new(&svc.description).font(FontId::proportional(11.5 * s)),
                            );
                        }
                    });
                ui.add_space(4.0);
            }
        });

        if let Some((name, action)) = pending_action {
            self.control_service(&name, action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_startup_apps_state_init() {
        let state = StartupAppsState::new();
        assert!(state.entries.is_empty());
    }

    #[test]
    fn test_services_state_init() {
        let state = ServicesState::new();
        assert_eq!(state.manager_name, "Unknown");
    }
}
