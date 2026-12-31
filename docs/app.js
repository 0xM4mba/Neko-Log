// Theme switcher
const themeSelect = document.getElementById("theme-switcher");
const savedTheme = localStorage.getItem("nekolog-site-theme");
if (savedTheme) {
  document.body.dataset.theme = savedTheme;
  themeSelect.value = savedTheme;
}
themeSelect.addEventListener("change", (e) => {
  document.body.dataset.theme = e.target.value;
  localStorage.setItem("nekolog-site-theme", e.target.value);
});

// Sakura petal animation
const canvas = document.getElementById("sakura-canvas");
const ctx = canvas.getContext("2d");
let w = (canvas.width = window.innerWidth);
let h = (canvas.height = window.innerHeight);
window.addEventListener("resize", () => {
  w = canvas.width = window.innerWidth;
  h = canvas.height = window.innerHeight;
});

const petals = Array.from({ length: 28 }, () => ({
  x: Math.random() * w,
  y: Math.random() * h,
  r: 3 + Math.random() * 4.5,
  vx: -0.3 + Math.random() * 0.6,
  vy: 0.4 + Math.random() * 0.9,
  rot: Math.random() * Math.PI * 2,
  vr: -0.02 + Math.random() * 0.04,
  alpha: 0.25 + Math.random() * 0.45,
}));

function drawPetals() {
  ctx.clearRect(0, 0, w, h);
  for (const p of petals) {
    p.x += p.vx + Math.sin(p.rot) * 0.3;
    p.y += p.vy;
    p.rot += p.vr;
    if (p.y > h + 20) {
      p.y = -20;
      p.x = Math.random() * w;
    }
    if (p.x > w + 20) p.x = -20;
    if (p.x < -20) p.x = w + 20;

    ctx.save();
    ctx.translate(p.x, p.y);
    ctx.rotate(p.rot);
    ctx.fillStyle = `rgba(255, 145, 200, ${p.alpha})`;
    ctx.beginPath();
    ctx.ellipse(0, 0, p.r * 1.4, p.r * 0.8, 0, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
  }
  requestAnimationFrame(drawPetals);
}
drawPetals();

// Fetch latest release metadata from GitHub API
const installCmd = document.getElementById("install-cmd");
const downloadBtn = document.getElementById("download-btn");
const releaseBadge = document.getElementById("release-badge");
const releaseMeta = document.getElementById("release-meta");

fetch("https://api.github.com/repos/0xM4mba/Neko-Log/releases/latest")
  .then((r) => (r.ok ? r.json() : null))
  .then((data) => {
    if (!data || !data.tag_name) return;
    const tag = data.tag_name;
    releaseBadge.textContent = `✨ ${tag} • Latest Release`;
    const asset = (data.assets || []).find((a) => a.name.includes(tag) && a.name.endsWith(".AppImage"))
      || (data.assets || []).find((a) => a.name.endsWith(".AppImage"));
    if (asset) {
      downloadBtn.href = asset.browser_download_url;
      downloadBtn.textContent = `⬇️ Download ${asset.name}`;
      installCmd.textContent = `chmod +x ${asset.name} && ./${asset.name}`;
      const mb = (asset.size / (1024 * 1024)).toFixed(1);
      releaseMeta.textContent = `Latest: ${tag} (${mb} MB AppImage) • Works on Ubuntu, Debian, Fedora, Arch, openSUSE & Mint`;
    }
  })
  .catch(() => {});

// Copy install command
document.getElementById("copy-install-btn").addEventListener("click", (e) => {
  navigator.clipboard.writeText(installCmd.textContent).then(() => {
    e.target.textContent = "Copied!";
    setTimeout(() => (e.target.textContent = "Copy"), 1500);
  });
});

// Interactive Browser Log Analyzer Sandbox
const DEMO_LOGS = `2027-01-01T00:10:01Z systemd[1]: Started nginx.service - High Performance Web Server.
2027-01-01T00:10:05Z sshd[412]: Failed password for invalid user admin from 192.168.1.44 port 51234 ssh2
2027-01-01T00:10:06Z sshd[412]: Failed password for invalid user root from 192.168.1.44 port 51235 ssh2
2027-01-01T00:10:12Z web[882]: WARN Upstream latency spike (820ms) on https://api.neko.local/v1/logs status=503
2027-01-01T00:10:15Z web[882]: ERROR Connection refused to 10.0.0.12:5432 while querying /var/lib/postgresql/data
2027-01-01T00:10:18Z kernel: [ 142.33] Out of memory: Killed process 9012 (worker) total-vm:4194304kB
2027-01-01T00:10:20Z systemd[1]: Started nekolog-daemon.service - All systems recovering nya~
2027-01-01T00:10:24Z app[105]: INFO Healthcheck passed status=200 from 10.0.0.1`;

const sbInput = document.getElementById("sb-input");
const sbSearch = document.getElementById("sb-search");
const sbExclude = document.getElementById("sb-exclude");
const sbRegex = document.getElementById("sb-regex");
const sbCase = document.getElementById("sb-case");
const sbList = document.getElementById("sb-log-list");
const iocRow = document.getElementById("ioc-row");

function classifyLevel(line) {
  const l = line.toLowerCase();
  if (l.includes("fatal") || l.includes("panic") || l.includes("out of memory") || l.includes("error") || l.includes("failed password") || l.includes("connection refused")) {
    return "error";
  }
  if (l.includes("warn") || l.includes("timeout") || l.includes("spike")) return "warn";
  if (l.includes("started") || l.includes("ready") || l.includes("passed")) return "notice";
  return "info";
}

function escapeHtml(s) {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

function analyzeSandbox() {
  const rawLines = sbInput.value.split(/\r?\n/).filter((l) => l.trim().length > 0);
  const query = sbSearch.value;
  const excludeTerms = sbExclude.value.split(",").map((t) => t.trim().toLowerCase()).filter(Boolean);
  const useRe = sbRegex.checked;
  const caseSens = sbCase.checked;

  let re = null;
  let invalidRegex = false;
  if (useRe && query) {
    try {
      re = new RegExp(query, caseSens ? "" : "i");
    } catch {
      invalidRegex = true;
    }
  }

  let errs = 0;
  let warns = 0;
  let crashHits = 0;
  let authHits = 0;
  const ips = new Map();
  const filtered = [];

  rawLines.forEach((line, i) => {
    const lvl = classifyLevel(line);
    const lc = line.toLowerCase();
    if (lvl === "error") errs++;
    if (lvl === "warn") warns++;
    if (lc.includes("panic") || lc.includes("out of memory") || lc.includes("segfault")) crashHits++;
    if (lc.includes("failed password") || lc.includes("authentication failure")) authHits++;

    for (const m of line.matchAll(/\b(?:\d{1,3}\.){3}\d{1,3}\b/g)) {
      ips.set(m[0], (ips.get(m[0]) || 0) + 1);
    }

    if (excludeTerms.some((t) => lc.includes(t))) return;
    if (query && !invalidRegex) {
      if (re) {
        if (!re.test(line)) return;
      } else {
        const hay = caseSens ? line : lc;
        const needle = caseSens ? query : query.toLowerCase();
        if (!hay.includes(needle)) return;
      }
    }
    filtered.push({ num: i + 1, lvl, line });
  });

  const total = rawLines.length;
  const errRatio = total ? (errs / total) * 100 : 0;
  const warnRatio = total ? (warns / total) * 100 : 0;
  let penalty = errRatio * 2.2 + warnRatio * 0.6;
  if (crashHits > 0) penalty += 22;
  if (authHits > 0) penalty += authHits >= 5 ? 15 : 6;
  const score = total ? Math.max(0, Math.min(100, Math.round(100 - penalty))) : 100;

  const healthEl = document.getElementById("kpi-health");
  healthEl.textContent = `${score}/100`;
  healthEl.style.color = score >= 85 ? "var(--accent-green)" : score >= 60 ? "var(--accent-yellow)" : "var(--accent-red)";
  document.getElementById("kpi-total").textContent = String(total);
  document.getElementById("kpi-showing").textContent = invalidRegex ? "Invalid Regex" : String(filtered.length);
  document.getElementById("kpi-errors").textContent = String(errs);
  document.getElementById("kpi-warns").textContent = String(warns);

  iocRow.innerHTML = "";
  if (ips.size > 0) {
    const label = document.createElement("span");
    label.style.fontSize = "0.78rem";
    label.style.color = "var(--text-muted)";
    label.textContent = "🌐 Extracted IPv4s:";
    iocRow.appendChild(label);
    for (const [ip, count] of [...ips.entries()].sort((a, b) => b[1] - a[1]).slice(0, 10)) {
      const chip = document.createElement("button");
      chip.className = "ioc-chip";
      chip.textContent = `${ip} (${count}x)`;
      chip.title = "Click to filter by IP";
      chip.onclick = () => {
        sbSearch.value = ip;
        sbRegex.checked = false;
        analyzeSandbox();
      };
      iocRow.appendChild(chip);
    }
  }

  sbList.innerHTML = filtered
    .slice(0, 200)
    .map(
      (item) => `<div class="log-row lvl-${item.lvl}">
        <span style="color:var(--text-muted)">#${item.num}</span>
        <span class="lvl-badge">${item.lvl.toUpperCase()}</span>
        <span>${escapeHtml(item.line)}</span>
      </div>`
    )
    .join("");
}

[sbInput, sbSearch, sbExclude, sbRegex, sbCase].forEach((el) => {
  el.addEventListener("input", analyzeSandbox);
  el.addEventListener("change", analyzeSandbox);
});

document.getElementById("sb-demo-btn").addEventListener("click", () => {
  sbInput.value = DEMO_LOGS;
  sbSearch.value = "";
  sbExclude.value = "";
  analyzeSandbox();
});

document.getElementById("sb-clear-btn").addEventListener("click", () => {
  sbInput.value = "";
  sbSearch.value = "";
  sbExclude.value = "";
  analyzeSandbox();
});

// Drag & drop .log/.txt files into sandbox
sbInput.addEventListener("dragover", (e) => {
  e.preventDefault();
  sbInput.classList.add("dragover");
});
sbInput.addEventListener("dragleave", () => sbInput.classList.remove("dragover"));
sbInput.addEventListener("drop", (e) => {
  e.preventDefault();
  sbInput.classList.remove("dragover");
  const file = e.dataTransfer.files[0];
  if (file) {
    const reader = new FileReader();
    reader.onload = () => {
      sbInput.value = String(reader.result || "");
      analyzeSandbox();
    };
    reader.readAsText(file);
  }
});

// Seed demo logs on initial load so visitors immediately see it working
sbInput.value = DEMO_LOGS;
analyzeSandbox();
