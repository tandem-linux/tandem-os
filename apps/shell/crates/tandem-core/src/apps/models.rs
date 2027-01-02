//! Backend domain service for TandemOS `models` built-in application (`本地模型中心`).
//!
//! Provides pure-safe Linux hardware compute probing (`/proc/cpuinfo`, `/proc/meminfo`,
//! `/sys/class/drm`, optional `nvidia-smi`, Vulkan ICD detection), recursive local model
//! weight scanning with quantization and role inference, TandemOS curated model catalog
//! cross-referencing, and atomic JSON runtime configuration persistence.

use crate::system_status::command_with_timeout;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashSet, VecDeque},
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

const NVIDIA_SMI_TIMEOUT: Duration = Duration::from_millis(1200);
const MAX_SCAN_DEPTH: usize = 3;
const MAX_SCAN_DIRS_PER_ROOT: usize = 256;

/// Detected GPU adapter and optional VRAM telemetry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuDevice {
    pub name: String,
    pub vendor: String,
    pub vram_total_bytes: Option<u64>,
    pub vram_used_bytes: Option<u64>,
    pub source: String,
}

impl GpuDevice {
    /// Returns VRAM utilization in `0.0..=1.0` when both total and used VRAM are known.
    pub fn vram_usage_fraction(&self) -> Option<f32> {
        let total = self.vram_total_bytes.filter(|&v| v > 0)?;
        let used = self.vram_used_bytes?;
        Some((used as f64 / total as f64).clamp(0.0, 1.0) as f32)
    }
}

/// Recommended local quantization tier derived from detected VRAM and system RAM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuantizationTier {
    pub label: &'static str,
    pub quant_tag: &'static str,
    pub max_params_hint: &'static str,
    pub summary: &'static str,
}

/// Snapshot of local machine compute capabilities relevant to on-device AI inference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputeProfile {
    pub cpu_model: String,
    pub cpu_cores: usize,
    pub total_ram_bytes: u64,
    pub available_ram_bytes: u64,
    pub gpus: Vec<GpuDevice>,
    pub vulkan_icd_present: bool,
}

impl Default for ComputeProfile {
    fn default() -> Self {
        Self {
            cpu_model: "正在探测处理器…".to_string(),
            cpu_cores: default_cpu_cores(),
            total_ram_bytes: 0,
            available_ram_bytes: 0,
            gpus: Vec::new(),
            vulkan_icd_present: false,
        }
    }
}

impl ComputeProfile {
    pub fn ram_used_bytes(&self) -> u64 {
        self.total_ram_bytes
            .saturating_sub(self.available_ram_bytes)
    }

    pub fn ram_usage_fraction(&self) -> f32 {
        if self.total_ram_bytes == 0 {
            return 0.0;
        }
        (self.ram_used_bytes() as f64 / self.total_ram_bytes as f64).clamp(0.0, 1.0) as f32
    }

    pub fn max_gpu_vram_bytes(&self) -> Option<u64> {
        self.gpus.iter().filter_map(|g| g.vram_total_bytes).max()
    }

    pub fn has_nvidia_gpu(&self) -> bool {
        self.gpus
            .iter()
            .any(|g| g.vendor.eq_ignore_ascii_case("NVIDIA"))
    }

    /// Recommend a quantization tier and model parameter range based on VRAM / RAM headroom.
    pub fn recommended_tier(&self) -> QuantizationTier {
        const GIB: u64 = 1024 * 1024 * 1024;
        let max_vram = self.max_gpu_vram_bytes().unwrap_or(0);
        let total_ram = self.total_ram_bytes;

        if max_vram >= 16 * GIB {
            QuantizationTier {
                label: "高阶独立显存 · 高精度本地推理",
                quant_tag: "Q8_0 / FP16",
                max_params_hint: "7B – 14B 参数",
                summary: "独立显存充裕，可将 7B–14B 模型全层卸载至 GPU 并保持低延迟响应。",
            }
        } else if max_vram >= 8 * GIB {
            QuantizationTier {
                label: "主流独立显存 · 均衡全层卸载",
                quant_tag: "Q4_K_M / Q6_K",
                max_params_hint: "4B – 8B 参数",
                summary: "推荐 Qwen3-4B Q6_K 或 8B Q4_K_M 全层 GPU 加速，兼顾质量与速度。",
            }
        } else if max_vram >= 4 * GIB {
            QuantizationTier {
                label: "入门显存 · 混合 GPU/CPU 推理",
                quant_tag: "Q4_K_M",
                max_params_hint: "3B – 4B 参数",
                summary: "推荐 Qwen3-4B Q4_K_M 与 INT8 嵌入/视觉模型，并开启单模型互斥锁。",
            }
        } else if total_ram >= 24 * GIB {
            QuantizationTier {
                label: "大内存无独显 · CPU / Vulkan 加速",
                quant_tag: "Q4_K_M / Q5_K_M",
                max_params_hint: "4B – 8B 参数",
                summary: "系统内存充裕，建议 Q4_K_M/Q5_K_M 量化并配合多线程 CPU 或 Vulkan 后端。",
            }
        } else if total_ram >= 12 * GIB {
            QuantizationTier {
                label: "标准桌面内存 · 轻量全栈模型",
                quant_tag: "Q4_K_M / INT8",
                max_params_hint: "3B – 4B 参数",
                summary: "推荐 Qwen3-4B Q4_K_M 搭配 INT8 语义检索与 CLIP 视觉模型按需加载。",
            }
        } else {
            QuantizationTier {
                label: "紧凑内存配置 · 超轻量量化优先",
                quant_tag: "Q4_0 / INT8",
                max_params_hint: "≤ 3B 参数",
                summary: "建议优先部署 INT8 嵌入/视觉小模型与 Q4_0 轻量语言模型，并启用 60 秒自动卸载。",
            }
        }
    }
}

/// Supported local model weight serialization formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ModelFormat {
    Gguf,
    Onnx,
    Safetensors,
    Bin,
}

impl ModelFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Gguf => "GGUF",
            Self::Onnx => "ONNX",
            Self::Safetensors => "SafeTensors",
            Self::Bin => "BIN",
        }
    }
}

/// Functional role inferred from weight filename / directory metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ModelRole {
    Llm,
    Embedding,
    Vision,
    Asr,
}

impl ModelRole {
    pub const ALL: &'static [ModelRole] = &[Self::Llm, Self::Embedding, Self::Vision, Self::Asr];

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Llm => "LLM",
            Self::Embedding => "Embedding",
            Self::Vision => "Vision",
            Self::Asr => "ASR",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Llm => "对话推理 (LLM)",
            Self::Embedding => "语义向量 (Embedding)",
            Self::Vision => "多模态视觉 (Vision)",
            Self::Asr => "语音识别 (ASR)",
        }
    }
}

/// A discovered local model weight file on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalModelFile {
    pub name: String,
    pub path: PathBuf,
    pub source_dir: PathBuf,
    pub format: ModelFormat,
    pub quantization: String,
    pub role: ModelRole,
    pub size_bytes: u64,
}

/// Curated TandemOS recommended local model catalog entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecommendedModel {
    pub id: &'static str,
    pub display_name: &'static str,
    pub role: ModelRole,
    pub format: ModelFormat,
    pub quantization: &'static str,
    pub footprint_label: &'static str,
    pub min_ram_gib: u32,
    pub integration_role: &'static str,
    pub expected_filename: &'static str,
    pub match_tokens: &'static [&'static str],
}

/// Recommended catalog item cross-referenced against currently installed local weights.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecommendedModelStatus {
    pub model: RecommendedModel,
    pub installed_file: Option<LocalModelFile>,
}

/// Preferred inference execution backend persisted in `models.json`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InferenceBackend {
    #[default]
    Auto,
    Cpu,
    Cuda,
    Vulkan,
}

impl InferenceBackend {
    pub const ALL: &'static [InferenceBackend] =
        &[Self::Auto, Self::Cpu, Self::Cuda, Self::Vulkan];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "自动 (Auto)",
            Self::Cpu => "CPU",
            Self::Cuda => "CUDA",
            Self::Vulkan => "Vulkan",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Cpu => "CPU",
            Self::Cuda => "CUDA",
            Self::Vulkan => "Vulkan",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Auto => "自动选择最优硬件后端（优先 CUDA / Vulkan GPU，否则多线程 CPU）",
            Self::Cpu => "纯 CPU 多线程推理（不占用显存，适合通用桌面与轻量任务）",
            Self::Cuda => "NVIDIA CUDA 加速推理（需要 NVIDIA 专有驱动与 CUDA 运行时）",
            Self::Vulkan => "Vulkan Compute 跨厂商 GPU 加速（支持 AMD / Intel / NVIDIA）",
        }
    }
}

/// Standard idle auto-unload presets `(seconds, short_label, description)`.
pub const IDLE_UNLOAD_PRESETS: &[(u64, &str, &str)] = &[
    (60, "60s", "空闲 60 秒后自动释放权重内存与显存，最大程度节省桌面资源"),
    (300, "5m", "空闲 5 分钟后自动卸载（默认推荐，平衡二次唤醒速度与内存占用）"),
    (0, "常驻", "模型加载后常驻内存不自动卸载，适合连续高频 AI 调用"),
];

/// Persistent runtime configuration stored in `~/.config/tandem/models.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelRuntimeConfig {
    pub active_llm: Option<String>,
    pub active_embedding: Option<String>,
    pub active_vision: Option<String>,
    pub active_asr: Option<String>,
    pub backend: InferenceBackend,
    pub idle_unload_secs: u64,
    pub max_threads: usize,
    pub mutex_lock_enabled: bool,
}

impl Default for ModelRuntimeConfig {
    fn default() -> Self {
        Self {
            active_llm: None,
            active_embedding: None,
            active_vision: None,
            active_asr: None,
            backend: InferenceBackend::Auto,
            idle_unload_secs: 300,
            max_threads: (default_cpu_cores() / 2).clamp(1, 16),
            mutex_lock_enabled: true,
        }
    }
}

impl ModelRuntimeConfig {
    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read(path) {
            Ok(bytes) => {
                let mut cfg: Self = serde_json::from_slice(&bytes)
                    .map_err(|err| format!("解析 {} 失败: {err}", path.display()))?;
                cfg.max_threads = cfg.max_threads.clamp(1, 64);
                Ok(cfg)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(format!("读取 {} 失败: {err}", path.display())),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path
            .parent()
            .ok_or_else(|| format!("无效的配置文件路径: {}", path.display()))?;
        fs::create_dir_all(parent)
            .map_err(|err| format!("创建配置目录 {} 失败: {err}", parent.display()))?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)
            .map_err(|err| format!("创建临时配置文件失败: {err}"))?;
        let payload = serde_json::to_vec_pretty(self)
            .map_err(|err| format!("序列化模型配置失败: {err}"))?;
        tmp.write_all(&payload)
            .and_then(|_| tmp.write_all(b"\n"))
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|err| format!("写入临时配置文件失败: {err}"))?;
        tmp.persist(path)
            .map_err(|err| format!("保存 {} 失败: {}", path.display(), err.error))?;
        Ok(())
    }

    pub fn active_for_role(&self, role: ModelRole) -> Option<&str> {
        match role {
            ModelRole::Llm => self.active_llm.as_deref(),
            ModelRole::Embedding => self.active_embedding.as_deref(),
            ModelRole::Vision => self.active_vision.as_deref(),
            ModelRole::Asr => self.active_asr.as_deref(),
        }
    }

    pub fn set_active_for_role(&mut self, role: ModelRole, path: Option<String>) {
        match role {
            ModelRole::Llm => self.active_llm = path,
            ModelRole::Embedding => self.active_embedding = path,
            ModelRole::Vision => self.active_vision = path,
            ModelRole::Asr => self.active_asr = path,
        }
    }

    pub fn is_active_model(&self, model: &LocalModelFile) -> bool {
        let target = model.path.to_string_lossy();
        self.active_for_role(model.role) == Some(target.as_ref())
    }

    pub fn set_max_threads(&mut self, threads: usize) {
        self.max_threads = threads.clamp(1, 64);
    }
}

/// Config path for `~/.config/tandem/models.json` (honoring `XDG_CONFIG_HOME`).
pub fn config_path() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|dir| dir.join("tandem/models.json"))
}

/// Primary writable user model weight directory (`~/.local/share/tandem/models`).
pub fn primary_user_model_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::files::home_dir().join(".local/share"))
        .join("tandem/models")
}

/// Standard TandemOS local model search directories.
pub fn default_model_dirs() -> Vec<PathBuf> {
    vec![
        primary_user_model_dir(),
        PathBuf::from("/usr/share/tandem/models"),
        crate::files::home_dir().join("models"),
    ]
}

/// Format idle unload duration as concise Chinese text.
pub fn idle_unload_label(secs: u64) -> String {
    match secs {
        0 => "常驻".to_string(),
        60 => "60 秒".to_string(),
        300 => "5 分钟".to_string(),
        other => format!("{other} 秒"),
    }
}

/// Shorten `$HOME` prefix in display paths to `~`.
pub fn shorten_home_path(path: &Path) -> String {
    let home = crate::files::home_dir();
    if let Ok(rel) = path.strip_prefix(&home) {
        if rel.as_os_str().is_empty() {
            "~".to_string()
        } else {
            format!("~/{}", rel.display())
        }
    } else {
        path.display().to_string()
    }
}

/// Pure parser for CPU model name from Linux `/proc/cpuinfo`.
pub fn parse_cpuinfo_model(content: &str) -> Option<String> {
    for line in content.lines() {
        if let Some((key, val)) = line.split_once(':')
            && key.trim().eq_ignore_ascii_case("model name")
        {
            let cleaned = val.trim();
            if !cleaned.is_empty() {
                return Some(cleaned.to_string());
            }
        }
    }
    for fallback_key in ["Model", "Hardware", "Processor"] {
        for line in content.lines() {
            if let Some((key, val)) = line.split_once(':')
                && key.trim().eq_ignore_ascii_case(fallback_key)
            {
                let cleaned = val.trim();
                if !cleaned.is_empty() {
                    return Some(cleaned.to_string());
                }
            }
        }
    }
    None
}

/// Pure parser counting logical processor entries in Linux `/proc/cpuinfo`.
pub fn parse_cpuinfo_cores(content: &str) -> usize {
    content
        .lines()
        .filter(|line| {
            line.split_once(':')
                .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case("processor"))
        })
        .count()
}

/// Pure parser for `(total_ram_bytes, available_ram_bytes)` from Linux `/proc/meminfo`.
pub fn parse_meminfo(content: &str) -> (u64, u64) {
    let mut total_kb: u64 = 0;
    let mut avail_kb: Option<u64> = None;
    let mut free_kb: u64 = 0;
    let mut buffers_kb: u64 = 0;
    let mut cached_kb: u64 = 0;

    for line in content.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let Some(kb) = rest
            .split_whitespace()
            .next()
            .and_then(|num| num.parse::<u64>().ok())
        else {
            continue;
        };
        match key.trim() {
            "MemTotal" => total_kb = kb,
            "MemAvailable" => avail_kb = Some(kb),
            "MemFree" => free_kb = kb,
            "Buffers" => buffers_kb = kb,
            "Cached" => cached_kb = kb,
            _ => {}
        }
    }

    let total_bytes = total_kb.saturating_mul(1024);
    let fallback_avail_kb = free_kb.saturating_add(buffers_kb).saturating_add(cached_kb);
    let available_bytes = avail_kb
        .unwrap_or(fallback_avail_kb)
        .saturating_mul(1024)
        .min(total_bytes);
    (total_bytes, available_bytes)
}

enum CsvMemField {
    Bytes(u64),
    NotAvailable,
    Invalid,
}

fn parse_nvidia_mib_field(raw: &str) -> CsvMemField {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return CsvMemField::Invalid;
    }
    let upper = trimmed.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "[N/A]" | "N/A" | "[NOT SUPPORTED]" | "NOT SUPPORTED" | "NA"
    ) {
        return CsvMemField::NotAvailable;
    }
    if let Ok(mib) = trimmed.parse::<u64>() {
        return CsvMemField::Bytes(mib.saturating_mul(1024 * 1024));
    }
    if let Ok(mib_f) = trimmed.parse::<f64>()
        && mib_f.is_finite()
        && mib_f >= 0.0
    {
        return CsvMemField::Bytes((mib_f * 1024.0 * 1024.0).round() as u64);
    }
    CsvMemField::Invalid
}

/// Pure parser for `nvidia-smi --query-gpu=name,memory.total,memory.used --format=csv,noheader,nounits`.
pub fn parse_nvidia_smi_csv(output: &str) -> Vec<GpuDevice> {
    let mut gpus = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = trimmed.rsplitn(3, ',').collect();
        if parts.len() != 3 {
            continue;
        }
        let name = parts[2].trim();
        if name.is_empty() {
            continue;
        }
        let total = match parse_nvidia_mib_field(parts[1]) {
            CsvMemField::Bytes(b) => Some(b),
            CsvMemField::NotAvailable => None,
            CsvMemField::Invalid => continue,
        };
        let used = match parse_nvidia_mib_field(parts[0]) {
            CsvMemField::Bytes(b) => Some(b),
            CsvMemField::NotAvailable => None,
            CsvMemField::Invalid => continue,
        };
        gpus.push(GpuDevice {
            name: name.to_string(),
            vendor: "NVIDIA".to_string(),
            vram_total_bytes: total,
            vram_used_bytes: used,
            source: "nvidia-smi".to_string(),
        });
    }
    gpus
}

fn vendor_name_from_pci_id(hex_id: &str) -> &'static str {
    match hex_id.trim().to_ascii_lowercase().as_str() {
        "0x10de" => "NVIDIA",
        "0x1002" => "AMD",
        "0x8086" => "Intel",
        "0x1af4" => "VirtIO",
        "0x15ad" => "VMware",
        "0x1414" => "Microsoft",
        "0x1a03" => "ASPEED",
        "0x1d94" => "Hygon",
        "0x0731" => "Jingjia",
        _ => "GPU",
    }
}

/// Scan a Linux DRM sysfs root (typically `/sys/class/drm`) for `cardN/device` adapters.
pub fn scan_drm_gpus_in(drm_root: &Path) -> Vec<GpuDevice> {
    let Ok(entries) = fs::read_dir(drm_root) else {
        return Vec::new();
    };
    let mut card_dirs: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let fname = entry.file_name().to_string_lossy().to_string();
            let suffix = fname.strip_prefix("card")?;
            if !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()) {
                Some((fname, entry.path()))
            } else {
                None
            }
        })
        .collect();
    card_dirs.sort_by(|a, b| a.0.cmp(&b.0));

    let mut gpus = Vec::new();
    for (card_name, card_path) in card_dirs {
        let dev_dir = card_path.join("device");
        if !dev_dir.is_dir() {
            continue;
        }
        let vendor_hex = fs::read_to_string(dev_dir.join("vendor"))
            .ok()
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let device_hex = fs::read_to_string(dev_dir.join("device"))
            .ok()
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let vendor = vendor_name_from_pci_id(&vendor_hex).to_string();

        let driver = fs::read_to_string(dev_dir.join("uevent"))
            .ok()
            .and_then(|uevent| {
                uevent.lines().find_map(|l| {
                    l.strip_prefix("DRIVER=")
                        .map(|v| v.trim().to_string())
                        .filter(|v| !v.is_empty())
                })
            });

        let explicit_name = fs::read_to_string(dev_dir.join("product_name"))
            .or_else(|_| fs::read_to_string(dev_dir.join("label")))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let name = if let Some(product) = explicit_name {
            product
        } else {
            let base = match vendor.as_str() {
                "AMD" => "AMD Radeon Graphics",
                "Intel" => "Intel Graphics",
                "NVIDIA" => "NVIDIA GPU",
                "VirtIO" => "VirtIO GPU",
                other => other,
            };
            match (device_hex.is_empty(), driver.as_deref()) {
                (false, Some(drv)) => format!("{base} ({device_hex} · {drv})"),
                (false, None) => format!("{base} ({device_hex})"),
                (true, Some(drv)) => format!("{base} ({card_name} · {drv})"),
                (true, None) => format!("{base} ({card_name})"),
            }
        };

        let vram_total_bytes = fs::read_to_string(dev_dir.join("mem_info_vram_total"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok());
        let vram_used_bytes = fs::read_to_string(dev_dir.join("mem_info_vram_used"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok());

        gpus.push(GpuDevice {
            name,
            vendor,
            vram_total_bytes,
            vram_used_bytes,
            source: "sysfs/drm".to_string(),
        });
    }
    gpus
}

/// Detect whether any Vulkan ICD manifest JSON file exists under the given directories.
pub fn detect_vulkan_icd_in(dirs: &[&Path]) -> bool {
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            {
                return true;
            }
        }
    }
    false
}

fn default_cpu_cores() -> usize {
    std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
}

/// Probe real local Linux hardware compute capabilities (should run on a background thread).
pub fn probe_compute_profile() -> ComputeProfile {
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let cpu_model = parse_cpuinfo_model(&cpuinfo).unwrap_or_else(|| "Linux 处理器".to_string());
    let parsed_cores = parse_cpuinfo_cores(&cpuinfo);
    let cpu_cores = if parsed_cores > 0 {
        parsed_cores
    } else {
        default_cpu_cores()
    };

    let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let (total_ram_bytes, available_ram_bytes) = parse_meminfo(&meminfo);

    let nvidia_gpus = command_with_timeout(
        "nvidia-smi",
        &[
            "--query-gpu=name,memory.total,memory.used",
            "--format=csv,noheader,nounits",
        ],
        NVIDIA_SMI_TIMEOUT,
    )
    .ok()
    .map(|out| parse_nvidia_smi_csv(&out.stdout))
    .unwrap_or_default();

    let drm_gpus = scan_drm_gpus_in(Path::new("/sys/class/drm"));
    let gpus = if !nvidia_gpus.is_empty() {
        let mut merged = nvidia_gpus;
        for gpu in drm_gpus {
            if !gpu.vendor.eq_ignore_ascii_case("NVIDIA") {
                merged.push(gpu);
            }
        }
        merged
    } else {
        drm_gpus
    };

    let user_vulkan_icd = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::files::home_dir().join(".local/share"))
        .join("vulkan/icd.d");
    let vulkan_icd_present = detect_vulkan_icd_in(&[
        Path::new("/usr/share/vulkan/icd.d"),
        Path::new("/etc/vulkan/icd.d"),
        user_vulkan_icd.as_path(),
    ]);

    ComputeProfile {
        cpu_model,
        cpu_cores,
        total_ram_bytes,
        available_ram_bytes,
        gpus,
        vulkan_icd_present,
    }
}

/// Infer model serialization format from file extension.
pub fn infer_model_format(path: &Path) -> Option<ModelFormat> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "gguf" => Some(ModelFormat::Gguf),
        "onnx" => Some(ModelFormat::Onnx),
        "safetensors" => Some(ModelFormat::Safetensors),
        "bin" => Some(ModelFormat::Bin),
        _ => None,
    }
}

fn contains_delimited_tag(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let needle_len = needle.len();
    if needle_len == 0 || needle_len > bytes.len() {
        return false;
    }
    let mut start = 0;
    while let Some(offset) = haystack[start..].find(needle) {
        let pos = start + offset;
        let end = pos + needle_len;
        let left_ok = pos == 0 || !bytes[pos - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = pos + 1;
    }
    false
}

/// Infer quantization tag (e.g. `Q4_K_M`, `INT8`, `FP16`) from a model filename or directory name.
pub fn infer_quantization(file_name: &str) -> String {
    let normalized: String = file_name
        .chars()
        .map(|c| {
            if c == '-' {
                '_'
            } else {
                c.to_ascii_uppercase()
            }
        })
        .collect();

    const PATTERNS: &[(&str, &str)] = &[
        ("IQ1_S", "IQ1_S"),
        ("IQ1_M", "IQ1_M"),
        ("IQ2_XXS", "IQ2_XXS"),
        ("IQ2_XS", "IQ2_XS"),
        ("IQ2_S", "IQ2_S"),
        ("IQ2_M", "IQ2_M"),
        ("IQ3_XXS", "IQ3_XXS"),
        ("IQ3_XS", "IQ3_XS"),
        ("IQ3_S", "IQ3_S"),
        ("IQ3_M", "IQ3_M"),
        ("IQ4_XS", "IQ4_XS"),
        ("IQ4_NL", "IQ4_NL"),
        ("Q2_K_S", "Q2_K_S"),
        ("Q2_K", "Q2_K"),
        ("Q3_K_S", "Q3_K_S"),
        ("Q3_K_M", "Q3_K_M"),
        ("Q3_K_L", "Q3_K_L"),
        ("Q4_K_S", "Q4_K_S"),
        ("Q4_K_M", "Q4_K_M"),
        ("Q4_0", "Q4_0"),
        ("Q4_1", "Q4_1"),
        ("Q5_K_S", "Q5_K_S"),
        ("Q5_K_M", "Q5_K_M"),
        ("Q5_0", "Q5_0"),
        ("Q5_1", "Q5_1"),
        ("Q6_K", "Q6_K"),
        ("Q8_0", "Q8_0"),
        ("QINT8", "QINT8"),
        ("QUINT8", "QUINT8"),
        ("UINT8", "UINT8"),
        ("INT8", "INT8"),
        ("INT4", "INT4"),
        ("BF16", "BF16"),
        ("FP16", "FP16"),
        ("F16", "FP16"),
        ("FP32", "FP32"),
        ("F32", "FP32"),
        ("FP8", "FP8"),
        ("Q8", "Q8"),
        ("Q4", "Q4"),
    ];

    for &(pattern, canonical) in PATTERNS {
        if contains_delimited_tag(&normalized, pattern) {
            return canonical.to_string();
        }
    }
    "未标注".to_string()
}

/// Infer functional role (`LLM` / `Embedding` / `Vision` / `ASR`) from filename and parent path.
pub fn infer_model_role(file_name: &str, parent_hint: &str) -> ModelRole {
    let combined = format!("{parent_hint} {file_name}").to_ascii_lowercase();

    const ASR_SUBSTRINGS: &[&str] = &[
        "whisper",
        "sensevoice",
        "paraformer",
        "funasr",
        "wav2vec",
        "sherpa",
    ];
    if ASR_SUBSTRINGS.iter().any(|kw| combined.contains(kw))
        || contains_delimited_tag(&combined, "asr")
        || contains_delimited_tag(&combined, "stt")
    {
        return ModelRole::Asr;
    }

    const VISION_SUBSTRINGS: &[&str] = &[
        "clip",
        "siglip",
        "llava",
        "mmproj",
        "paddleocr",
        "florence",
        "vision",
        "yolov",
    ];
    if VISION_SUBSTRINGS.iter().any(|kw| combined.contains(kw))
        || contains_delimited_tag(&combined, "vit")
        || contains_delimited_tag(&combined, "vl")
        || contains_delimited_tag(&combined, "ocr")
        || contains_delimited_tag(&combined, "yolo")
        || contains_delimited_tag(&combined, "dino")
        || contains_delimited_tag(&combined, "sam")
    {
        return ModelRole::Vision;
    }

    const EMBED_SUBSTRINGS: &[&str] = &[
        "bge",
        "embed",
        "m3e",
        "minilm",
        "rerank",
        "text2vec",
        "nomic",
        "jina",
    ];
    if EMBED_SUBSTRINGS.iter().any(|kw| combined.contains(kw))
        || contains_delimited_tag(&combined, "e5")
        || contains_delimited_tag(&combined, "gte")
    {
        return ModelRole::Embedding;
    }

    ModelRole::Llm
}

/// Scan local model directories recursively (bounded depth) for `.gguf`, `.onnx`,
/// `.safetensors`, and `.bin` weight files.
pub fn scan_model_dirs(dirs: &[PathBuf]) -> Vec<LocalModelFile> {
    let mut results = Vec::new();
    let mut seen_paths = HashSet::new();

    for root in dirs {
        if !root.is_dir() {
            continue;
        }
        let mut queue = VecDeque::new();
        queue.push_back((root.clone(), 0usize));
        let mut visited_dirs = 0usize;

        while let Some((dir, depth)) = queue.pop_front() {
            if visited_dirs >= MAX_SCAN_DIRS_PER_ROOT {
                break;
            }
            visited_dirs += 1;

            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let fname = entry.file_name().to_string_lossy().to_string();
                if fname.starts_with('.') {
                    continue;
                }
                let path = entry.path();
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                if file_type.is_dir() {
                    if depth < MAX_SCAN_DEPTH {
                        queue.push_back((path, depth + 1));
                    }
                    continue;
                }
                if !file_type.is_file() && !file_type.is_symlink() {
                    continue;
                }
                let Ok(meta) = fs::metadata(&path) else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let Some(format) = infer_model_format(&path) else {
                    continue;
                };
                let dedup_key = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                if !seen_paths.insert(dedup_key) {
                    continue;
                }

                let parent_hint = path
                    .parent()
                    .and_then(|p| p.strip_prefix(root).ok())
                    .map(|rel| rel.to_string_lossy().to_string())
                    .unwrap_or_default();
                let mut quantization = infer_quantization(&fname);
                if quantization == "未标注" && !parent_hint.is_empty() {
                    quantization = infer_quantization(&parent_hint);
                }
                let role = infer_model_role(&fname, &parent_hint);

                results.push(LocalModelFile {
                    name: fname,
                    path,
                    source_dir: root.clone(),
                    format,
                    quantization,
                    role,
                    size_bytes: meta.len(),
                });
            }
        }
    }

    results.sort_by(|a, b| {
        a.role
            .cmp(&b.role)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
            .then_with(|| a.path.cmp(&b.path))
    });
    results
}

/// Curated TandemOS recommended local model registry.
pub fn recommended_catalog() -> Vec<RecommendedModel> {
    vec![
        RecommendedModel {
            id: "qwen3-4b-instruct",
            display_name: "Qwen3-4B-Instruct",
            role: ModelRole::Llm,
            format: ModelFormat::Gguf,
            quantization: "Q4_K_M",
            footprint_label: "约 2.6 GB",
            min_ram_gib: 8,
            integration_role: "TandemOS 全局 AI 任务规划、意图分解、文档摘要与本地对话引擎",
            expected_filename: "Qwen3-4B-Instruct-Q4_K_M.gguf",
            match_tokens: &["qwen3", "4b"],
        },
        RecommendedModel {
            id: "bge-small-zh-v1.5",
            display_name: "BGE-small-zh-v1.5",
            role: ModelRole::Embedding,
            format: ModelFormat::Onnx,
            quantization: "INT8",
            footprint_label: "约 95 MB",
            min_ram_gib: 2,
            integration_role: "桌面文件语义检索、手记知识库与剪贴板历史本地向量化索引",
            expected_filename: "bge-small-zh-v1.5-int8.onnx",
            match_tokens: &["bge", "small"],
        },
        RecommendedModel {
            id: "chinese-clip-vit-b16",
            display_name: "Chinese-CLIP ViT-B/16",
            role: ModelRole::Vision,
            format: ModelFormat::Onnx,
            quantization: "INT8",
            footprint_label: "约 380 MB",
            min_ram_gib: 4,
            integration_role: "桌面截图内容理解、本地相册图文语义检索与视觉上下文感知",
            expected_filename: "chinese-clip-vit-b16-int8.onnx",
            match_tokens: &["clip"],
        },
        RecommendedModel {
            id: "whisper-small-zh",
            display_name: "Whisper-small-zh",
            role: ModelRole::Asr,
            format: ModelFormat::Gguf,
            quantization: "Q5_K_M",
            footprint_label: "约 190 MB",
            min_ram_gib: 4,
            integration_role: "离线中文语音听写、会议音频转写与系统级语音快捷指令",
            expected_filename: "whisper-small-zh-q5_k_m.gguf",
            match_tokens: &["whisper", "small"],
        },
    ]
}

/// Cross-reference curated TandemOS recommended models against scanned local weights.
pub fn resolve_recommended_models(installed: &[LocalModelFile]) -> Vec<RecommendedModelStatus> {
    recommended_catalog()
        .into_iter()
        .map(|model| {
            let matched = installed
                .iter()
                .find(|file| {
                    if file.role != model.role {
                        return false;
                    }
                    let path_lower = file.path.to_string_lossy().to_ascii_lowercase();
                    model
                        .match_tokens
                        .iter()
                        .all(|token| path_lower.contains(token))
                })
                .cloned();
            RecommendedModelStatus {
                model,
                installed_file: matched,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nvidia_smi_csv_including_multi_gpu_and_na_fields() {
        let sample = "\
NVIDIA GeForce RTX 4070, 12288, 1536
NVIDIA RTX A2000 8GB Laptop GPU, 8192, [N/A]
NVIDIA-SMI has failed, because it couldn't communicate, with the driver
   
Tesla T4, 15360, 0
";
        let gpus = parse_nvidia_smi_csv(sample);
        assert_eq!(gpus.len(), 3);
        assert_eq!(gpus[0].name, "NVIDIA GeForce RTX 4070");
        assert_eq!(gpus[0].vendor, "NVIDIA");
        assert_eq!(gpus[0].vram_total_bytes, Some(12288 * 1024 * 1024));
        assert_eq!(gpus[0].vram_used_bytes, Some(1536 * 1024 * 1024));
        assert!((gpus[0].vram_usage_fraction().unwrap() - 0.125).abs() < 1e-4);

        assert_eq!(gpus[1].name, "NVIDIA RTX A2000 8GB Laptop GPU");
        assert_eq!(gpus[1].vram_total_bytes, Some(8192 * 1024 * 1024));
        assert_eq!(gpus[1].vram_used_bytes, None);
        assert_eq!(gpus[1].vram_usage_fraction(), None);

        assert_eq!(gpus[2].name, "Tesla T4");
        assert_eq!(gpus[2].vram_used_bytes, Some(0));
    }

    #[test]
    fn parses_cpuinfo_and_meminfo_accurately() {
        let cpuinfo = "\
processor\t: 0
vendor_id\t: AuthenticAMD
model name\t: Hygon C86-4G 3450M 16-Core Processor
processor\t: 1
model name\t: Hygon C86-4G 3450M 16-Core Processor
";
        assert_eq!(
            parse_cpuinfo_model(cpuinfo).as_deref(),
            Some("Hygon C86-4G 3450M 16-Core Processor")
        );
        assert_eq!(parse_cpuinfo_cores(cpuinfo), 2);

        let arm_cpuinfo = "processor : 0\nModel\t\t: Raspberry Pi 5 Model B\n";
        assert_eq!(
            parse_cpuinfo_model(arm_cpuinfo).as_deref(),
            Some("Raspberry Pi 5 Model B")
        );
        assert_eq!(parse_cpuinfo_model(""), None);

        let meminfo = "\
MemTotal:       16384000 kB
MemFree:         2048000 kB
MemAvailable:   10240000 kB
Buffers:          512000 kB
Cached:          4096000 kB
";
        let (total, avail) = parse_meminfo(meminfo);
        assert_eq!(total, 16_384_000 * 1024);
        assert_eq!(avail, 10_240_000 * 1024);

        let legacy_meminfo = "MemTotal: 8192000 kB\nMemFree: 1000000 kB\nBuffers: 500000 kB\nCached: 2000000 kB\n";
        let (total2, avail2) = parse_meminfo(legacy_meminfo);
        assert_eq!(total2, 8_192_000 * 1024);
        assert_eq!(avail2, 3_500_000 * 1024);
    }

    #[test]
    fn scans_synthetic_drm_gpus_and_vulkan_icd() {
        let dir = tempfile::tempdir().unwrap();
        let card0_dev = dir.path().join("card0/device");
        fs::create_dir_all(&card0_dev).unwrap();
        fs::write(card0_dev.join("vendor"), "0x1002\n").unwrap();
        fs::write(card0_dev.join("device"), "0x744c\n").unwrap();
        fs::write(card0_dev.join("uevent"), "DRIVER=amdgpu\nPCI_ID=1002:744C\n").unwrap();
        fs::write(card0_dev.join("mem_info_vram_total"), "8589934592\n").unwrap();
        fs::write(card0_dev.join("mem_info_vram_used"), "1073741824\n").unwrap();
        // Connector symlink-like directory must be ignored
        fs::create_dir_all(dir.path().join("card0-DP-1/device")).unwrap();
        fs::create_dir_all(dir.path().join("renderD128/device")).unwrap();

        let gpus = scan_drm_gpus_in(dir.path());
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].vendor, "AMD");
        assert!(gpus[0].name.contains("0x744c"));
        assert!(gpus[0].name.contains("amdgpu"));
        assert_eq!(gpus[0].vram_total_bytes, Some(8_589_934_592));
        assert_eq!(gpus[0].vram_used_bytes, Some(1_073_741_824));

        let icd_dir = tempfile::tempdir().unwrap();
        assert!(!detect_vulkan_icd_in(&[icd_dir.path()]));
        fs::write(icd_dir.path().join("radeon_icd.x86_64.json"), "{}").unwrap();
        assert!(detect_vulkan_icd_in(&[icd_dir.path()]));
    }

    #[test]
    fn infers_quantization_and_role_from_filenames() {
        assert_eq!(infer_quantization("Qwen3-4B-Instruct-Q4_K_M.gguf"), "Q4_K_M");
        assert_eq!(infer_quantization("qwen3-4b-q4-k-m.gguf"), "Q4_K_M");
        assert_eq!(infer_quantization("bge-small-zh-v1.5-int8.onnx"), "INT8");
        assert_eq!(infer_quantization("chinese-clip-vit-b16-fp16.onnx"), "FP16");
        assert_eq!(infer_quantization("whisper-small-zh-f16.gguf"), "FP16");
        assert_eq!(infer_quantization("llama-3.2-3b-bf16.safetensors"), "BF16");
        assert_eq!(infer_quantization("gemma-2b-q8_0.bin"), "Q8_0");
        assert_eq!(infer_quantization("本地中文-Qwen3-4B-Q4_K_M.gguf"), "Q4_K_M");
        assert_eq!(infer_quantization("plain-weights.onnx"), "未标注");

        assert_eq!(
            infer_model_role("Qwen3-4B-Instruct-Q4_K_M.gguf", ""),
            ModelRole::Llm
        );
        assert_eq!(
            infer_model_role("bge-small-zh-v1.5-int8.onnx", ""),
            ModelRole::Embedding
        );
        assert_eq!(
            infer_model_role("model_int8.onnx", "chinese-clip-vit-b16"),
            ModelRole::Vision
        );
        assert_eq!(
            infer_model_role("qwen2.5-vl-3b-q4_k_m.gguf", ""),
            ModelRole::Vision
        );
        assert_eq!(
            infer_model_role("视觉模型-vl-int8.onnx", ""),
            ModelRole::Vision
        );
        assert_eq!(
            infer_model_role("whisper-small-zh-q5_k_m.gguf", ""),
            ModelRole::Asr
        );
    }

    #[test]
    fn scans_model_dirs_and_cross_references_recommended_catalog() {
        let root = tempfile::tempdir().unwrap();
        let nested_bge = root.path().join("bge-small-zh-v1.5");
        fs::create_dir_all(&nested_bge).unwrap();

        let qwen_path = root.path().join("Qwen3-4B-Instruct-Q4_K_M.gguf");
        let bge_path = nested_bge.join("model_int8.onnx");
        let whisper_path = root.path().join("whisper-small-zh-q5_k_m.gguf");
        let ignored_txt = root.path().join("README.txt");
        let hidden_gguf = root.path().join(".hidden-model.gguf");

        fs::write(&qwen_path, [0u8; 64]).unwrap();
        fs::write(&bge_path, [0u8; 32]).unwrap();
        fs::write(&whisper_path, [0u8; 48]).unwrap();
        fs::write(&ignored_txt, "not a model").unwrap();
        fs::write(&hidden_gguf, "hidden").unwrap();

        // Duplicate directory entry should not emit duplicate files
        let scanned = scan_model_dirs(&[root.path().to_path_buf(), root.path().to_path_buf()]);
        assert_eq!(scanned.len(), 3);
        assert_eq!(scanned[0].role, ModelRole::Llm);
        assert_eq!(scanned[0].format, ModelFormat::Gguf);
        assert_eq!(scanned[0].quantization, "Q4_K_M");
        assert_eq!(scanned[0].size_bytes, 64);

        assert_eq!(scanned[1].role, ModelRole::Embedding);
        assert_eq!(scanned[1].format, ModelFormat::Onnx);
        assert_eq!(scanned[1].quantization, "INT8");

        assert_eq!(scanned[2].role, ModelRole::Asr);
        assert_eq!(scanned[2].quantization, "Q5_K_M");

        let catalog = resolve_recommended_models(&scanned);
        assert_eq!(catalog.len(), 4);
        assert!(catalog[0].installed_file.is_some()); // Qwen3-4B
        assert!(catalog[1].installed_file.is_some()); // BGE-small-zh
        assert!(catalog[2].installed_file.is_none()); // Chinese-CLIP missing
        assert!(catalog[3].installed_file.is_some()); // Whisper-small-zh
    }

    #[test]
    fn runtime_config_persists_atomically_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("tandem/models.json");

        // Missing file loads default cleanly
        let initial = ModelRuntimeConfig::load(&cfg_path).unwrap();
        assert_eq!(initial.backend, InferenceBackend::Auto);
        assert_eq!(initial.idle_unload_secs, 300);
        assert!(initial.mutex_lock_enabled);
        assert!(initial.max_threads >= 1);

        let mut cfg = initial;
        cfg.set_active_for_role(
            ModelRole::Llm,
            Some("/models/Qwen3-4B-Instruct-Q4_K_M.gguf".into()),
        );
        cfg.set_active_for_role(
            ModelRole::Embedding,
            Some("/models/bge-small-zh-v1.5-int8.onnx".into()),
        );
        cfg.set_active_for_role(
            ModelRole::Vision,
            Some("/models/chinese-clip-vit-b16-int8.onnx".into()),
        );
        cfg.backend = InferenceBackend::Vulkan;
        cfg.idle_unload_secs = 60;
        cfg.set_max_threads(999);
        assert_eq!(cfg.max_threads, 64);
        cfg.set_max_threads(0);
        assert_eq!(cfg.max_threads, 1);
        cfg.set_max_threads(8);
        cfg.mutex_lock_enabled = false;

        cfg.save(&cfg_path).unwrap();
        let loaded = ModelRuntimeConfig::load(&cfg_path).unwrap();
        assert_eq!(loaded, cfg);
        assert_eq!(
            loaded.active_for_role(ModelRole::Llm),
            Some("/models/Qwen3-4B-Instruct-Q4_K_M.gguf")
        );
        assert_eq!(loaded.backend, InferenceBackend::Vulkan);
        assert_eq!(loaded.idle_unload_secs, 60);
        assert_eq!(idle_unload_label(loaded.idle_unload_secs), "60 秒");
        assert_eq!(idle_unload_label(300), "5 分钟");
        assert_eq!(idle_unload_label(0), "常驻");
        assert_eq!(loaded.max_threads, 8);
        assert!(!loaded.mutex_lock_enabled);
    }

    #[test]
    fn recommended_quantization_tier_adapts_to_vram_and_ram() {
        const GIB: u64 = 1024 * 1024 * 1024;
        let high_vram = ComputeProfile {
            cpu_model: "CPU".into(),
            cpu_cores: 16,
            total_ram_bytes: 32 * GIB,
            available_ram_bytes: 20 * GIB,
            gpus: vec![GpuDevice {
                name: "RTX 4090".into(),
                vendor: "NVIDIA".into(),
                vram_total_bytes: Some(24 * GIB),
                vram_used_bytes: Some(2 * GIB),
                source: "nvidia-smi".into(),
            }],
            vulkan_icd_present: true,
        };
        assert_eq!(high_vram.recommended_tier().quant_tag, "Q8_0 / FP16");
        assert!(high_vram.has_nvidia_gpu());

        let cpu_16g = ComputeProfile {
            cpu_model: "CPU".into(),
            cpu_cores: 8,
            total_ram_bytes: 16 * GIB,
            available_ram_bytes: 10 * GIB,
            gpus: Vec::new(),
            vulkan_icd_present: false,
        };
        assert_eq!(cpu_16g.recommended_tier().quant_tag, "Q4_K_M / INT8");
        assert!(!cpu_16g.has_nvidia_gpu());
    }
}
