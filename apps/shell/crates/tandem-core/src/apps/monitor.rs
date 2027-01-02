//! Backend domain service for TandemOS `monitor` built-in application.
//!
//! Pure safe Rust (`#![forbid(unsafe_code)]`) `/proc` telemetry readers,
//! delta calculators, TandemOS service classifier, safe signal delivery,
//! and lightweight preferences persistence.

use crate::files::home_dir;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

/// Number of historical CPU/memory usage samples retained in the ring buffer.
pub const HISTORY_CAPACITY: usize = 24;

/// Keywords identifying TandemOS desktop, indexing, sandbox, and local AI services.
const TANDEM_PROCESS_KEYWORDS: &[&str] = &[
    "tandem-",
    "indexd",
    "wish-gateway",
    "semantic-worker",
    "bwrap",
    "cosmic-comp",
    "qwen",
    "llama",
    "onnx",
];

/// Aggregate tick counts for a CPU or logical core parsed from `/proc/stat`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuCoreTicks {
    pub total: u64,
    pub idle: u64,
}

/// Snapshot of total and per-core CPU ticks from `/proc/stat`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CpuSample {
    pub total: CpuCoreTicks,
    pub cores: Vec<CpuCoreTicks>,
}

/// Memory and swap statistics parsed from `/proc/meminfo` (all values in bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryStats {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
    pub buffers_bytes: u64,
    pub cached_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
}

impl MemoryStats {
    /// Used physical memory ratio in `0.0..=1.0`.
    pub fn usage_ratio(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        (self.used_bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0) as f32
    }

    /// Used physical memory percentage in `0.0..=100.0`.
    pub fn usage_percent(&self) -> f32 {
        self.usage_ratio() * 100.0
    }

    /// Used swap ratio in `0.0..=1.0`.
    pub fn swap_ratio(&self) -> f32 {
        if self.swap_total_bytes == 0 {
            return 0.0;
        }
        (self.swap_used_bytes as f64 / self.swap_total_bytes as f64).clamp(0.0, 1.0) as f32
    }

    /// Used swap percentage in `0.0..=100.0`.
    pub fn swap_percent(&self) -> f32 {
        self.swap_ratio() * 100.0
    }

    /// Combined page cache (including reclaimable slab) and buffers in bytes.
    pub fn cached_and_buffers_bytes(&self) -> u64 {
        self.cached_bytes.saturating_add(self.buffers_bytes)
    }
}

/// Raw cumulative byte counters for a network interface from `/proc/net/dev`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetInterfaceSample {
    pub name: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

/// Computed RX/TX throughput rates and cumulative totals for a network interface.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NetInterfaceRate {
    pub name: String,
    pub rx_bytes_total: u64,
    pub tx_bytes_total: u64,
    pub rx_bytes_per_sec: f64,
    pub tx_bytes_per_sec: f64,
    pub is_loopback: bool,
}

/// System load averages and runnable task counters from `/proc/loadavg`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoadAvg {
    pub one: f32,
    pub five: f32,
    pub fifteen: f32,
    pub running_tasks: u32,
    pub total_tasks: u32,
}

/// Parsed fields from `/proc/[pid]/stat`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcStatEntry {
    pub pid: u32,
    pub ppid: u32,
    pub comm: String,
    pub state: char,
    pub cpu_ticks: u64,
}

/// Parsed fields from `/proc/[pid]/status`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcStatusEntry {
    pub name: Option<String>,
    pub state: Option<char>,
    pub rss_bytes: u64,
    pub threads: u32,
    pub uid: u32,
}

/// Information about a single Linux process read from `/proc/[pid]`.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub cmdline: String,
    pub state: char,
    pub threads: u32,
    pub uid: u32,
    pub rss_bytes: u64,
    pub cpu_ticks: u64,
    pub cpu_percent: f32,
    pub is_tandem_service: bool,
    pub is_kernel_thread: bool,
}

impl ProcessInfo {
    /// Idiomatic Chinese label for Linux process state codes.
    pub fn state_label(&self) -> &'static str {
        match self.state {
            'R' => "运行中",
            'S' => "休眠",
            'D' => "磁盘等待",
            'I' => "内核空闲",
            'Z' => "僵尸",
            'T' | 't' => "已暂停",
            _ => "其他",
        }
    }

    /// Categorize a TandemOS service process into a human-readable Chinese subsystem label.
    pub fn tandem_category(&self) -> &'static str {
        tandem_service_category(&self.name, &self.cmdline)
    }
}

/// Process table sort order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessSort {
    #[default]
    Memory,
    Cpu,
    Pid,
    Name,
}

impl ProcessSort {
    pub const ALL: &'static [ProcessSort] = &[Self::Memory, Self::Cpu, Self::Pid, Self::Name];

    pub fn label(self) -> &'static str {
        match self {
            Self::Memory => "按内存",
            Self::Cpu => "按 CPU",
            Self::Pid => "按 PID",
            Self::Name => "按名称",
        }
    }
}

/// Lightweight persisted preferences for System Monitor.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorPrefs {
    #[serde(default)]
    pub sort: ProcessSort,
    #[serde(default)]
    pub show_kernel_threads: bool,
}

impl MonitorPrefs {
    /// Default config file location (`$XDG_CONFIG_HOME/tandem/monitor.json`).
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".config"));
        base.join("tandem").join("monitor.json")
    }

    /// Load preferences from disk, falling back cleanly to defaults if missing or invalid.
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    /// Persist preferences as pretty JSON, creating parent directories if necessary.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
        }
        let body = serde_json::to_string_pretty(self).map_err(|e| format!("序列化配置失败: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, body).map_err(|e| format!("写入临时配置失败: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("保存配置失败: {e}")
        })
    }
}

/// Single CPU + Memory utilization point stored in the history ring buffer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UsagePoint {
    pub cpu_percent: f32,
    pub mem_percent: f32,
}

/// Fixed-capacity ring buffer of recent CPU & Memory utilization points.
#[derive(Clone, Debug)]
pub struct UsageHistory {
    capacity: usize,
    points: VecDeque<UsagePoint>,
}

impl Default for UsageHistory {
    fn default() -> Self {
        Self::with_capacity(HISTORY_CAPACITY)
    }
}

impl UsageHistory {
    pub fn with_capacity(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            points: VecDeque::with_capacity(cap),
        }
    }

    pub fn push(&mut self, point: UsagePoint) {
        if self.points.len() >= self.capacity {
            self.points.pop_front();
        }
        self.points.push_back(UsagePoint {
            cpu_percent: point.cpu_percent.clamp(0.0, 100.0),
            mem_percent: point.mem_percent.clamp(0.0, 100.0),
        });
    }

    pub fn as_vec(&self) -> Vec<UsagePoint> {
        self.points.iter().copied().collect()
    }
}

/// Complete real-time telemetry snapshot consumed by `MonitorApp`.
#[derive(Clone, Debug, Default)]
pub struct MonitorSnapshot {
    pub cpu_percent: f32,
    pub per_core_percent: Vec<f32>,
    pub cpu_count: usize,
    pub memory: MemoryStats,
    pub load_avg: LoadAvg,
    pub uptime_secs: u64,
    pub net_rates: Vec<NetInterfaceRate>,
    pub processes: Vec<ProcessInfo>,
    pub tandem_count: usize,
    pub total_process_count: usize,
    pub history: Vec<UsagePoint>,
}

/// Stateful `/proc` collector that computes CPU deltas, network throughput rates,
/// per-process CPU percentages, and maintains the 24-sample usage history ring buffer.
#[derive(Clone, Debug, Default)]
pub struct MonitorSampler {
    prev_cpu: Option<CpuSample>,
    prev_net: Vec<NetInterfaceSample>,
    prev_proc_ticks: HashMap<u32, u64>,
    prev_instant: Option<Instant>,
    history: UsageHistory,
}

impl MonitorSampler {
    /// Read a fresh snapshot from the host Linux `/proc` filesystem.
    pub fn sample(&mut self) -> MonitorSnapshot {
        self.sample_from(Path::new("/proc"), Instant::now())
    }

    /// Read a fresh snapshot from an arbitrary `/proc`-shaped root (used in unit tests).
    pub fn sample_from(&mut self, proc_root: &Path, now: Instant) -> MonitorSnapshot {
        let stat_raw = fs::read_to_string(proc_root.join("stat")).unwrap_or_default();
        let mem_raw = fs::read_to_string(proc_root.join("meminfo")).unwrap_or_default();
        let net_raw = fs::read_to_string(proc_root.join("net/dev")).unwrap_or_default();
        let load_raw = fs::read_to_string(proc_root.join("loadavg")).unwrap_or_default();
        let uptime_raw = fs::read_to_string(proc_root.join("uptime")).unwrap_or_default();

        let curr_cpu = parse_proc_stat(&stat_raw);
        let memory = parse_proc_meminfo(&mem_raw);
        let curr_net = parse_proc_net_dev(&net_raw);
        let load_avg = parse_proc_loadavg(&load_raw);
        let uptime_secs = parse_proc_uptime(&uptime_raw);
        let mut processes = read_processes_from(proc_root);

        let (cpu_percent, per_core_percent, total_cpu_delta) = match &self.prev_cpu {
            Some(prev) => (
                compute_cpu_percent(prev, &curr_cpu),
                compute_per_core_percent(prev, &curr_cpu),
                curr_cpu.total.total.saturating_sub(prev.total.total),
            ),
            None => (0.0, vec![0.0; curr_cpu.cores.len()], 0),
        };

        let elapsed_secs = self
            .prev_instant
            .map_or(0.0, |prev| now.saturating_duration_since(prev).as_secs_f64());
        let net_rates = compute_net_rates(&self.prev_net, &curr_net, elapsed_secs);

        let mut next_proc_ticks = HashMap::with_capacity(processes.len());
        for proc_info in &mut processes {
            if total_cpu_delta > 0
                && let Some(&prev_ticks) = self.prev_proc_ticks.get(&proc_info.pid)
                && proc_info.cpu_ticks >= prev_ticks
            {
                let delta = proc_info.cpu_ticks - prev_ticks;
                proc_info.cpu_percent =
                    ((delta as f64 / total_cpu_delta as f64) * 100.0).clamp(0.0, 100.0) as f32;
            }
            next_proc_ticks.insert(proc_info.pid, proc_info.cpu_ticks);
        }

        if self.prev_cpu.is_some() {
            self.history.push(UsagePoint {
                cpu_percent,
                mem_percent: memory.usage_percent(),
            });
        }

        let cpu_count = curr_cpu.cores.len();
        let tandem_count = processes.iter().filter(|p| p.is_tandem_service).count();
        let total_process_count = processes.len();

        self.prev_cpu = Some(curr_cpu);
        self.prev_net = curr_net;
        self.prev_proc_ticks = next_proc_ticks;
        self.prev_instant = Some(now);

        MonitorSnapshot {
            cpu_percent,
            per_core_percent,
            cpu_count,
            memory,
            load_avg,
            uptime_secs,
            net_rates,
            processes,
            tandem_count,
            total_process_count,
            history: self.history.as_vec(),
        }
    }
}

/// Parse `/proc/stat` into aggregate and per-core tick counts.
pub fn parse_proc_stat(content: &str) -> CpuSample {
    let mut total = CpuCoreTicks::default();
    let mut indexed_cores: Vec<(usize, CpuCoreTicks)> = Vec::new();

    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let Some(label) = parts.next() else {
            continue;
        };
        if label == "cpu" {
            total = parse_cpu_tick_fields(parts);
        } else if let Some(suffix) = label.strip_prefix("cpu")
            && !suffix.is_empty()
            && suffix.chars().all(|c| c.is_ascii_digit())
            && let Ok(core_idx) = suffix.parse::<usize>()
        {
            indexed_cores.push((core_idx, parse_cpu_tick_fields(parts)));
        }
    }

    indexed_cores.sort_by_key(|(idx, _)| *idx);
    let cores = indexed_cores.into_iter().map(|(_, ticks)| ticks).collect();
    CpuSample { total, cores }
}

fn parse_cpu_tick_fields<'a>(parts: impl Iterator<Item = &'a str>) -> CpuCoreTicks {
    let mut values = [0u64; 8];
    for (slot, token) in values.iter_mut().zip(parts.take(8)) {
        *slot = token.parse::<u64>().unwrap_or(0);
    }
    // Linux /proc/stat fields: user(0), nice(1), system(2), idle(3), iowait(4),
    // irq(5), softirq(6), steal(7). guest/guest_nice are already included in user/nice.
    let total = values.iter().copied().fold(0u64, u64::saturating_add);
    let idle = values[3].saturating_add(values[4]);
    CpuCoreTicks { total, idle }
}

/// Compute utilization percentage (`0.0..=100.0`) from two `CpuCoreTicks` readings.
pub fn compute_ticks_percent(prev: CpuCoreTicks, curr: CpuCoreTicks) -> f32 {
    let delta_total = curr.total.saturating_sub(prev.total);
    if delta_total == 0 {
        return 0.0;
    }
    let delta_idle = curr.idle.saturating_sub(prev.idle);
    let busy = delta_total.saturating_sub(delta_idle);
    ((busy as f64 / delta_total as f64) * 100.0).clamp(0.0, 100.0) as f32
}

/// Compute aggregate CPU utilization percentage (`0.0..=100.0`) between two samples.
pub fn compute_cpu_percent(prev: &CpuSample, curr: &CpuSample) -> f32 {
    compute_ticks_percent(prev.total, curr.total)
}

/// Compute per-core CPU utilization percentages (`0.0..=100.0`) between two samples.
pub fn compute_per_core_percent(prev: &CpuSample, curr: &CpuSample) -> Vec<f32> {
    if prev.cores.len() != curr.cores.len() {
        return vec![0.0; curr.cores.len()];
    }
    prev.cores
        .iter()
        .zip(curr.cores.iter())
        .map(|(p, c)| compute_ticks_percent(*p, *c))
        .collect()
}

/// Parse `/proc/meminfo` into byte-denominated RAM and Swap metrics.
pub fn parse_proc_meminfo(content: &str) -> MemoryStats {
    let mut total_kib = 0u64;
    let mut free_kib = 0u64;
    let mut available_kib: Option<u64> = None;
    let mut buffers_kib = 0u64;
    let mut cached_kib = 0u64;
    let mut sreclaimable_kib = 0u64;
    let mut swap_total_kib = 0u64;
    let mut swap_free_kib = 0u64;

    for line in content.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let Some(val) = rest
            .split_whitespace()
            .next()
            .and_then(|num| num.parse::<u64>().ok())
        else {
            continue;
        };
        match key.trim() {
            "MemTotal" => total_kib = val,
            "MemFree" => free_kib = val,
            "MemAvailable" => available_kib = Some(val),
            "Buffers" => buffers_kib = val,
            "Cached" => cached_kib = val,
            "SReclaimable" => sreclaimable_kib = val,
            "SwapTotal" => swap_total_kib = val,
            "SwapFree" => swap_free_kib = val,
            _ => {}
        }
    }

    let total_bytes = total_kib.saturating_mul(1024);
    let free_bytes = free_kib.saturating_mul(1024);
    let buffers_bytes = buffers_kib.saturating_mul(1024);
    let cached_bytes = cached_kib
        .saturating_add(sreclaimable_kib)
        .saturating_mul(1024);
    let available_bytes = available_kib
        .map(|k| k.saturating_mul(1024))
        .unwrap_or_else(|| {
            free_bytes
                .saturating_add(buffers_bytes)
                .saturating_add(cached_bytes)
        })
        .min(total_bytes);
    let used_bytes = total_bytes.saturating_sub(available_bytes);
    let swap_total_bytes = swap_total_kib.saturating_mul(1024);
    let swap_free_bytes = swap_free_kib.saturating_mul(1024);
    let swap_used_bytes = swap_total_bytes.saturating_sub(swap_free_bytes);

    MemoryStats {
        total_bytes,
        available_bytes,
        free_bytes,
        used_bytes,
        buffers_bytes,
        cached_bytes,
        swap_total_bytes,
        swap_used_bytes,
    }
}

/// Parse `/proc/net/dev` into cumulative RX/TX byte counters per network interface.
pub fn parse_proc_net_dev(content: &str) -> Vec<NetInterfaceSample> {
    let mut out = Vec::new();
    for line in content.lines() {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        let name = iface.trim();
        if name.is_empty() {
            continue;
        }
        let mut cols = rest.split_whitespace();
        let Some(rx_bytes) = cols.next().and_then(|s| s.parse::<u64>().ok()) else {
            continue;
        };
        // Column 0 is rx_bytes; column 8 is tx_bytes (skip 7 intermediate receive columns).
        let Some(tx_bytes) = cols.nth(7).and_then(|s| s.parse::<u64>().ok()) else {
            continue;
        };
        out.push(NetInterfaceSample {
            name: name.to_string(),
            rx_bytes,
            tx_bytes,
        });
    }
    out
}

/// Compute per-interface RX/TX bytes/sec rates between two `/proc/net/dev` samples.
pub fn compute_net_rates(
    prev: &[NetInterfaceSample],
    curr: &[NetInterfaceSample],
    elapsed_secs: f64,
) -> Vec<NetInterfaceRate> {
    let mut rates: Vec<NetInterfaceRate> = curr
        .iter()
        .map(|item| {
            let (rx_rate, tx_rate) = if elapsed_secs > 0.0
                && let Some(old) = prev.iter().find(|p| p.name == item.name)
            {
                (
                    item.rx_bytes.saturating_sub(old.rx_bytes) as f64 / elapsed_secs,
                    item.tx_bytes.saturating_sub(old.tx_bytes) as f64 / elapsed_secs,
                )
            } else {
                (0.0, 0.0)
            };
            NetInterfaceRate {
                is_loopback: item.name == "lo",
                name: item.name.clone(),
                rx_bytes_total: item.rx_bytes,
                tx_bytes_total: item.tx_bytes,
                rx_bytes_per_sec: rx_rate,
                tx_bytes_per_sec: tx_rate,
            }
        })
        .collect();

    rates.sort_by(|a, b| {
        a.is_loopback
            .cmp(&b.is_loopback)
            .then_with(|| {
                let b_sum = b.rx_bytes_per_sec + b.tx_bytes_per_sec;
                let a_sum = a.rx_bytes_per_sec + a.tx_bytes_per_sec;
                b_sum.total_cmp(&a_sum)
            })
            .then_with(|| a.name.cmp(&b.name))
    });
    rates
}

/// Format a network throughput rate in human-readable units (`B/s`, `KB/s`, `MB/s`, `GB/s`).
pub fn format_rate(bytes_per_sec: f64) -> String {
    const UNITS: [&str; 4] = ["B/s", "KB/s", "MB/s", "GB/s"];
    let mut val = bytes_per_sec.max(0.0);
    let mut idx = 0;
    while val >= 1024.0 && idx + 1 < UNITS.len() {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{val:.0} {}", UNITS[idx])
    } else {
        format!("{val:.1} {}", UNITS[idx])
    }
}

/// Parse `/proc/loadavg` into 1/5/15 minute load averages and runnable/total tasks.
pub fn parse_proc_loadavg(content: &str) -> LoadAvg {
    let mut parts = content.split_whitespace();
    let one = parts
        .next()
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(0.0);
    let five = parts
        .next()
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(0.0);
    let fifteen = parts
        .next()
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(0.0);
    let (running_tasks, total_tasks) = parts
        .next()
        .and_then(|s| s.split_once('/'))
        .map_or((0, 0), |(r, t)| {
            (r.parse::<u32>().unwrap_or(0), t.parse::<u32>().unwrap_or(0))
        });

    LoadAvg {
        one,
        five,
        fifteen,
        running_tasks,
        total_tasks,
    }
}

/// Parse `/proc/uptime` into whole uptime seconds.
pub fn parse_proc_uptime(content: &str) -> u64 {
    content
        .split_whitespace()
        .next()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map_or(0, |v| v as u64)
}

/// Format uptime seconds in crisp Chinese (e.g. `2天 4小时 15分`).
pub fn format_uptime(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let mins = (secs % 3_600) / 60;
    let rem_secs = secs % 60;
    if days > 0 {
        format!("{days}天 {hours}小时 {mins}分")
    } else if hours > 0 {
        format!("{hours}小时 {mins}分")
    } else if mins > 0 {
        format!("{mins}分 {rem_secs}秒")
    } else {
        format!("{rem_secs}秒")
    }
}

/// Parse `/proc/[pid]/stat`, safely handling spaces and parentheses inside `(comm)`.
pub fn parse_proc_pid_stat(content: &str) -> Option<ProcStatEntry> {
    let open = content.find('(')?;
    let close = content.rfind(')')?;
    if close <= open {
        return None;
    }
    let pid = content[..open].trim().parse::<u32>().ok()?;
    let comm = content[open + 1..close].to_string();
    let rest = content[close + 1..].trim();
    let fields: Vec<&str> = rest.split_whitespace().collect();
    if fields.len() < 13 {
        return None;
    }
    let state = fields[0].chars().next().unwrap_or('?');
    let ppid = fields[1].parse::<u32>().unwrap_or(0);
    // After `(comm)`, index 11 is utime (field 14) and index 12 is stime (field 15).
    let utime = fields[11].parse::<u64>().unwrap_or(0);
    let stime = fields[12].parse::<u64>().unwrap_or(0);

    Some(ProcStatEntry {
        pid,
        ppid,
        comm,
        state,
        cpu_ticks: utime.saturating_add(stime),
    })
}

/// Parse `/proc/[pid]/status` for `Name`, `State`, `VmRSS`, `Threads`, and real `Uid`.
pub fn parse_proc_pid_status(content: &str) -> ProcStatusEntry {
    let mut entry = ProcStatusEntry {
        threads: 1,
        ..Default::default()
    };
    for line in content.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let value = rest.trim();
        match key.trim() {
            "Name" if !value.is_empty() => entry.name = Some(value.to_string()),
            "State" => entry.state = value.chars().next(),
            "VmRSS" => {
                if let Some(kib) = value
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                {
                    entry.rss_bytes = kib.saturating_mul(1024);
                }
            }
            "Threads" => {
                if let Ok(t) = value.parse::<u32>() {
                    entry.threads = t.max(1);
                }
            }
            "Uid" => {
                if let Some(uid) = value
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u32>().ok())
                {
                    entry.uid = uid;
                }
            }
            _ => {}
        }
    }
    entry
}

/// Decode a NUL-separated `/proc/[pid]/cmdline` byte slice into a displayable command string.
pub fn parse_proc_cmdline(bytes: &[u8]) -> String {
    let parts: Vec<String> = bytes
        .split(|&b| b == 0)
        .filter(|segment| !segment.is_empty())
        .map(|segment| String::from_utf8_lossy(segment).into_owned())
        .collect();
    parts.join(" ").trim().to_string()
}

/// Returns `true` if the process name or command line matches a TandemOS subsystem/AI service.
pub fn is_tandem_process(name: &str, cmdline: &str) -> bool {
    let name_lower = name.to_ascii_lowercase();
    let cmd_lower = cmdline.to_ascii_lowercase();
    TANDEM_PROCESS_KEYWORDS
        .iter()
        .any(|kw| name_lower.contains(kw) || cmd_lower.contains(kw))
}

/// Return a Chinese subsystem category for a TandemOS service process.
pub fn tandem_service_category(name: &str, cmdline: &str) -> &'static str {
    let combined = format!(
        "{} {}",
        name.to_ascii_lowercase(),
        cmdline.to_ascii_lowercase()
    );
    if combined.contains("qwen") || combined.contains("llama") || combined.contains("onnx") {
        "本地模型推理"
    } else if combined.contains("indexd") || combined.contains("semantic-worker") {
        "语义索引引擎"
    } else if combined.contains("wish-gateway") {
        "意图网关"
    } else if combined.contains("bwrap") {
        "安全沙箱"
    } else if combined.contains("tandem-shell")
        || combined.contains("tandem-compositor")
        || combined.contains("cosmic-comp")
        || combined.contains("tandem-next")
    {
        "桌面与合成器"
    } else {
        "Tandem 系统服务"
    }
}

/// Read all active Linux processes from `/proc`.
pub fn read_processes() -> Vec<ProcessInfo> {
    read_processes_from(Path::new("/proc"))
}

/// Read all active processes from a `/proc`-compatible root directory.
pub fn read_processes_from(proc_root: &Path) -> Vec<ProcessInfo> {
    let Ok(entries) = fs::read_dir(proc_root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let Some(name_str) = fname.to_str() else {
            continue;
        };
        if !name_str.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(pid) = name_str.parse::<u32>() else {
            continue;
        };
        let proc_dir = entry.path();
        if let Some(info) = read_single_process(pid, &proc_dir) {
            out.push(info);
        }
    }
    out.sort_by_key(|p| p.pid);
    out
}

fn read_single_process(pid: u32, proc_dir: &Path) -> Option<ProcessInfo> {
    let stat_raw = fs::read_to_string(proc_dir.join("stat")).ok()?;
    let stat = parse_proc_pid_stat(&stat_raw)?;

    let status = fs::read_to_string(proc_dir.join("status"))
        .map(|s| parse_proc_pid_status(&s))
        .unwrap_or_else(|_| ProcStatusEntry {
            threads: 1,
            ..Default::default()
        });

    let cmdline_bytes = fs::read(proc_dir.join("cmdline")).unwrap_or_default();
    let cmdline = parse_proc_cmdline(&cmdline_bytes);
    let is_kernel_thread = cmdline.is_empty() && status.rss_bytes == 0;

    let base_comm = if !stat.comm.is_empty() {
        stat.comm
    } else {
        status.name.unwrap_or_else(|| format!("pid-{pid}"))
    };
    let name = resolve_display_name(&base_comm, &cmdline);
    let state = status.state.unwrap_or(stat.state);
    let is_tandem_service = is_tandem_process(&name, &cmdline);

    Some(ProcessInfo {
        pid,
        ppid: stat.ppid,
        name,
        cmdline,
        state,
        threads: status.threads.max(1),
        uid: status.uid,
        rss_bytes: status.rss_bytes,
        cpu_ticks: stat.cpu_ticks,
        cpu_percent: 0.0,
        is_tandem_service,
        is_kernel_thread,
    })
}

/// Recover full executable basename when Linux's 15-byte `TASK_COMM_LEN` truncates `comm`.
fn resolve_display_name(comm: &str, cmdline: &str) -> String {
    if comm.len() >= 15
        && let Some(arg0) = cmdline.split_whitespace().next()
        && let Some(basename) = Path::new(arg0).file_name().and_then(|s| s.to_str())
        && basename.starts_with(comm)
    {
        return basename.to_string();
    }
    comm.to_string()
}

/// Filter and sort processes according to search query, sort column, and visibility toggles.
pub fn filter_and_sort_processes<'a>(
    processes: &'a [ProcessInfo],
    query: &str,
    sort: ProcessSort,
    tandem_only: bool,
    show_kernel_threads: bool,
) -> Vec<&'a ProcessInfo> {
    let needle = query.trim().to_ascii_lowercase();
    let mut list: Vec<&'a ProcessInfo> = processes
        .iter()
        .filter(|p| {
            if tandem_only && !p.is_tandem_service {
                return false;
            }
            if !tandem_only && !show_kernel_threads && p.is_kernel_thread {
                return false;
            }
            if needle.is_empty() {
                return true;
            }
            p.name.to_ascii_lowercase().contains(&needle)
                || p.cmdline.to_ascii_lowercase().contains(&needle)
                || p.pid.to_string().contains(&needle)
        })
        .collect();

    match sort {
        ProcessSort::Memory => list.sort_by(|a, b| {
            b.rss_bytes
                .cmp(&a.rss_bytes)
                .then_with(|| b.cpu_percent.total_cmp(&a.cpu_percent))
                .then_with(|| a.pid.cmp(&b.pid))
        }),
        ProcessSort::Cpu => list.sort_by(|a, b| {
            b.cpu_percent
                .total_cmp(&a.cpu_percent)
                .then_with(|| b.rss_bytes.cmp(&a.rss_bytes))
                .then_with(|| a.pid.cmp(&b.pid))
        }),
        ProcessSort::Pid => list.sort_by_key(|p| p.pid),
        ProcessSort::Name => list.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.pid.cmp(&b.pid))
        }),
    }

    list
}

/// Validate that a PID is safe to signal (refuses PID <= 1 and the caller's own PID).
pub fn validate_signal_target(pid: u32, self_pid: u32) -> Result<(), String> {
    if pid <= 1 {
        return Err("拒绝终止关键系统初始化进程（PID ≤ 1）".into());
    }
    if pid == self_pid {
        return Err("拒绝终止当前 TandemOS 桌面壳自身进程".into());
    }
    Ok(())
}

/// Safely send `SIGTERM` (`force = false`) or `SIGKILL` (`force = true`) via `kill`.
pub fn terminate_process(pid: u32, force: bool) -> Result<(), String> {
    validate_signal_target(pid, std::process::id())?;
    let signal = if force { "-KILL" } else { "-TERM" };
    let pid_str = pid.to_string();
    let output = Command::new("kill")
        .args([signal, &pid_str])
        .output()
        .map_err(|e| format!("执行 kill 命令失败: {e}"))?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if stderr.is_empty() {
            Err(format!("向进程 {pid} 发送 {signal} 失败（可能权限不足或进程已退出）"))
        } else {
            Err(format!("向进程 {pid} 发送 {signal} 失败: {stderr}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const SAMPLE_STAT_1: &str = "\
cpu  1000 100 500 8000 400 0 0 0 0 0
cpu0 600 50 250 4000 100 0 0 0 0 0
cpu1 400 50 250 4000 300 0 0 0 0 0
intr 12345
ctxt 67890
";

    const SAMPLE_STAT_2: &str = "\
cpu  1300 100 700 8400 500 0 0 0 0 0
cpu0 800 50 350 4100 200 0 0 0 0 0
cpu1 500 50 350 4300 300 0 0 0 0 0
";

    #[test]
    fn parses_proc_stat_and_computes_cpu_percent() {
        let s1 = parse_proc_stat(SAMPLE_STAT_1);
        let s2 = parse_proc_stat(SAMPLE_STAT_2);

        assert_eq!(s1.total, CpuCoreTicks { total: 10_000, idle: 8_400 });
        assert_eq!(s1.cores.len(), 2);
        assert_eq!(s1.cores[0], CpuCoreTicks { total: 5_000, idle: 4_100 });

        // Total delta: 1000 ticks, idle delta: 500 ticks -> 50.0%
        let total_pct = compute_cpu_percent(&s1, &s2);
        assert!((total_pct - 50.0).abs() < 0.01);

        // cpu0: delta total 500, delta idle 200 -> 60.0%
        // cpu1: delta total 500, delta idle 300 -> 40.0%
        let per_core = compute_per_core_percent(&s1, &s2);
        assert_eq!(per_core.len(), 2);
        assert!((per_core[0] - 60.0).abs() < 0.01);
        assert!((per_core[1] - 40.0).abs() < 0.01);

        // Identical samples yield 0%
        assert!(compute_cpu_percent(&s1, &s1).abs() < f32::EPSILON);
    }

    #[test]
    fn parses_proc_meminfo_with_and_without_available() {
        let meminfo = "\
MemTotal:       16384000 kB
MemFree:         2048000 kB
MemAvailable:    8192000 kB
Buffers:          512000 kB
Cached:          4096000 kB
SReclaimable:    1024000 kB
SwapTotal:       4096000 kB
SwapFree:        3072000 kB
";
        let m = parse_proc_meminfo(meminfo);
        assert_eq!(m.total_bytes, 16_384_000 * 1024);
        assert_eq!(m.available_bytes, 8_192_000 * 1024);
        assert_eq!(m.used_bytes, 8_192_000 * 1024);
        assert_eq!(m.buffers_bytes, 512_000 * 1024);
        assert_eq!(m.cached_bytes, 5_120_000 * 1024);
        assert_eq!(m.swap_total_bytes, 4_096_000 * 1024);
        assert_eq!(m.swap_used_bytes, 1_024_000 * 1024);
        assert!((m.usage_percent() - 50.0).abs() < 0.01);
        assert!((m.swap_percent() - 25.0).abs() < 0.01);

        // Fallback when MemAvailable is absent
        let minimal = "\
MemTotal: 4000 kB
MemFree:  1000 kB
Buffers:   500 kB
Cached:    500 kB
";
        let m2 = parse_proc_meminfo(minimal);
        assert_eq!(m2.available_bytes, 2_000 * 1024);
        assert_eq!(m2.used_bytes, 2_000 * 1024);
        assert!(m2.swap_percent().abs() < f32::EPSILON);
    }

    #[test]
    fn parses_proc_net_dev_including_tight_colon_and_computes_rates() {
        let dev1 = "\
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 1000 10 0 0 0 0 0 0 1000 10 0 0 0 0 0 0
enp0s3:20480 20 0 0 0 0 0 0 4096 15 0 0 0 0 0 0
";
        let dev2 = "\
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 2000 20 0 0 0 0 0 0 2000 20 0 0 0 0 0 0
enp0s3:24576 30 0 0 0 0 0 0 6144 25 0 0 0 0 0 0
";
        let s1 = parse_proc_net_dev(dev1);
        let s2 = parse_proc_net_dev(dev2);
        assert_eq!(s1.len(), 2);
        assert_eq!(s1[1].name, "enp0s3");
        assert_eq!(s1[1].rx_bytes, 20_480);
        assert_eq!(s1[1].tx_bytes, 4_096);

        let rates = compute_net_rates(&s1, &s2, 2.0);
        // Non-loopback interface sorted ahead of loopback
        assert_eq!(rates[0].name, "enp0s3");
        assert!(!rates[0].is_loopback);
        assert!((rates[0].rx_bytes_per_sec - 2048.0).abs() < 0.01);
        assert!((rates[0].tx_bytes_per_sec - 1024.0).abs() < 0.01);
        assert_eq!(rates[1].name, "lo");
        assert!(rates[1].is_loopback);
        assert_eq!(format_rate(2048.0), "2.0 KB/s");
    }

    #[test]
    fn parses_loadavg_and_uptime() {
        let load = parse_proc_loadavg("1.25 0.88 0.42 3/612 9876\n");
        assert!((load.one - 1.25).abs() < 0.001);
        assert!((load.five - 0.88).abs() < 0.001);
        assert!((load.fifteen - 0.42).abs() < 0.001);
        assert_eq!(load.running_tasks, 3);
        assert_eq!(load.total_tasks, 612);

        let secs = parse_proc_uptime("93784.52 321456.11\n");
        assert_eq!(secs, 93_784);
        assert_eq!(format_uptime(secs), "1天 2小时 3分");
        assert_eq!(format_uptime(125), "2分 5秒");
    }

    #[test]
    fn parses_pid_stat_with_spaces_and_parens_and_status() {
        let stat_line = "4242 (Web Content (1)) S 100 4242 100 0 -1 4194304 10 0 0 0 120 35 0 0 20 0 4 0 1000 0 0";
        let stat = parse_proc_pid_stat(stat_line).expect("valid stat");
        assert_eq!(stat.pid, 4242);
        assert_eq!(stat.comm, "Web Content (1)");
        assert_eq!(stat.state, 'S');
        assert_eq!(stat.ppid, 100);
        assert_eq!(stat.cpu_ticks, 155);

        let status_text = "\
Name:\ttandem-shell
State:\tR (running)
Pid:\t4242
Uid:\t1000\t1000\t1000\t1000
VmRSS:\t  128000 kB
Threads:\t14
";
        let st = parse_proc_pid_status(status_text);
        assert_eq!(st.name.as_deref(), Some("tandem-shell"));
        assert_eq!(st.state, Some('R'));
        assert_eq!(st.rss_bytes, 128_000 * 1024);
        assert_eq!(st.threads, 14);
        assert_eq!(st.uid, 1000);
    }

    #[test]
    fn classifies_tandem_processes_and_categories() {
        assert!(is_tandem_process("tandem-shell", "/usr/local/bin/tandem-shell"));
        assert!(is_tandem_process("python3", "/opt/tandem/semantic-worker --port 8081"));
        assert!(is_tandem_process("llama-server", "/usr/bin/llama-server -m qwen3.gguf"));
        assert!(is_tandem_process("bwrap", "bwrap --ro-bind / /"));
        assert!(is_tandem_process("cosmic-comp", "cosmic-comp"));
        assert!(is_tandem_process("indexd", ""));
        assert!(is_tandem_process("wish-gateway", ""));
        assert!(is_tandem_process("onnxruntime", ""));
        assert!(!is_tandem_process("bash", "/bin/bash"));

        assert_eq!(tandem_service_category("llama-server", "qwen3"), "本地模型推理");
        assert_eq!(tandem_service_category("indexd", ""), "语义索引引擎");
        assert_eq!(tandem_service_category("wish-gateway", ""), "意图网关");
        assert_eq!(tandem_service_category("bwrap", ""), "安全沙箱");
        assert_eq!(tandem_service_category("tandem-shell", ""), "桌面与合成器");
    }

    #[test]
    fn guards_signal_targets_for_init_and_self() {
        assert!(validate_signal_target(0, 5000).is_err());
        assert!(validate_signal_target(1, 5000).is_err());
        assert!(validate_signal_target(5000, 5000).is_err());
        assert!(validate_signal_target(5001, 5000).is_ok());
        assert!(terminate_process(1, false).is_err());
        assert!(terminate_process(std::process::id(), true).is_err());
    }

    #[test]
    fn sampler_and_synthetic_proc_tree_track_deltas_and_history_ring() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        fs::create_dir_all(root.join("net")).expect("net dir");
        fs::create_dir_all(root.join("200")).expect("pid 200");
        fs::create_dir_all(root.join("300")).expect("pid 300");

        fs::write(root.join("stat"), SAMPLE_STAT_1).expect("stat 1");
        fs::write(
            root.join("meminfo"),
            "MemTotal: 10000 kB\nMemAvailable: 6000 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n",
        )
        .expect("meminfo");
        fs::write(
            root.join("net/dev"),
            "Inter-|\n face |\neth0: 1000 0 0 0 0 0 0 0 500 0 0 0 0 0 0 0\n",
        )
        .expect("net 1");
        fs::write(root.join("loadavg"), "0.50 0.40 0.30 1/200 300\n").expect("load");
        fs::write(root.join("uptime"), "3660.0 7000.0\n").expect("uptime");

        // Truncated 15-char comm recovered from cmdline basename
        fs::write(
            root.join("200/stat"),
            "200 (tandem-composit) S 1 200 200 0 -1 0 0 0 0 0 100 50 0 0 20 0 3 0 10 0 0\n",
        )
        .expect("p200 stat");
        fs::write(
            root.join("200/status"),
            "Name:\ttandem-composit\nState:\tS (sleeping)\nVmRSS:\t 50000 kB\nThreads:\t3\nUid:\t1000\n",
        )
        .expect("p200 status");
        fs::write(
            root.join("200/cmdline"),
            b"/usr/local/bin/tandem-compositor\0--wayland\0",
        )
        .expect("p200 cmdline");

        // Kernel thread (empty cmdline + 0 RSS)
        fs::write(
            root.join("300/stat"),
            "300 (kworker/0:1) I 2 0 0 0 -1 0 0 0 0 0 5 5 0 0 20 0 1 0 10 0 0\n",
        )
        .expect("p300 stat");
        fs::write(
            root.join("300/status"),
            "Name:\tkworker/0:1\nState:\tI (idle)\nThreads:\t1\nUid:\t0\n",
        )
        .expect("p300 status");
        fs::write(root.join("300/cmdline"), b"").expect("p300 cmdline");

        let t0 = Instant::now();
        let mut sampler = MonitorSampler::default();
        let snap1 = sampler.sample_from(root, t0);
        assert_eq!(snap1.total_process_count, 2);
        assert_eq!(snap1.tandem_count, 1);
        assert!(snap1.history.is_empty());

        let p200 = snap1.processes.iter().find(|p| p.pid == 200).expect("pid 200");
        assert_eq!(p200.name, "tandem-compositor");
        assert!(p200.is_tandem_service);
        assert!(!p200.is_kernel_thread);

        // Advance CPU, network, and process 200 ticks (+250 ticks out of +1000 total = 25%)
        fs::write(root.join("stat"), SAMPLE_STAT_2).expect("stat 2");
        fs::write(
            root.join("net/dev"),
            "Inter-|\n face |\neth0: 5000 0 0 0 0 0 0 0 2500 0 0 0 0 0 0 0\n",
        )
        .expect("net 2");
        fs::write(
            root.join("200/stat"),
            "200 (tandem-composit) R 1 200 200 0 -1 0 0 0 0 0 300 100 0 0 20 0 3 0 10 0 0\n",
        )
        .expect("p200 stat 2");

        let snap2 = sampler.sample_from(root, t0 + Duration::from_secs(2));
        assert!((snap2.cpu_percent - 50.0).abs() < 0.01);
        assert_eq!(snap2.history.len(), 1);
        assert!((snap2.history[0].mem_percent - 40.0).abs() < 0.01);

        let p200_2 = snap2.processes.iter().find(|p| p.pid == 200).expect("pid 200");
        assert!((p200_2.cpu_percent - 25.0).abs() < 0.01);
        assert_eq!(snap2.net_rates[0].name, "eth0");
        assert!((snap2.net_rates[0].rx_bytes_per_sec - 2000.0).abs() < 0.01);
        assert!((snap2.net_rates[0].tx_bytes_per_sec - 1000.0).abs() < 0.01);

        // Filter hides kernel thread by default, shows when enabled
        let visible_default =
            filter_and_sort_processes(&snap2.processes, "", ProcessSort::Memory, false, false);
        assert_eq!(visible_default.len(), 1);
        let visible_all =
            filter_and_sort_processes(&snap2.processes, "", ProcessSort::Pid, false, true);
        assert_eq!(visible_all.len(), 2);

        // Ring buffer caps at HISTORY_CAPACITY
        let mut hist = UsageHistory::default();
        for i in 0..30 {
            hist.push(UsagePoint {
                cpu_percent: i as f32,
                mem_percent: 50.0,
            });
        }
        let pts = hist.as_vec();
        assert_eq!(pts.len(), HISTORY_CAPACITY);
        assert!((pts[0].cpu_percent - 6.0).abs() < 0.001);
        assert!((pts[HISTORY_CAPACITY - 1].cpu_percent - 29.0).abs() < 0.001);
    }

    #[test]
    fn filters_sorts_and_decodes_cmdline_correctly() {
        assert_eq!(
            parse_proc_cmdline(b"/usr/bin/tandem-shell\0--gpu\0--dark\0"),
            "/usr/bin/tandem-shell --gpu --dark"
        );
        assert_eq!(parse_proc_cmdline(b""), "");

        let procs = vec![
            ProcessInfo {
                pid: 300,
                ppid: 1,
                name: "zeta-app".into(),
                cmdline: "/usr/bin/zeta-app".into(),
                state: 'S',
                threads: 2,
                uid: 1000,
                rss_bytes: 50_000,
                cpu_ticks: 10,
                cpu_percent: 12.5,
                is_tandem_service: false,
                is_kernel_thread: false,
            },
            ProcessInfo {
                pid: 120,
                ppid: 1,
                name: "alpha-tandem".into(),
                cmdline: "/usr/local/bin/tandem-shell".into(),
                state: 'R',
                threads: 8,
                uid: 1000,
                rss_bytes: 200_000,
                cpu_ticks: 50,
                cpu_percent: 4.0,
                is_tandem_service: true,
                is_kernel_thread: false,
            },
        ];

        let by_mem = filter_and_sort_processes(&procs, "", ProcessSort::Memory, false, false);
        assert_eq!(by_mem[0].pid, 120);

        let by_cpu = filter_and_sort_processes(&procs, "", ProcessSort::Cpu, false, false);
        assert_eq!(by_cpu[0].pid, 300);

        let by_pid = filter_and_sort_processes(&procs, "", ProcessSort::Pid, false, false);
        assert_eq!(by_pid[0].pid, 120);

        let by_name = filter_and_sort_processes(&procs, "", ProcessSort::Name, false, false);
        assert_eq!(by_name[0].name, "alpha-tandem");

        let tandem_only = filter_and_sort_processes(&procs, "", ProcessSort::Memory, true, false);
        assert_eq!(tandem_only.len(), 1);
        assert_eq!(tandem_only[0].pid, 120);

        let by_query = filter_and_sort_processes(&procs, "300", ProcessSort::Pid, false, false);
        assert_eq!(by_query.len(), 1);
        assert_eq!(by_query[0].name, "zeta-app");
    }

    #[test]
    fn reads_current_process_from_host_proc_when_mounted() {
        if Path::new("/proc/self").exists() {
            let procs = read_processes();
            assert!(procs.iter().any(|p| p.pid == std::process::id()));
        }
    }

    #[test]
    fn persists_and_reloads_monitor_prefs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("nested").join("monitor.json");

        // Missing file falls back to defaults
        assert_eq!(MonitorPrefs::load(&path), MonitorPrefs::default());

        let prefs = MonitorPrefs {
            sort: ProcessSort::Cpu,
            show_kernel_threads: true,
        };
        prefs.save(&path).expect("save prefs");
        let loaded = MonitorPrefs::load(&path);
        assert_eq!(loaded, prefs);
    }
}
