//! XDG desktop application discovery, native icon lookup, and launch.
//! Extracted from WacOS `catalog.rs` and de-branded for TandemOS.

use gio::prelude::*;
use std::path::PathBuf;

pub const FILES_ID: &str = "tandem-files.desktop";
pub const NOTES_ID: &str = "tandem-notes.desktop";
pub const SETTINGS_ID: &str = "tandem-settings.desktop";
pub const SOFTWARE_ID: &str = "tandem-software.desktop";
pub const MONITOR_ID: &str = "tandem-monitor.desktop";
pub const CAPTURE_ID: &str = "tandem-capture.desktop";
pub const DISKS_ID: &str = "tandem-disks.desktop";
pub const ARCHIVE_ID: &str = "tandem-archive.desktop";
pub const KEYRING_ID: &str = "tandem-keyring.desktop";
pub const PREVIEW_ID: &str = "tandem-preview.desktop";
pub const VIDEOS_ID: &str = "tandem-videos.desktop";
pub const EDITOR_ID: &str = "tandem-editor.desktop";
pub const TASKS_ID: &str = "tandem-tasks.desktop";
pub const CLOCK_ID: &str = "tandem-clock.desktop";
pub const ASSISTANT_ID: &str = "tandem-assistant.desktop";
pub const AUDIT_ID: &str = "tandem-audit.desktop";
pub const MODELS_ID: &str = "tandem-models.desktop";

#[derive(Clone, Debug)]
pub struct Application {
    pub id: String,
    pub name: String,
    pub description: String,
    pub executable: PathBuf,
    pub categories: Vec<String>,
    native: Option<gio::AppInfo>,
}

impl Application {
    pub fn files() -> Self {
        Self {
            id: FILES_ID.into(),
            name: "Files".into(),
            description: "TandemOS 文件与工作区".into(),
            executable: PathBuf::new(),
            categories: vec!["Utility".into(), "FileManager".into()],
            native: None,
        }
    }

    pub fn notes() -> Self {
        Self {
            id: NOTES_ID.into(),
            name: "Notes".into(),
            description: "TandemOS 手记与文档".into(),
            executable: PathBuf::new(),
            categories: vec!["Office".into(), "TextEditor".into()],
            native: None,
        }
    }

    pub fn settings() -> Self {
        Self {
            id: SETTINGS_ID.into(),
            name: "Settings".into(),
            description: "TandemOS 外观、窗控与系统设置".into(),
            executable: PathBuf::new(),
            categories: vec!["Settings".into()],
            native: None,
        }
    }

    pub fn software() -> Self {
        Self {
            id: SOFTWARE_ID.into(),
            name: "软件中心".into(),
            description: "Software · 应用安装、APT/Flatpak 浏览与系统更新".into(),
            executable: PathBuf::new(),
            categories: vec!["System".into(), "Settings".into()],
            native: None,
        }
    }

    pub fn monitor() -> Self {
        Self {
            id: MONITOR_ID.into(),
            name: "系统监视器".into(),
            description: "System Monitor · CPU/内存/网络实时监控与进程管理".into(),
            executable: PathBuf::new(),
            categories: vec!["System".into(), "Monitor".into()],
            native: None,
        }
    }

    pub fn capture() -> Self {
        Self {
            id: CAPTURE_ID.into(),
            name: "截图与录屏".into(),
            description: "Capture · Wayland 区域截图、延时拍摄与屏幕录制".into(),
            executable: PathBuf::new(),
            categories: vec!["Utility".into(), "Graphics".into()],
            native: None,
        }
    }

    pub fn disks() -> Self {
        Self {
            id: DISKS_ID.into(),
            name: "磁盘与存储".into(),
            description: "Disks · 块设备拓扑、分区挂载、弹出与空间分析".into(),
            executable: PathBuf::new(),
            categories: vec!["System".into(), "Utility".into()],
            native: None,
        }
    }

    pub fn archive() -> Self {
        Self {
            id: ARCHIVE_ID.into(),
            name: "归档管理器".into(),
            description: "Archive · 压缩包浏览、解压与 tar/zip 打包".into(),
            executable: PathBuf::new(),
            categories: vec!["Utility".into(), "Archiving".into()],
            native: None,
        }
    }

    pub fn keyring() -> Self {
        Self {
            id: KEYRING_ID.into(),
            name: "密码与密钥".into(),
            description: "Passwords & Keys · SSH/GPG 密钥、网络凭据与密钥环管理".into(),
            executable: PathBuf::new(),
            categories: vec!["System".into(), "Utility".into()],
            native: None,
        }
    }

    pub fn preview() -> Self {
        Self {
            id: PREVIEW_ID.into(),
            name: "通用预览".into(),
            description: "Preview · PDF 文档阅读、图片缩放查看与快速检索".into(),
            executable: PathBuf::new(),
            categories: vec!["Office".into(), "Document".into(), "Graphics".into()],
            native: None,
        }
    }

    pub fn videos() -> Self {
        Self {
            id: VIDEOS_ID.into(),
            name: "视频播放器".into(),
            description: "Videos · 本地视频库、元数据探测与硬件解码播放".into(),
            executable: PathBuf::new(),
            categories: vec!["AudioVideo".into(), "Video".into()],
            native: None,
        }
    }

    pub fn editor() -> Self {
        Self {
            id: EDITOR_ID.into(),
            name: "文本编辑器".into(),
            description: "Text Editor · 轻量多标签文本与代码文件编辑".into(),
            executable: PathBuf::new(),
            categories: vec!["Office".into(), "TextEditor".into(), "Development".into()],
            native: None,
        }
    }

    pub fn tasks() -> Self {
        Self {
            id: TASKS_ID.into(),
            name: "待办与提醒".into(),
            description: "Tasks · 清单分组、优先级与本地到期提醒".into(),
            executable: PathBuf::new(),
            categories: vec!["Office".into(), "Calendar".into(), "Utility".into()],
            native: None,
        }
    }

    pub fn clock() -> Self {
        Self {
            id: CLOCK_ID.into(),
            name: "时钟与专注".into(),
            description: "Clock · 世界时钟、闹钟、番茄专注倒计时与秒表".into(),
            executable: PathBuf::new(),
            categories: vec!["Utility".into(), "Accessories".into()],
            native: None,
        }
    }

    pub fn assistant() -> Self {
        Self {
            id: ASSISTANT_ID.into(),
            name: "AI 任务中心".into(),
            description: "AI Assistant · 意图规划、步骤审批、任务回执与逆序撤销".into(),
            executable: PathBuf::new(),
            categories: vec!["System".into(), "Utility".into(), "Office".into()],
            native: None,
        }
    }

    pub fn audit() -> Self {
        Self {
            id: AUDIT_ID.into(),
            name: "权限与审计".into(),
            description: "Audit · Agent 授权边界、ACI 沙盒插件与操作审计日志".into(),
            executable: PathBuf::new(),
            categories: vec!["System".into(), "Settings".into()],
            native: None,
        }
    }

    pub fn models() -> Self {
        Self {
            id: MODELS_ID.into(),
            name: "本地模型中心".into(),
            description: "Models · Qwen3/BGE/CLIP 权重管理、算力监控与推理后端".into(),
            executable: PathBuf::new(),
            categories: vec!["System".into(), "Development".into()],
            native: None,
        }
    }

    /// All first-party built-in TandemOS applications.
    pub fn all_builtins() -> Vec<Self> {
        vec![
            Self::files(),
            Self::notes(),
            Self::settings(),
            Self::software(),
            Self::monitor(),
            Self::capture(),
            Self::disks(),
            Self::archive(),
            Self::keyring(),
            Self::preview(),
            Self::videos(),
            Self::editor(),
            Self::tasks(),
            Self::clock(),
            Self::assistant(),
            Self::audit(),
            Self::models(),
        ]
    }

    pub fn synthetic(app_id: &str, title: &str) -> Self {
        let name = if !title.trim().is_empty() {
            title.trim().chars().take(20).collect()
        } else {
            app_id
                .rsplit('.')
                .next()
                .unwrap_or(app_id)
                .trim_end_matches(".desktop")
                .to_string()
        };
        Self {
            id: app_id.to_string(),
            name,
            description: app_id.to_string(),
            executable: PathBuf::new(),
            categories: Vec::new(),
            native: None,
        }
    }

    pub fn is_builtin(&self) -> bool {
        self.native.is_none()
    }

    pub fn startup_wm_class(&self) -> Option<String> {
        self.native
            .as_ref()?
            .downcast_ref::<gio::DesktopAppInfo>()
            .and_then(|desktop| desktop.startup_wm_class())
            .filter(|value| !value.is_empty())
            .map(|value| value.to_string())
    }

    pub fn matches(&self, query: &str) -> bool {
        let haystack = format!(
            "{} {} {} {}",
            self.name,
            self.description,
            self.id,
            self.executable.to_string_lossy()
        )
        .to_lowercase();
        query
            .split_whitespace()
            .all(|word| haystack.contains(&word.to_lowercase()))
    }

    pub fn launch(&self) -> Result<(), String> {
        self.native
            .as_ref()
            .ok_or_else(|| "Built-in application is opened by tandem-shell".to_string())?
            .launch(&[], Some(&gio::AppLaunchContext::new()))
            .map_err(|err| err.to_string())
    }

    /// Resolve the application's own native Linux icon via GIO & freedesktop-icons.
    pub fn icon_path(&self, icon_theme: &str) -> Option<PathBuf> {
        let icon = self.native.as_ref()?.icon()?;
        if let Some(file) = icon.downcast_ref::<gio::FileIcon>() {
            return file.file().path().filter(|p| p.is_file());
        }
        if let Some(themed) = icon.downcast_ref::<gio::ThemedIcon>() {
            for name in themed.names() {
                if let Some(path) = freedesktop_icons::lookup(&name)
                    .with_size(64)
                    .with_theme(icon_theme)
                    .with_cache()
                    .find()
                    .or_else(|| freedesktop_icons::lookup(&name).with_size(64).with_cache().find())
                {
                    return Some(path);
                }
            }
        }
        None
    }
}

pub fn discover() -> Vec<Application> {
    let mut apps: Vec<_> = gio::AppInfo::all()
        .into_iter()
        .filter(|app| app.should_show())
        .filter_map(|app| {
            Some(Application {
                id: app.id()?.to_string(),
                name: app.display_name().to_string(),
                description: app.description().map(|s| s.to_string()).unwrap_or_default(),
                executable: app.executable(),
                categories: app
                    .downcast_ref::<gio::DesktopAppInfo>()
                    .and_then(|desktop| desktop.categories())
                    .map(|value| {
                        value
                            .split(';')
                            .filter(|c| !c.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
                native: Some(app),
            })
        })
        .collect();
    apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
    apps
}

/// Choose a practical daily-driver initial Tandem Deck pin list using installed
/// native third-party apps (Chrome, Antigravity/VS Code, Terminal) plus built-ins.
pub fn initial_pins(apps: &[Application]) -> Vec<String> {
    let preferred_groups: &[&[&str]] = &[
        &[
            "google-chrome.desktop",
            "chromium.desktop",
            "firefox-esr.desktop",
            "firefox.desktop",
        ],
        &[
            "antigravity.desktop",
            "antigravity-app.desktop",
            "code.desktop",
            "dev.zed.Zed.desktop",
        ],
        &[
            "foot.desktop",
            "com.mitchellh.ghostty.desktop",
            "Alacritty.desktop",
            "org.gnome.Terminal.desktop",
            "kitty.desktop",
        ],
        &[
            FILES_ID,
            "org.gnome.Nautilus.desktop",
            "thunar.desktop",
            "org.kde.dolphin.desktop",
        ],
        &[NOTES_ID],
        &[SETTINGS_ID],
    ];

    let mut pins = Vec::new();
    for group in preferred_groups {
        if let Some(found) = group.iter().find(|&&candidate| {
            candidate == FILES_ID
                || candidate == NOTES_ID
                || candidate == SETTINGS_ID
                || apps.iter().any(|app| app.id.eq_ignore_ascii_case(candidate))
        }) {
            let resolved = apps
                .iter()
                .find(|app| app.id.eq_ignore_ascii_case(found))
                .map(|app| app.id.clone())
                .unwrap_or_else(|| (*found).to_string());
            if !pins.contains(&resolved) {
                pins.push(resolved);
            }
        }
    }
    pins
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_pins_include_builtins_and_installed_third_party_apps() {
        let apps = vec![
            Application {
                id: "google-chrome.desktop".into(),
                name: "Google Chrome".into(),
                description: String::new(),
                executable: PathBuf::from("/usr/bin/google-chrome"),
                categories: vec!["Network".into()],
                native: None,
            },
            Application {
                id: "foot.desktop".into(),
                name: "Foot".into(),
                description: String::new(),
                executable: PathBuf::from("/usr/bin/foot"),
                categories: vec!["System".into()],
                native: None,
            },
        ];
        let pins = initial_pins(&apps);
        assert_eq!(pins[0], "google-chrome.desktop");
        assert_eq!(pins[1], "foot.desktop");
        assert!(pins.contains(&FILES_ID.to_string()));
        assert!(pins.contains(&SETTINGS_ID.to_string()));
    }

    #[test]
    fn all_builtins_register_17_unique_first_party_apps() {
        let builtins = Application::all_builtins();
        assert_eq!(builtins.len(), 17);
        let mut seen = std::collections::HashSet::new();
        for app in &builtins {
            assert!(app.is_builtin());
            assert!(!app.name.trim().is_empty());
            assert!(!app.description.trim().is_empty());
            assert!(!app.categories.is_empty());
            assert!(seen.insert(app.id.clone()), "duplicate builtin id {}", app.id);
        }
    }
}
