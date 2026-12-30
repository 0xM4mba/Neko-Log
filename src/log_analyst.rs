use egui::{vec2, Align, Color32, FontId, Layout, Pos2, Rect, RichText, Rounding, ScrollArea, Stroke, Ui};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::log_entry::{LogEntry, LogLevel};
use crate::theme::AnimePalette;

#[derive(Debug, Clone)]
pub struct ServiceStat {
    pub service: String,
    pub total: usize,
    pub errors: usize,
    pub warns: usize,
}

#[derive(Debug, Clone)]
pub struct ErrorSignature {
    pub signature: String,
    pub count: usize,
    pub first_line: usize,
    pub last_line: usize,
    #[allow(dead_code)]
    pub first_ts: String,
    pub last_ts: String,
    pub sample_idx: usize,
    pub sample_service: String,
    pub level: LogLevel,
}

#[derive(Debug, Clone)]
pub struct ExtractedItem {
    pub value: String,
    pub count: usize,
}

#[derive(Debug, Clone, Default)]
pub struct TimelineBucket {
    pub total: usize,
    pub warns: usize,
    pub errors: usize,
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct SecurityFinding {
    pub category: String,
    pub severity: &'static str,
    pub count: usize,
    pub filter_query: String,
    pub sample_idx: usize,
}

#[derive(Debug, Clone, Default)]
pub struct LogAnalysisReport {
    pub total_analyzed: usize,
    pub unique_services: usize,
    pub level_counts: Vec<(LogLevel, usize)>,
    pub total_errors: usize,
    pub total_warns: usize,
    pub error_ratio_pct: f32,
    pub health_score: u8,
    pub security_findings: Vec<SecurityFinding>,
    pub top_services: Vec<ServiceStat>,
    pub top_error_signatures: Vec<ErrorSignature>,
    pub timeline: Vec<TimelineBucket>,
    pub ipv4s: Vec<ExtractedItem>,
    pub urls: Vec<ExtractedItem>,
    pub file_paths: Vec<ExtractedItem>,
    pub http_statuses: Vec<ExtractedItem>,
    pub auth_events: Vec<ExtractedItem>,
    pub pids: Vec<ExtractedItem>,
    pub peak_bucket_count: usize,
    #[allow(dead_code)]
    pub peak_bucket_errors: usize,
    pub anomaly_summary: String,
}

#[derive(Debug, Clone)]
pub enum AnalystAction {
    FilterByService(String),
    FilterByQuery(String),
    JumpToEntry(usize),
    CopyText(String, String),
    ExportMarkdownReport,
}

static NORM_HEX_RE: OnceLock<Regex> = OnceLock::new();
static NORM_IP_RE: OnceLock<Regex> = OnceLock::new();
static NORM_PID_RE: OnceLock<Regex> = OnceLock::new();
static NORM_NUM_RE: OnceLock<Regex> = OnceLock::new();
static IPV4_RE: OnceLock<Regex> = OnceLock::new();
static URL_RE: OnceLock<Regex> = OnceLock::new();
static PATH_RE: OnceLock<Regex> = OnceLock::new();
static HTTP_RE: OnceLock<Regex> = OnceLock::new();
static AUTH_USER_RE: OnceLock<Regex> = OnceLock::new();
static PID_RE: OnceLock<Regex> = OnceLock::new();

/// Normalize dynamic tokens in an error message so recurring issues group together.
pub fn normalize_signature(msg: &str) -> String {
    let ip_re = NORM_IP_RE.get_or_init(|| Regex::new(r"\b\d{1,3}(?:\.\d{1,3}){3}(?::\d+)?\b").unwrap());
    let hex_re = NORM_HEX_RE.get_or_init(|| Regex::new(r"\b0x[0-9a-fA-F]+\b").unwrap());
    let pid_re = NORM_PID_RE.get_or_init(|| Regex::new(r"\[\d+\]").unwrap());
    let num_re = NORM_NUM_RE.get_or_init(|| Regex::new(r"\b\d{2,}\b").unwrap());

    let s = ip_re.replace_all(msg.trim(), "<IP>");
    let s = hex_re.replace_all(&s, "<HEX>");
    let s = pid_re.replace_all(&s, "[<PID>]");
    let s = num_re.replace_all(&s, "<NUM>");
    let cleaned = s.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_str(&cleaned, 110)
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let keep = max_chars.saturating_sub(3);
        let prefix: String = s.chars().take(keep).collect();
        format!("{}...", prefix)
    }
}

fn top_extracted(map: HashMap<String, usize>, limit: usize) -> Vec<ExtractedItem> {
    let mut items: Vec<ExtractedItem> = map
        .into_iter()
        .map(|(value, count)| ExtractedItem { value, count })
        .collect();
    items.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.value.cmp(&b.value)));
    items.truncate(limit);
    items
}

pub fn analyze_entries(entries: &[LogEntry], indices: &[usize]) -> LogAnalysisReport {
    let total = indices.len();
    if total == 0 {
        return LogAnalysisReport {
            anomaly_summary: "No log lines in current view. Load a log source or clear filters to begin analysis.".into(),
            ..Default::default()
        };
    }

    let ordered_levels = [
        LogLevel::Fatal,
        LogLevel::Critical,
        LogLevel::Error,
        LogLevel::Warn,
        LogLevel::Notice,
        LogLevel::Info,
        LogLevel::Debug,
        LogLevel::Trace,
        LogLevel::Unknown,
    ];
    let mut lvl_map: HashMap<LogLevel, usize> = HashMap::new();
    let mut svc_map: HashMap<String, ServiceStat> = HashMap::new();
    let mut sig_map: HashMap<String, ErrorSignature> = HashMap::new();

    let mut ipv4_map: HashMap<String, usize> = HashMap::new();
    let mut url_map: HashMap<String, usize> = HashMap::new();
    let mut path_map: HashMap<String, usize> = HashMap::new();
    let mut http_map: HashMap<String, usize> = HashMap::new();
    let mut auth_map: HashMap<String, usize> = HashMap::new();
    let mut pid_map: HashMap<String, usize> = HashMap::new();

    let ipv4_re = IPV4_RE.get_or_init(|| {
        Regex::new(r"\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b").unwrap()
    });
    let url_re = URL_RE.get_or_init(|| Regex::new(r#"https?://[^\s'"<>]+"#).unwrap());
    let path_re = PATH_RE.get_or_init(|| {
        Regex::new(r#"(?:^|[\s='"(])(/(?:etc|var|usr|opt|home|root|tmp|run|proc|sys|dev|srv|boot)/[a-zA-Z0-9._/\-]+)"#).unwrap()
    });
    let http_re = HTTP_RE.get_or_init(|| {
        Regex::new(r#"(?i)(?:status|code|http/\d\.\d["']?)\s*[=:]?\s*([1-5]\d{2})\b"#).unwrap()
    });
    let auth_user_re = AUTH_USER_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:user(?:name)?=|for (?:invalid user )?)([a-zA-Z_][a-zA-Z0-9._\-]{1,31})").unwrap()
    });
    let pid_re = PID_RE.get_or_init(|| Regex::new(r"(?:\bpid=|\bPID\s*[:=]?\s*|\[)(\d{2,7})(?:\]|\b)").unwrap());

    // Timeline buckets (up to 48 buckets across the filtered range)
    let bucket_count = total.clamp(1, 48);
    let mut timeline = vec![TimelineBucket::default(); bucket_count];

    let mut total_errors = 0usize;
    let mut total_warns = 0usize;

    // Security & stability quick-audit counters: (count, first_sample_idx)
    let mut crash_stat: (usize, usize) = (0, 0);
    let mut auth_fail_stat: (usize, usize) = (0, 0);
    let mut priv_esc_stat: (usize, usize) = (0, 0);
    let mut net_fail_stat: (usize, usize) = (0, 0);
    let mut disk_fail_stat: (usize, usize) = (0, 0);

    // Limit heavy regex extraction to the most recent 6,000 entries to stay snappy
    let ioc_start = total.saturating_sub(6_000);

    for (pos, &entry_idx) in indices.iter().enumerate() {
        let Some(entry) = entries.get(entry_idx) else {
            continue;
        };

        *lvl_map.entry(entry.level).or_insert(0) += 1;
        let is_err = matches!(entry.level, LogLevel::Error | LogLevel::Critical | LogLevel::Fatal);
        let is_warn = entry.level == LogLevel::Warn;
        if is_err {
            total_errors += 1;
        } else if is_warn {
            total_warns += 1;
        }

        // Service statistics
        let svc_key = if entry.service.is_empty() {
            "unknown".to_string()
        } else {
            entry.service.clone()
        };
        let stat = svc_map.entry(svc_key.clone()).or_insert(ServiceStat {
            service: svc_key.clone(),
            total: 0,
            errors: 0,
            warns: 0,
        });
        stat.total += 1;
        if is_err {
            stat.errors += 1;
        } else if is_warn {
            stat.warns += 1;
        }

        // Deduplicated error/warn signatures
        if is_err || is_warn {
            let sig = normalize_signature(&entry.message);
            if !sig.is_empty() {
                let record = sig_map.entry(sig.clone()).or_insert(ErrorSignature {
                    signature: sig,
                    count: 0,
                    first_line: entry.line_number,
                    last_line: entry.line_number,
                    first_ts: entry.timestamp.clone(),
                    last_ts: entry.timestamp.clone(),
                    sample_idx: entry_idx,
                    sample_service: svc_key.clone(),
                    level: entry.level,
                });
                record.count += 1;
                record.last_line = entry.line_number;
                if !entry.timestamp.is_empty() {
                    record.last_ts = entry.timestamp.clone();
                }
                if entry.level > record.level {
                    record.level = entry.level;
                    record.sample_idx = entry_idx;
                }
            }
        }

        // Timeline bucketing
        let b_idx = (pos * bucket_count) / total;
        let b = &mut timeline[b_idx.min(bucket_count - 1)];
        b.total += 1;
        if is_err {
            b.errors += 1;
        } else if is_warn {
            b.warns += 1;
        }
        if b.label.is_empty() && !entry.timestamp.is_empty() {
            b.label = truncate_str(&entry.timestamp, 19);
        }

        // Pattern & IoC extraction
        if pos >= ioc_start {
            let text = &entry.raw;
            let mut seen_ip = HashSet::new();
            for m in ipv4_re.find_iter(text) {
                let v = m.as_str().to_string();
                if seen_ip.insert(v.clone()) {
                    *ipv4_map.entry(v).or_insert(0) += 1;
                }
            }
            for m in url_re.find_iter(text) {
                let v = m.as_str().trim_end_matches(&[')', ',', ';', '.'][..]).to_string();
                *url_map.entry(v).or_insert(0) += 1;
            }
            for caps in path_re.captures_iter(text) {
                if let Some(m) = caps.get(1) {
                    let v = m.as_str().trim_end_matches(&[')', ',', ';', ':', '.'][..]).to_string();
                    *path_map.entry(v).or_insert(0) += 1;
                }
            }
            for caps in http_re.captures_iter(text) {
                if let Some(m) = caps.get(1) {
                    *http_map.entry(format!("HTTP {}", m.as_str())).or_insert(0) += 1;
                }
            }
            let lower = text.to_lowercase();
            if lower.contains("auth") || lower.contains("login") || lower.contains("sudo") || lower.contains("ssh") || lower.contains("session") || lower.contains("password") {
                for caps in auth_user_re.captures_iter(text) {
                    if let Some(m) = caps.get(1) {
                        *auth_map.entry(m.as_str().to_string()).or_insert(0) += 1;
                    }
                }
            }
            for caps in pid_re.captures_iter(text) {
                if let Some(m) = caps.get(1) {
                    *pid_map.entry(m.as_str().to_string()).or_insert(0) += 1;
                }
            }
        }

        // Security & Stability quick-audit pattern checks
        let raw_lc = entry.raw.to_lowercase();
        if raw_lc.contains("panic") || raw_lc.contains("segfault") || raw_lc.contains("oom-kill") || raw_lc.contains("out of memory") || raw_lc.contains("core dump") || raw_lc.contains("sigsegv") || raw_lc.contains("sigabrt") {
            if crash_stat.0 == 0 { crash_stat.1 = entry_idx; }
            crash_stat.0 += 1;
        }
        if raw_lc.contains("failed password") || raw_lc.contains("authentication failure") || raw_lc.contains("invalid user") || raw_lc.contains("unauthorized") || raw_lc.contains("access denied") {
            if auth_fail_stat.0 == 0 { auth_fail_stat.1 = entry_idx; }
            auth_fail_stat.0 += 1;
        }
        if raw_lc.contains("sudo") || raw_lc.contains("polkit") || raw_lc.contains("session opened for user root") || raw_lc.contains("uid=0") {
            if priv_esc_stat.0 == 0 { priv_esc_stat.1 = entry_idx; }
            priv_esc_stat.0 += 1;
        }
        if raw_lc.contains("connection refused") || raw_lc.contains("connection timed out") || raw_lc.contains("network is unreachable") || raw_lc.contains("tls handshake") || raw_lc.contains("name resolution") {
            if net_fail_stat.0 == 0 { net_fail_stat.1 = entry_idx; }
            net_fail_stat.0 += 1;
        }
        if raw_lc.contains("i/o error") || raw_lc.contains("no space left") || raw_lc.contains("read-only file system") || raw_lc.contains("disk full") || raw_lc.contains("ext4-fs error") {
            if disk_fail_stat.0 == 0 { disk_fail_stat.1 = entry_idx; }
            disk_fail_stat.0 += 1;
        }
    }

    let level_counts: Vec<(LogLevel, usize)> = ordered_levels
        .iter()
        .map(|&l| (l, *lvl_map.get(&l).unwrap_or(&0)))
        .collect();

    let unique_services = svc_map.len();
    let mut top_services: Vec<ServiceStat> = svc_map.into_values().collect();
    top_services.sort_by(|a, b| b.errors.cmp(&a.errors).then_with(|| b.total.cmp(&a.total)));
    top_services.truncate(15);

    let mut top_error_signatures: Vec<ErrorSignature> = sig_map.into_values().collect();
    top_error_signatures.sort_by(|a, b| {
        let a_err = matches!(a.level, LogLevel::Error | LogLevel::Critical | LogLevel::Fatal);
        let b_err = matches!(b.level, LogLevel::Error | LogLevel::Critical | LogLevel::Fatal);
        b_err.cmp(&a_err).then_with(|| b.count.cmp(&a.count))
    });
    top_error_signatures.truncate(20);

    let error_ratio_pct = (total_errors as f32 / total as f32) * 100.0;
    let warn_ratio_pct = (total_warns as f32 / total as f32) * 100.0;
    let peak_bucket_count = timeline.iter().map(|b| b.total).max().unwrap_or(0);
    let peak_bucket_errors = timeline.iter().map(|b| b.errors).max().unwrap_or(0);

    let mut security_findings = Vec::new();
    if crash_stat.0 > 0 {
        security_findings.push(SecurityFinding {
            category: "💥 Crashes / Panics / OOM".into(),
            severity: "CRITICAL",
            count: crash_stat.0,
            filter_query: "panic".into(),
            sample_idx: crash_stat.1,
        });
    }
    if disk_fail_stat.0 > 0 {
        security_findings.push(SecurityFinding {
            category: "💾 Disk / Filesystem / I/O Errors".into(),
            severity: "HIGH",
            count: disk_fail_stat.0,
            filter_query: "error".into(),
            sample_idx: disk_fail_stat.1,
        });
    }
    if auth_fail_stat.0 > 0 {
        security_findings.push(SecurityFinding {
            category: "🛡️ Failed Auth / Possible Brute-Force".into(),
            severity: if auth_fail_stat.0 >= 5 { "HIGH" } else { "MEDIUM" },
            count: auth_fail_stat.0,
            filter_query: "failed".into(),
            sample_idx: auth_fail_stat.1,
        });
    }
    if net_fail_stat.0 > 0 {
        security_findings.push(SecurityFinding {
            category: "🌐 Network Timeouts / Refused Connections".into(),
            severity: "MEDIUM",
            count: net_fail_stat.0,
            filter_query: "connection".into(),
            sample_idx: net_fail_stat.1,
        });
    }
    if priv_esc_stat.0 > 0 {
        security_findings.push(SecurityFinding {
            category: "🔑 Privilege / Sudo / Root Events".into(),
            severity: "INFO",
            count: priv_esc_stat.0,
            filter_query: "sudo".into(),
            sample_idx: priv_esc_stat.1,
        });
    }

    // Compute Log Health Score (0..=100)
    let mut penalty = error_ratio_pct * 2.2 + warn_ratio_pct * 0.6;
    if crash_stat.0 > 0 { penalty += 22.0; }
    if disk_fail_stat.0 > 0 { penalty += 15.0; }
    if auth_fail_stat.0 >= 5 { penalty += 15.0; } else if auth_fail_stat.0 > 0 { penalty += 6.0; }
    if net_fail_stat.0 >= 5 { penalty += 8.0; }
    let health_score = (100.0 - penalty).clamp(0.0, 100.0).round() as u8;

    let anomaly_summary = if total_errors == 0 && total_warns == 0 {
        format!("Nominal health: 0 errors and 0 warnings across {} log entries ({} units).", total, unique_services)
    } else if error_ratio_pct >= 10.0 {
        format!(
            "High incident rate: {:.1}% errors ({} errors, {} warnings) across {} units. Peak burst: {} errors/bucket.",
            error_ratio_pct, total_errors, total_warns, unique_services, peak_bucket_errors
        )
    } else if total_errors > 0 {
        format!(
            "Moderate anomalies: {} errors ({:.2}%) and {} warnings across {} units. Review top recurring signatures below.",
            total_errors, error_ratio_pct, total_warns, unique_services
        )
    } else {
        format!(
            "Warnings observed: 0 errors and {} warnings across {} units. No critical failures detected.",
            total_warns, unique_services
        )
    };

    LogAnalysisReport {
        total_analyzed: total,
        unique_services,
        level_counts,
        total_errors,
        total_warns,
        error_ratio_pct,
        health_score,
        security_findings,
        top_services,
        top_error_signatures,
        timeline,
        ipv4s: top_extracted(ipv4_map, 24),
        urls: top_extracted(url_map, 20),
        file_paths: top_extracted(path_map, 24),
        http_statuses: top_extracted(http_map, 16),
        auth_events: top_extracted(auth_map, 20),
        pids: top_extracted(pid_map, 24),
        peak_bucket_count,
        peak_bucket_errors,
        anomaly_summary,
    }
}

pub fn generate_markdown_report(
    source_name: &str,
    report: &LogAnalysisReport,
    entries: &[LogEntry],
    bookmarked_indices: &HashSet<usize>,
    bookmark_notes: &HashMap<usize, String>,
) -> String {
    let mut out = String::new();
    out.push_str("# 🌸 NekoLog Analysis Report\n\n");
    out.push_str(&format!("- **Source:** {}\n", source_name));
    out.push_str(&format!("- **Entries Analyzed:** {}\n", report.total_analyzed));
    out.push_str(&format!("- **Log Health Score:** {}/100\n", report.health_score));
    out.push_str(&format!("- **Errors / Critical / Fatal:** {} ({:.2}%)\n", report.total_errors, report.error_ratio_pct));
    out.push_str(&format!("- **Warnings:** {}\n", report.total_warns));
    out.push_str(&format!("- **Unique Units / Services:** {}\n\n", report.unique_services));
    out.push_str(&format!("> {}\n\n", report.anomaly_summary));

    if !report.security_findings.is_empty() {
        out.push_str("## Security & Stability Findings\n\n| Severity | Category | Hits |\n|---|---|---:|\n");
        for f in &report.security_findings {
            out.push_str(&format!("| **{}** | {} | {} |\n", f.severity, f.category, f.count));
        }
        out.push('\n');
    }

    out.push_str("## Severity Breakdown\n\n| Level | Count |\n|---|---:|\n");
    for (lvl, cnt) in &report.level_counts {
        if *cnt > 0 {
            out.push_str(&format!("| {} | {} |\n", lvl.label(), cnt));
        }
    }

    if !report.top_services.is_empty() {
        out.push_str("\n## Top Units / Services\n\n| Unit | Total | Errors | Warnings |\n|---|---:|---:|---:|\n");
        for s in &report.top_services {
            out.push_str(&format!("| `{}` | {} | {} | {} |\n", s.service, s.total, s.errors, s.warns));
        }
    }

    if !report.top_error_signatures.is_empty() {
        out.push_str("\n## Top Recurring Error & Warning Signatures\n\n");
        for (i, sig) in report.top_error_signatures.iter().enumerate() {
            out.push_str(&format!(
                "{}. **[{} x{}]** `{}` — `{}` (lines #{}–#{})\n",
                i + 1,
                sig.level.label(),
                sig.count,
                sig.sample_service,
                sig.signature,
                sig.first_line,
                sig.last_line
            ));
        }
    }

    if !report.ipv4s.is_empty() || !report.http_statuses.is_empty() {
        out.push_str("\n## Extracted Indicators (IoCs)\n\n");
        if !report.ipv4s.is_empty() {
            out.push_str("### IPv4 Addresses\n");
            for item in &report.ipv4s {
                out.push_str(&format!("- `{}` ({}x)\n", item.value, item.count));
            }
        }
        if !report.http_statuses.is_empty() {
            out.push_str("\n### HTTP Status Codes\n");
            for item in &report.http_statuses {
                out.push_str(&format!("- `{}` ({}x)\n", item.value, item.count));
            }
        }
    }

    if !bookmarked_indices.is_empty() {
        let mut sorted: Vec<usize> = bookmarked_indices.iter().copied().collect();
        sorted.sort_unstable();
        out.push_str("\n## Pinned Bookmarks & Analyst Notes\n\n");
        for idx in sorted {
            if let Some(entry) = entries.get(idx) {
                out.push_str(&format!("- **Line #{}** [{}] `{}` — `{}`\n", entry.line_number, entry.level.label(), entry.service, entry.raw));
                if let Some(note) = bookmark_notes.get(&idx) {
                    if !note.trim().is_empty() {
                        out.push_str(&format!("  - *Note:* {}\n", note.trim()));
                    }
                }
            }
        }
    }

    out
}

fn glass_card(p: &AnimePalette, stroke_color: Color32) -> egui::Frame {
    egui::Frame::none()
        .fill(Color32::from_rgba_unmultiplied(p.bg_card.r(), p.bg_card.g(), p.bg_card.b(), 220))
        .rounding(Rounding::same(10.0))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(stroke_color.r(), stroke_color.g(), stroke_color.b(), 110)))
        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
}

pub fn render_analytics_view(
    ui: &mut Ui,
    report: &LogAnalysisReport,
    p: &AnimePalette,
    s: f32,
) -> Option<AnalystAction> {
    let mut action = None;

    ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
        // Header banner
        glass_card(p, p.accent_pink).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("📊 LOG ANALYTICS DASHBOARD")
                        .font(FontId::proportional(15.0 * s))
                        .color(p.accent_pink)
                        .strong(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(RichText::new("📝 Export Analysis Report (.md)").font(FontId::proportional(11.5 * s))).clicked() {
                        action = Some(AnalystAction::ExportMarkdownReport);
                    }
                    if ui.button(RichText::new("📋 Copy Summary").font(FontId::proportional(11.5 * s))).clicked() {
                        let summary = format!(
                            "NekoLog Summary | Health: {}/100 | Analyzed: {} | Errors: {} ({:.1}%) | Warnings: {} | Units: {} | Findings: {} | {}",
                            report.health_score,
                            report.total_analyzed,
                            report.total_errors,
                            report.error_ratio_pct,
                            report.total_warns,
                            report.unique_services,
                            report.security_findings.len(),
                            report.anomaly_summary,
                        );
                        action = Some(AnalystAction::CopyText(summary, "Copied incident summary to clipboard!".into()));
                    }
                });
            });
            ui.add_space(4.0);
            let banner_col = if report.error_ratio_pct >= 10.0 {
                p.accent_red
            } else if report.total_errors > 0 || report.total_warns > 0 {
                p.accent_yellow
            } else {
                p.accent_green
            };
            ui.label(RichText::new(&report.anomaly_summary).font(FontId::proportional(12.0 * s)).color(banner_col));
        });

        ui.add_space(8.0);

        // KPI Summary Row
        let health_col = if report.health_score >= 85 {
            p.accent_green
        } else if report.health_score >= 60 {
            p.accent_yellow
        } else {
            p.accent_red
        };
        ui.horizontal_wrapped(|ui| {
            let cards = [
                ("HEALTH SCORE", format!("{}/100", report.health_score), health_col),
                ("ANALYZED", format!("{}", report.total_analyzed), p.text_primary),
                ("ERRORS", format!("{} ({:.1}%)", report.total_errors, report.error_ratio_pct), if report.total_errors > 0 { p.accent_red } else { p.accent_green }),
                ("WARNINGS", format!("{}", report.total_warns), if report.total_warns > 0 { p.accent_yellow } else { p.text_muted }),
                ("UNIQUE UNITS", format!("{}", report.unique_services), p.accent_cyan),
                ("FINDINGS", format!("{}", report.security_findings.len()), if report.security_findings.is_empty() { p.accent_green } else { p.accent_pink }),
                ("PEAK BURST", format!("{} / bin", report.peak_bucket_count), p.accent_purple),
            ];
            for (title, val, col) in cards {
                glass_card(p, col).show(ui, |ui| {
                    ui.set_min_width(110.0);
                    ui.label(RichText::new(title).font(FontId::proportional(10.0 * s)).color(p.text_muted).strong());
                    ui.label(RichText::new(val).font(FontId::monospace(14.0 * s)).color(col).strong());
                });
            }
        });

        // Security & Stability Quick-Audit Card
        if !report.security_findings.is_empty() {
            ui.add_space(10.0);
            glass_card(p, p.accent_pink).show(ui, |ui| {
                ui.label(
                    RichText::new("🧪 SECURITY & STABILITY QUICK-AUDIT")
                        .font(FontId::proportional(12.5 * s))
                        .color(p.accent_pink)
                        .strong(),
                );
                ui.add_space(4.0);
                for finding in &report.security_findings {
                    let fcol = match finding.severity {
                        "CRITICAL" => p.accent_red,
                        "HIGH" => Color32::from_rgb(255, 130, 80),
                        "MEDIUM" => p.accent_yellow,
                        _ => p.accent_cyan,
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("[{}]", finding.severity)).font(FontId::monospace(10.5 * s)).color(fcol).strong());
                        ui.label(RichText::new(&finding.category).font(FontId::proportional(11.5 * s)).color(p.text_primary));
                        ui.label(RichText::new(format!("({} hits)", finding.count)).font(FontId::monospace(10.5 * s)).color(fcol));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Jump").clicked() {
                                action = Some(AnalystAction::JumpToEntry(finding.sample_idx));
                            }
                            if ui.small_button("Filter").clicked() {
                                action = Some(AnalystAction::FilterByQuery(finding.filter_query.clone()));
                            }
                        });
                    });
                }
            });
        }

        ui.add_space(10.0);

        // Timeline Histogram
        glass_card(p, p.accent_cyan).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("📈 LOG VOLUME & ERROR TIMELINE").font(FontId::proportional(12.5 * s)).color(p.accent_cyan).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new("■ Total  ■ Warn  ■ Error").font(FontId::proportional(10.5 * s)).color(p.text_muted));
                });
            });
            ui.add_space(6.0);

            let chart_h = 115.0 * s;
            let chart_w = ui.available_width().max(220.0);
            let (rect, _resp) = ui.allocate_exact_size(vec2(chart_w, chart_h), egui::Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, Rounding::same(6.0), Color32::from_rgba_unmultiplied(p.bg_dark.r(), p.bg_dark.g(), p.bg_dark.b(), 200));

            // Horizontal guide lines
            for i in 1..=3 {
                let gy = rect.top() + (rect.height() * i as f32 / 4.0);
                painter.line_segment(
                    [Pos2::new(rect.left() + 4.0, gy), Pos2::new(rect.right() - 4.0, gy)],
                    Stroke::new(0.5_f32, Color32::from_rgba_unmultiplied(p.text_muted.r(), p.text_muted.g(), p.text_muted.b(), 50)),
                );
            }

            let max_v = report.peak_bucket_count.max(1) as f32;
            let n = report.timeline.len().max(1);
            let gap = 2.0_f32;
            let bar_w = ((rect.width() - 12.0 - gap * (n as f32)) / n as f32).max(2.0);
            for (i, b) in report.timeline.iter().enumerate() {
                let x = rect.left() + 6.0 + i as f32 * (bar_w + gap);
                let total_h = (b.total as f32 / max_v) * (rect.height() - 12.0);
                let total_rect = Rect::from_min_max(
                    Pos2::new(x, rect.bottom() - 6.0 - total_h),
                    Pos2::new(x + bar_w, rect.bottom() - 6.0),
                );
                painter.rect_filled(
                    total_rect,
                    Rounding::same(2.0),
                    Color32::from_rgba_unmultiplied(p.accent_cyan.r(), p.accent_cyan.g(), p.accent_cyan.b(), 120),
                );

                let warn_h = (b.warns as f32 / max_v) * (rect.height() - 12.0);
                if warn_h > 0.5 {
                    let wr = Rect::from_min_max(
                        Pos2::new(x, rect.bottom() - 6.0 - warn_h),
                        Pos2::new(x + bar_w, rect.bottom() - 6.0),
                    );
                    painter.rect_filled(wr, Rounding::same(2.0), p.accent_yellow);
                }

                let err_h = (b.errors as f32 / max_v) * (rect.height() - 12.0);
                if err_h > 0.5 {
                    let er = Rect::from_min_max(
                        Pos2::new(x, rect.bottom() - 6.0 - err_h),
                        Pos2::new(x + bar_w, rect.bottom() - 6.0),
                    );
                    painter.rect_filled(er, Rounding::same(2.0), p.accent_red);
                }
            }
        });

        ui.add_space(10.0);

        // Two-column layout: Severity Breakdown & Top Noisy Units
        ui.columns(2, |cols| {
            // Left: Severity Breakdown
            glass_card(p, p.accent_purple).show(&mut cols[0], |ui| {
                ui.label(RichText::new("🎀 SEVERITY DISTRIBUTION").font(FontId::proportional(12.5 * s)).color(p.accent_purple).strong());
                ui.add_space(6.0);
                let total_f = report.total_analyzed.max(1) as f32;
                for (lvl, cnt) in &report.level_counts {
                    if *cnt == 0 {
                        continue;
                    }
                    let frac = (*cnt as f32 / total_f).clamp(0.0, 1.0);
                    let col = lvl.color(p);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(lvl.anime_badge()).font(FontId::proportional(11.0 * s)).color(col).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(format!("{} ({:.1}%)", cnt, frac * 100.0)).font(FontId::monospace(11.0 * s)).color(p.text_primary));
                        });
                    });
                    ui.add(egui::ProgressBar::new(frac).fill(col).desired_height(7.0));
                    ui.add_space(3.0);
                }
            });

            // Right: Top Noisy Units
            glass_card(p, p.accent_yellow).show(&mut cols[1], |ui| {
                ui.label(RichText::new("🍙 TOP UNITS / SERVICES (click to filter)").font(FontId::proportional(12.5 * s)).color(p.accent_yellow).strong());
                ui.add_space(6.0);
                let max_svc = report.top_services.iter().map(|s| s.total).max().unwrap_or(1) as f32;
                for stat in report.top_services.iter().take(10) {
                    let frac = (stat.total as f32 / max_svc).clamp(0.0, 1.0);
                    let bar_col = if stat.errors > 0 { p.accent_red } else if stat.warns > 0 { p.accent_yellow } else { p.accent_green };
                    ui.horizontal(|ui| {
                        if ui.link(RichText::new(truncate_str(&stat.service, 24)).font(FontId::monospace(11.0 * s)).color(p.accent_cyan)).clicked() {
                            action = Some(AnalystAction::FilterByService(stat.service.clone()));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let tag = if stat.errors > 0 {
                                format!("{} err / {}", stat.errors, stat.total)
                            } else if stat.warns > 0 {
                                format!("{} warn / {}", stat.warns, stat.total)
                            } else {
                                format!("{}", stat.total)
                            };
                            ui.label(RichText::new(tag).font(FontId::monospace(10.5 * s)).color(bar_col));
                        });
                    });
                    ui.add(egui::ProgressBar::new(frac).fill(bar_col).desired_height(5.0));
                    ui.add_space(2.0);
                }
            });
        });

        ui.add_space(10.0);

        // Top Deduplicated Error & Warning Signatures
        glass_card(p, p.accent_red).show(ui, |ui| {
            ui.label(RichText::new("🔥 TOP RECURRING ERROR & WARNING SIGNATURES").font(FontId::proportional(12.5 * s)).color(p.accent_red).strong());
            ui.add_space(6.0);

            if report.top_error_signatures.is_empty() {
                ui.colored_label(p.accent_green, "🌸 No recurring errors or warnings detected in the current view!");
            } else {
                for sig in &report.top_error_signatures {
                    let col = sig.level.color(p);
                    egui::Frame::none()
                        .fill(Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 22))
                        .rounding(Rounding::same(6.0))
                        .stroke(Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 95)))
                        .inner_margin(egui::Margin::symmetric(8.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(format!("{}x", sig.count)).font(FontId::monospace(11.5 * s)).color(col).strong());
                                ui.label(RichText::new(sig.level.anime_badge()).font(FontId::proportional(10.5 * s)).color(col));
                                ui.label(RichText::new(&sig.sample_service).font(FontId::monospace(11.0 * s)).color(p.accent_yellow));
                                ui.label(RichText::new(format!("#{}–#{}", sig.first_line, sig.last_line)).font(FontId::monospace(10.0 * s)).color(p.text_muted));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("Jump").clicked() {
                                        action = Some(AnalystAction::JumpToEntry(sig.sample_idx));
                                    }
                                    if ui.small_button("Filter Unit").clicked() {
                                        action = Some(AnalystAction::FilterByService(sig.sample_service.clone()));
                                    }
                                });
                            });
                            ui.label(RichText::new(&sig.signature).font(FontId::monospace(11.0 * s)).color(p.text_primary));
                        });
                    ui.add_space(4.0);
                }
            }
        });
    });

    action
}

pub fn render_patterns_view(
    ui: &mut Ui,
    report: &LogAnalysisReport,
    p: &AnimePalette,
    s: f32,
) -> Option<AnalystAction> {
    let mut action = None;

    ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
        glass_card(p, p.accent_pink).show(ui, |ui| {
            ui.label(RichText::new("🔍 PATTERN & IoC EXTRACTOR").font(FontId::proportional(15.0 * s)).color(p.accent_pink).strong());
            ui.label(
                RichText::new("Click any extracted indicator to filter the Live Stream immediately, or copy it to your clipboard.")
                    .font(FontId::proportional(11.5 * s))
                    .color(p.text_muted),
            );
        });

        ui.add_space(8.0);

        let render_bucket = |ui: &mut Ui, title: &str, color: Color32, items: &[ExtractedItem], action: &mut Option<AnalystAction>| {
            glass_card(p, color).show(ui, |ui| {
                ui.label(RichText::new(format!("{} ({})", title, items.len())).font(FontId::proportional(12.5 * s)).color(color).strong());
                ui.add_space(4.0);
                if items.is_empty() {
                    ui.colored_label(p.text_muted, "None detected in current view.");
                } else {
                    for item in items {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{:>4}x", item.count)).font(FontId::monospace(10.5 * s)).color(color));
                            if ui.link(RichText::new(truncate_str(&item.value, 48)).font(FontId::monospace(11.0 * s)).color(p.text_primary)).clicked() {
                                let query = item.value.strip_prefix("HTTP ").unwrap_or(&item.value).to_string();
                                *action = Some(AnalystAction::FilterByQuery(query));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("📋").on_hover_text("Copy").clicked() {
                                    *action = Some(AnalystAction::CopyText(item.value.clone(), format!("Copied `{}`", item.value)));
                                }
                            });
                        });
                    }
                }
            });
            ui.add_space(8.0);
        };

        ui.columns(2, |cols| {
            render_bucket(&mut cols[0], "🌐 IPv4 Addresses", p.accent_cyan, &report.ipv4s, &mut action);
            render_bucket(&mut cols[0], "🚦 HTTP Status Codes", p.accent_yellow, &report.http_statuses, &mut action);
            render_bucket(&mut cols[0], "🔗 URLs & Endpoints", p.accent_pink, &report.urls, &mut action);

            render_bucket(&mut cols[1], "📁 File Paths", p.accent_green, &report.file_paths, &mut action);
            render_bucket(&mut cols[1], "👤 Auth / User Mentions", p.accent_purple, &report.auth_events, &mut action);
            render_bucket(&mut cols[1], "🔢 Process IDs (PID)", p.accent_red, &report.pids, &mut action);
        });
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log_entry::parse_log_line;

    #[test]
    fn test_normalize_signature_groups_dynamic_tokens() {
        let a = normalize_signature("Connection failed to 192.168.1.10:8080 pid=1234 addr 0xdeadbeef");
        let b = normalize_signature("Connection failed to 10.0.0.5:443 pid=9876 addr 0xcafebabe");
        assert_eq!(a, b);
        assert!(a.contains("<IP>"));
        assert!(a.contains("<HEX>"));
    }

    #[test]
    fn test_analyze_entries_counts_and_extracts_iocs() {
        let entries = vec![
            parse_log_line(1, "2026-12-21T10:00:00Z web[42]: ERROR Failed request from 192.168.1.50 to https://example.com/api status=500 path=/etc/nginx/nginx.conf"),
            parse_log_line(2, "2026-12-21T10:00:01Z web[42]: ERROR Failed request from 192.168.1.51 to https://example.com/api status=500 path=/etc/nginx/nginx.conf"),
            parse_log_line(3, "2026-12-21T10:00:02Z sshd[99]: Failed password for admin from 10.0.0.7 port 22"),
        ];
        let idx = vec![0, 1, 2];
        let report = analyze_entries(&entries, &idx);

        assert_eq!(report.total_analyzed, 3);
        assert_eq!(report.total_errors, 3);
        assert_eq!(report.unique_services, 2);
        assert!(!report.ipv4s.is_empty());
        assert!(report.http_statuses.iter().any(|i| i.value == "HTTP 500" && i.count == 2));
        assert!(report.file_paths.iter().any(|i| i.value == "/etc/nginx/nginx.conf"));
        assert!(report.auth_events.iter().any(|i| i.value == "admin"));
        assert_eq!(report.top_error_signatures[0].count, 2);
    }

    #[test]
    fn test_analyze_empty_entries() {
        let report = analyze_entries(&[], &[]);
        assert_eq!(report.total_analyzed, 0);
        assert_eq!(report.total_errors, 0);
        assert!(report.top_services.is_empty());
    }

    #[test]
    fn test_security_findings_and_health_score() {
        let entries = vec![
            parse_log_line(1, "2026-12-30T10:00:00Z kernel: kernel panic - not syncing: fatal"),
            parse_log_line(2, "2026-12-30T10:00:01Z sshd[101]: Failed password for root from 10.0.0.5"),
            parse_log_line(3, "2026-12-30T10:00:02Z app[202]: connection refused to 127.0.0.1:5432"),
            parse_log_line(4, "2026-12-30T10:00:03Z systemd[1]: Started healthy.service"),
        ];
        let idx = vec![0, 1, 2, 3];
        let report = analyze_entries(&entries, &idx);

        assert!(report.health_score < 60, "expected low health score, got {}", report.health_score);
        assert!(report.security_findings.iter().any(|f| f.severity == "CRITICAL"));
        assert!(report.security_findings.iter().any(|f| f.category.contains("Failed Auth")));
        assert!(report.security_findings.iter().any(|f| f.category.contains("Network")));
    }
}
