#![forbid(unsafe_code)]
//! TandemOS Standalone Native GPUI Visual System Installer (`tandem-installer`).
//!
//! Designed for Dual-SquashFS Live media (`02-live.squashfs`) so the installed
//! target OS (`01-base.squashfs` / `tandem-shell`) carries zero installer bloat.
//!
//! Features:
//! - Independent full-width 38px top titlebar + 224px frosted step navigation sidebar
//! - Seamless `tandem_glass_v1` `NATIVE_FROST` compositor regions & 8-way CSD resize
//! - 7 single-line steps: 语言与键盘, 网络, 磁盘与加密, 时区, 账户, 确认, 安装
//! - Extensible dropdown menus for XKB keyboard layouts & variants
//! - Unrestricted-length password & LUKS2 passphrase validation (non-empty + match)
//! - Modal destructive confirmation before sending `StartInstall` to `tandem-installd`
//! - Built-in `--mock` mode for 100% zero-risk UI & flow verification on any host

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, CursorStyle, Div, ElementId, FocusHandle,
    Focusable, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, ResizeEdge, SharedString,
    Stateful, TANDEM_GLASS_CORNER_CIRCULAR, TANDEM_GLASS_FLAG_CLEAR_BORDER,
    TANDEM_GLASS_FLAG_DARK, TANDEM_GLASS_MODE_FROST, TandemGlassPiece, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowOptions, div, prelude::*,
    px, rgb, rgba, size,
};
use std::{
    process::Command,
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};
use tandem_core::{
    connectivity::ConnectivityStatus,
    files::format_bytes,
    installer::{
        FirmwareMode, InstallConfig, InstallEvent, InstallStage, InstallerClient, KEYBOARD_LAYOUTS,
        LANGUAGES, SafetyMode, TIMEZONES, TargetDisk, connect_wifi_nmcli, disconnect_wifi_nmcli,
        find_keyboard_layout, find_language_name, mock_disks, probe_disks, set_wifi_radio,
        simulate_mock_install, validate_hostname, validate_username,
    },
    settings::{RendererPreference, ShellSettings, config_path},
    system_status::SystemStatus,
    theme::{DesktopTheme, GlassOpticalSpec, ThemeTokens, WindowControlsStyle},
};

const HEADER_HEIGHT: f32 = 38.0;
const SIDEBAR_WIDTH: f32 = 224.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Step {
    Welcome = 0,
    Network = 1,
    Disk = 2,
    Region = 3,
    Account = 4,
    Summary = 5,
    Install = 6,
}

impl Step {
    const ALL: &'static [Step] = &[
        Self::Welcome,
        Self::Network,
        Self::Disk,
        Self::Region,
        Self::Account,
        Self::Summary,
        Self::Install,
    ];

    fn index(self) -> usize {
        self as usize
    }

    fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::Welcome)
    }

    fn title(self) -> &'static str {
        match self {
            Self::Welcome => "语言与键盘",
            Self::Network => "网络",
            Self::Disk => "磁盘与加密",
            Self::Region => "时区",
            Self::Account => "账户",
            Self::Summary => "确认",
            Self::Install => "安装",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Welcome => "文",
            Self::Network => "◎",
            Self::Disk => "◫",
            Self::Region => "◷",
            Self::Account => "◉",
            Self::Summary => "✓",
            Self::Install => "⇣",
        }
    }

    fn badge_color(self) -> u32 {
        match self {
            Self::Welcome => 0x2F80EDFF,
            Self::Network => 0x0A84FFFF,
            Self::Disk => 0x239F7EFF,
            Self::Region => 0x7C5CFCFF,
            Self::Account => 0xE67E22FF,
            Self::Summary => 0x059669FF,
            Self::Install => 0x2563EBFF,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ActiveField {
    None,
    KeyboardTest,
    WifiPassword,
    LuksPass1,
    LuksPass2,
    FullName,
    Username,
    Hostname,
    UserPass1,
    UserPass2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum OpenDropdown {
    None,
    KeyboardLayout,
    KeyboardVariant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RunStatus {
    Idle,
    Running,
    Done,
    Failed,
}

struct MockWifi {
    ssid: &'static str,
    signal: u8,
    secured: bool,
}

const MOCK_WIFIS: &[MockWifi] = &[
    MockWifi { ssid: "Tandem-Lab-5G", signal: 94, secured: true },
    MockWifi { ssid: "Studio-Office", signal: 72, secured: true },
    MockWifi { ssid: "Guest-Open", signal: 48, secured: false },
];

struct InstallerApp {
    focus_handle: FocusHandle,
    theme: DesktopTheme,
    controls_style: WindowControlsStyle,
    mock_mode: bool,

    step: Step,
    max_visited: usize,
    active_field: ActiveField,
    dropdown: OpenDropdown,
    touched_disk: bool,
    touched_account: bool,
    confirm_modal_open: bool,

    config: InstallConfig,
    disks: Vec<TargetDisk>,
    kb_test_input: String,
    luks_pass_confirm: String,
    user_pass_confirm: String,

    // Wi-Fi state
    wifi_enabled: bool,
    connected_ssid: String,
    wifi_list: Vec<(String, String, u8, bool, bool)>,
    pending_wifi_ssid: String,
    wifi_password_buf: String,

    // Execution state
    run_status: RunStatus,
    current_stage: InstallStage,
    percent: u8,
    stage_message: String,
    logs: Vec<String>,
    show_logs: bool,
    error_text: Option<String>,
    event_rx: Option<Receiver<InstallEvent>>,
}

impl InstallerApp {
    fn new(
        theme: DesktopTheme,
        controls_style: WindowControlsStyle,
        force_mock: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let client = InstallerClient::from_env();
        let mock_mode = force_mock
            || std::env::var("TANDEM_INSTALLER_MOCK").ok().as_deref() == Some("1");

        let (firmware, disks) = if mock_mode {
            (FirmwareMode::Uefi, mock_disks())
        } else if client.socket_exists() {
            client
                .probe_disks()
                .unwrap_or_else(|_| (FirmwareMode::detect(), Vec::new()))
        } else {
            // Safe read-only fallback on developer workstation: locks all physical disks.
            (
                FirmwareMode::detect(),
                probe_disks(SafetyMode::LoopOnly).unwrap_or_default(),
            )
        };

        let first_unlocked = disks
            .iter()
            .find(|d| !d.is_locked())
            .map(|d| d.dev_path.clone())
            .unwrap_or_default();

        let config = InstallConfig {
            firmware,
            target_disk: first_unlocked,
            full_name: "Tandem User".into(),
            ..InstallConfig::default()
        };

        let wifi_list = if mock_mode {
            MOCK_WIFIS
                .iter()
                .map(|w| (w.ssid.into(), "wlan0".into(), w.signal, w.secured, false))
                .collect()
        } else {
            Vec::new()
        };

        Self {
            focus_handle,
            theme,
            controls_style,
            mock_mode,
            step: Step::Welcome,
            max_visited: 0,
            active_field: ActiveField::None,
            dropdown: OpenDropdown::None,
            touched_disk: false,
            touched_account: false,
            confirm_modal_open: false,
            config,
            disks,
            kb_test_input: String::new(),
            luks_pass_confirm: String::new(),
            user_pass_confirm: String::new(),
            wifi_enabled: true,
            connected_ssid: String::new(),
            wifi_list,
            pending_wifi_ssid: String::new(),
            wifi_password_buf: String::new(),
            run_status: RunStatus::Idle,
            current_stage: InstallStage::Partition,
            percent: 0,
            stage_message: String::new(),
            logs: Vec::new(),
            show_logs: false,
            error_text: None,
            event_rx: None,
        }
    }

    fn refresh_real_wifi(&mut self, cx: &mut Context<Self>) {
        if self.mock_mode {
            return;
        }
        cx.spawn(async move |this, cx| {
            let (sys, conn) = cx
                .background_executor()
                .spawn(async move { (SystemStatus::read(), ConnectivityStatus::read()) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.wifi_enabled = sys.wifi.unwrap_or(true);
                app.connected_ssid = sys.wifi_name.trim().to_string();
                app.wifi_list = conn
                    .wifi
                    .networks
                    .into_iter()
                    .take(8)
                    .map(|n| {
                        let secured = !n.security.trim().is_empty() && n.security != "--";
                        (
                            n.ssid,
                            n.device,
                            n.signal.unwrap_or(0),
                            secured,
                            n.active,
                        )
                    })
                    .collect();
                cx.notify();
            });
        })
        .detach();
    }

    fn selected_disk(&self) -> Option<&TargetDisk> {
        self.disks
            .iter()
            .find(|d| d.dev_path == self.config.target_disk)
    }

    fn is_disk_step_valid(&self) -> bool {
        let Some(disk) = self.selected_disk() else {
            return false;
        };
        if disk.is_locked() {
            return false;
        }
        if self.config.encrypt_luks2 {
            return !self.config.luks_passphrase.is_empty()
                && self.config.luks_passphrase == self.luks_pass_confirm;
        }
        true
    }

    fn is_account_step_valid(&self) -> bool {
        validate_username(&self.config.username).is_ok()
            && validate_hostname(&self.config.hostname).is_ok()
            && !self.config.user_password.is_empty()
            && self.config.user_password == self.user_pass_confirm
    }

    fn can_advance(&self) -> bool {
        match self.step {
            Step::Disk => self.is_disk_step_valid(),
            Step::Account => self.is_account_step_valid(),
            Step::Summary => self.is_disk_step_valid() && self.is_account_step_valid(),
            _ => true,
        }
    }

    fn cycle_field(&mut self) {
        self.active_field = match (self.step, self.active_field) {
            (Step::Disk, ActiveField::LuksPass1) => ActiveField::LuksPass2,
            (Step::Disk, _) if self.config.encrypt_luks2 => ActiveField::LuksPass1,
            (Step::Account, ActiveField::FullName) => ActiveField::Username,
            (Step::Account, ActiveField::Username) => ActiveField::Hostname,
            (Step::Account, ActiveField::Hostname) => ActiveField::UserPass1,
            (Step::Account, ActiveField::UserPass1) => ActiveField::UserPass2,
            (Step::Account, _) => ActiveField::FullName,
            _ => self.active_field,
        };
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control && (key == "q" || key == "w") {
            if self.run_status != RunStatus::Running {
                window.remove_window();
                cx.quit();
            }
            return;
        }
        if key == "escape" {
            if self.confirm_modal_open {
                self.confirm_modal_open = false;
                cx.notify();
                return;
            }
            if self.dropdown != OpenDropdown::None {
                self.dropdown = OpenDropdown::None;
                cx.notify();
                return;
            }
            if self.active_field != ActiveField::None {
                self.active_field = ActiveField::None;
                cx.notify();
                return;
            }
        }
        if key == "tab" {
            self.cycle_field();
            cx.notify();
            return;
        }

        let target: Option<&mut String> = match self.active_field {
            ActiveField::None => None,
            ActiveField::KeyboardTest => Some(&mut self.kb_test_input),
            ActiveField::WifiPassword => Some(&mut self.wifi_password_buf),
            ActiveField::LuksPass1 => Some(&mut self.config.luks_passphrase),
            ActiveField::LuksPass2 => Some(&mut self.luks_pass_confirm),
            ActiveField::FullName => Some(&mut self.config.full_name),
            ActiveField::Username => Some(&mut self.config.username),
            ActiveField::Hostname => Some(&mut self.config.hostname),
            ActiveField::UserPass1 => Some(&mut self.config.user_password),
            ActiveField::UserPass2 => Some(&mut self.user_pass_confirm),
        };

        if let Some(buf) = target {
            match key {
                "enter" => {
                    if self.active_field == ActiveField::WifiPassword {
                        self.submit_wifi_join(cx);
                    } else {
                        self.cycle_field();
                        cx.notify();
                    }
                }
                "backspace" => {
                    buf.pop();
                    cx.notify();
                }
                _ => {
                    if !ev.keystroke.modifiers.control
                        && !ev.keystroke.modifiers.alt
                        && !ev.keystroke.modifiers.platform
                        && let Some(ch) = ev.keystroke.key_char.as_deref()
                        && !ch.is_empty()
                        && !ch.chars().all(char::is_control)
                    {
                        buf.push_str(ch);
                        cx.notify();
                    }
                }
            }
        }
    }

    fn sync_mock_wifi_list(&mut self) {
        if self.mock_mode {
            let cur = self.connected_ssid.clone();
            self.wifi_list = MOCK_WIFIS
                .iter()
                .map(|w| (w.ssid.into(), "wlan0".into(), w.signal, w.secured, cur == w.ssid))
                .collect();
        }
    }

    fn submit_wifi_join(&mut self, cx: &mut Context<Self>) {
        if self.pending_wifi_ssid.is_empty() {
            return;
        }
        let ssid = self.pending_wifi_ssid.clone();
        let pwd = self.wifi_password_buf.clone();
        if self.mock_mode {
            self.connected_ssid = ssid;
            self.sync_mock_wifi_list();
        } else {
            cx.spawn(async move |this, cx| {
                let _ = cx
                    .background_executor()
                    .spawn(async move {
                        connect_wifi_nmcli(
                            &ssid,
                            if pwd.is_empty() { None } else { Some(pwd.as_str()) },
                        )
                    })
                    .await;
                let _ = this.update(cx, |app, cx| app.refresh_real_wifi(cx));
            })
            .detach();
        }
        self.pending_wifi_ssid.clear();
        self.wifi_password_buf.clear();
        self.active_field = ActiveField::None;
        cx.notify();
    }

    fn advance_step(&mut self, cx: &mut Context<Self>) {
        self.dropdown = OpenDropdown::None;
        self.active_field = ActiveField::None;
        match self.step {
            Step::Disk => {
                self.touched_disk = true;
                if !self.is_disk_step_valid() {
                    cx.notify();
                    return;
                }
            }
            Step::Account => {
                self.touched_account = true;
                if !self.is_account_step_valid() {
                    cx.notify();
                    return;
                }
            }
            Step::Summary => {
                if self.can_advance() {
                    self.confirm_modal_open = true;
                }
                cx.notify();
                return;
            }
            Step::Install => return,
            _ => {}
        }

        let next_idx = (self.step.index() + 1).min(Step::Summary.index());
        self.step = Step::from_index(next_idx);
        self.max_visited = self.max_visited.max(next_idx);
        if self.step == Step::Network {
            self.refresh_real_wifi(cx);
        }
        cx.notify();
    }

    fn begin_installation(&mut self, simulate_failure: bool, cx: &mut Context<Self>) {
        self.confirm_modal_open = false;
        self.dropdown = OpenDropdown::None;
        self.active_field = ActiveField::None;
        self.step = Step::Install;
        self.max_visited = Step::Install.index();
        self.run_status = RunStatus::Running;
        self.current_stage = InstallStage::Partition;
        self.percent = 0;
        self.stage_message = InstallStage::Partition.label().into();
        self.logs.clear();
        self.error_text = None;

        let config = self.config.clone();
        let mock = self.mock_mode;
        let (tx, rx) = mpsc::channel();
        self.event_rx = Some(rx);

        thread::spawn(move || {
            if mock {
                simulate_mock_install(
                    &config,
                    simulate_failure,
                    Duration::from_millis(220),
                    &mut |ev| {
                        let _ = tx.send(ev);
                    },
                );
            } else {
                let client = InstallerClient::from_env();
                if let Err(err) = client.stream_install(config, simulate_failure, |ev| {
                    let _ = tx.send(ev);
                }) {
                    let _ = tx.send(InstallEvent::Failed {
                        stage: InstallStage::Partition,
                        error: err,
                    });
                }
            }
        });

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                let keep_polling = this
                    .update(cx, |app, cx| app.drain_install_events(cx))
                    .unwrap_or(false);
                if !keep_polling {
                    break;
                }
            }
        })
        .detach();

        cx.notify();
    }

    fn drain_install_events(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(rx) = &self.event_rx else {
            return false;
        };
        let mut updated = false;
        while let Ok(ev) = rx.try_recv() {
            updated = true;
            match ev {
                InstallEvent::DiskInventory { firmware, disks } => {
                    self.config.firmware = firmware;
                    self.disks = disks;
                }
                InstallEvent::Progress {
                    stage,
                    percent,
                    message,
                } => {
                    self.current_stage = stage;
                    self.percent = percent;
                    self.stage_message = message;
                }
                InstallEvent::Log { line } => {
                    self.logs.push(line);
                }
                InstallEvent::Completed => {
                    self.percent = 100;
                    self.run_status = RunStatus::Done;
                }
                InstallEvent::Failed { stage, error } => {
                    self.current_stage = stage;
                    self.run_status = RunStatus::Failed;
                    self.show_logs = true;
                    self.error_text = Some(error);
                }
            }
        }
        if updated {
            cx.notify();
        }
        let still_running = self.run_status == RunStatus::Running;
        if !still_running {
            self.event_rx = None;
        }
        still_running
    }

    fn render_sidebar(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let locked = matches!(self.run_status, RunStatus::Running | RunStatus::Done);

        div()
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .children(Step::ALL.iter().copied().map(|st| {
                        let idx = st.index();
                        let active = self.step == st;
                        let done = idx < self.step.index()
                            || (st == Step::Install && self.run_status == RunStatus::Done);
                        let clickable = !locked
                            && idx <= self.max_visited.min(Step::Summary.index())
                            && st != Step::Install;
                        let badge_bg = if done && !active {
                            tokens.status_ok
                        } else {
                            st.badge_color()
                        };
                        let glyph = if done && !active { "✓" } else { st.glyph() };
                        let row_bg = if active {
                            tokens.accent_fill
                        } else {
                            0x00000000
                        };
                        let fg = if active {
                            tokens.accent_text
                        } else if clickable || done {
                            tokens.text_primary
                        } else {
                            tokens.text_muted
                        };

                        div()
                            .id(("inst-step", idx))
                            .w_full()
                            .px(px(9.0))
                            .py(px(7.5))
                            .rounded(px(9.5))
                            .bg(rgba(row_bg))
                            .when(clickable, |d| {
                                d.hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                    .cursor_pointer()
                            })
                            .flex()
                            .items_center()
                            .gap(px(9.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if clickable {
                                    this.step = st;
                                    this.dropdown = OpenDropdown::None;
                                    this.active_field = ActiveField::None;
                                    if st == Step::Network {
                                        this.refresh_real_wifi(cx);
                                    }
                                    cx.notify();
                                }
                            }))
                            .child(color_badge(glyph, badge_bg, 20.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .text_color(rgba(fg))
                                    .child(st.title()),
                            )
                    })),
            )
            .child(
                div()
                    .pt(px(8.0))
                    .border_t_1()
                    .border_color(rgba(tokens.hairline))
                    .child(
                        action_button(
                            "inst-try-live",
                            "试用桌面",
                            false,
                            tokens,
                            cx.listener(|this, _, window, cx| {
                                if this.run_status != RunStatus::Running {
                                    window.remove_window();
                                    cx.quit();
                                }
                            }),
                        )
                        .w_full()
                        .flex()
                        .justify_center(),
                    ),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_text_input(
        &self,
        id: impl Into<ElementId>,
        field: ActiveField,
        value: &str,
        placeholder: &'static str,
        masked: bool,
        invalid: bool,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let focused = self.active_field == field;
        let bg = if invalid {
            if tokens.dark { 0xEF444422 } else { 0xDC262614 }
        } else if tokens.dark {
            0x0A101EB8
        } else {
            0xFFFFFFD8
        };
        let border = if invalid {
            if tokens.dark { 0xF87171CC } else { 0xDC2626AA }
        } else if focused {
            tokens.running_dot
        } else {
            tokens.hairline
        };
        let display = if value.is_empty() {
            placeholder.to_string()
        } else if masked {
            "•".repeat(value.chars().count())
        } else {
            value.to_string()
        };
        let fg = if value.is_empty() {
            tokens.text_muted
        } else {
            tokens.text_primary
        };

        div()
            .id(id)
            .w_full()
            .h(px(32.0))
            .px(px(11.0))
            .rounded(px(9.0))
            .bg(rgba(bg))
            .border_1()
            .border_color(rgba(border))
            .overflow_hidden()
            .whitespace_nowrap()
            .cursor_pointer()
            .flex()
            .items_center()
            .text_size(px(12.0))
            .text_color(rgba(fg))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.dropdown = OpenDropdown::None;
                this.active_field = field;
                cx.notify();
            }))
            .child(if focused && !value.is_empty() {
                format!("{display}│")
            } else if focused {
                "│".to_string()
            } else {
                display
            })
    }

    fn render_welcome(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let cur_layout = find_keyboard_layout(&self.config.keyboard_layout);
        let cur_variant = cur_layout
            .variants
            .iter()
            .find(|v| v.id == self.config.keyboard_variant)
            .unwrap_or(&cur_layout.variants[0]);
        let select_bg = if tokens.dark { 0x0A101EB8 } else { 0xFFFFFFD8 };

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("语言与键盘"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .pl(px(4.0))
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(tokens.text_muted))
                            .child("系统语言"),
                    )
                    .child(
                        div()
                            .id("inst-lang-scroll")
                            .max_h(px(176.0))
                            .overflow_y_scroll()
                            .rounded(px(14.0))
                            .bg(rgba(tokens.card_glass.tint_rgba))
                            .border_1()
                            .border_color(rgba(tokens.hairline))
                            .flex()
                            .flex_col()
                            .children(LANGUAGES.iter().enumerate().map(|(i, lang)| {
                                let selected = self.config.language == lang.locale;
                                let locale = lang.locale;
                                div()
                                    .id(("inst-lang", i))
                                    .w_full()
                                    .px(px(14.0))
                                    .py(px(9.5))
                                    .when(i > 0, |d| {
                                        d.border_t_1().border_color(rgba(tokens.hairline))
                                    })
                                    .bg(rgba(if selected {
                                        tokens.accent_fill
                                    } else {
                                        0x00000000
                                    }))
                                    .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.config.language = locale.to_string();
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(if selected {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .child(lang.name),
                                    )
                                    .child(radio_dot(selected, tokens))
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .pl(px(4.0))
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(tokens.text_muted))
                            .child("键盘"),
                    )
                    .child(
                        div()
                            .rounded(px(14.0))
                            .bg(rgba(tokens.card_glass.tint_rgba))
                            .border_1()
                            .border_color(rgba(tokens.hairline))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .px(px(14.0))
                                    .py(px(9.5))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(div().text_size(px(13.0)).child("键盘布局"))
                                    .child(
                                        div()
                                            .id("kb-layout-dd")
                                            .min_w(px(210.0))
                                            .h(px(30.0))
                                            .px(px(11.0))
                                            .rounded(px(9.0))
                                            .bg(rgba(select_bg))
                                            .border_1()
                                            .border_color(rgba(tokens.hairline))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(8.0))
                                            .text_size(px(12.0))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.active_field = ActiveField::None;
                                                this.dropdown = if this.dropdown == OpenDropdown::KeyboardLayout {
                                                    OpenDropdown::None
                                                } else {
                                                    OpenDropdown::KeyboardLayout
                                                };
                                                cx.notify();
                                            }))
                                            .child(cur_layout.name)
                                            .child(
                                                div()
                                                    .text_size(px(10.0))
                                                    .text_color(rgba(tokens.text_muted))
                                                    .child("▾"),
                                            ),
                                    ),
                            )
                            .children((self.dropdown == OpenDropdown::KeyboardLayout).then(|| {
                                div()
                                    .mx(px(14.0))
                                    .mb(px(8.0))
                                    .rounded(px(10.0))
                                    .bg(rgba(select_bg))
                                    .border_1()
                                    .border_color(rgba(tokens.hairline))
                                    .flex()
                                    .flex_col()
                                    .children(KEYBOARD_LAYOUTS.iter().enumerate().map(|(i, k)| {
                                        let active = k.code == self.config.keyboard_layout;
                                        let code = k.code;
                                        let first_var = k.variants[0].id;
                                        div()
                                            .id(("kb-opt", i))
                                            .px(px(12.0))
                                            .py(px(7.0))
                                            .when(i > 0, |d| {
                                                d.border_t_1().border_color(rgba(tokens.hairline))
                                            })
                                            .bg(rgba(if active {
                                                tokens.accent_fill
                                            } else {
                                                0x00000000
                                            }))
                                            .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .text_size(px(12.0))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.config.keyboard_layout = code.to_string();
                                                this.config.keyboard_variant = first_var.to_string();
                                                this.dropdown = OpenDropdown::None;
                                                cx.notify();
                                            }))
                                            .child(k.name)
                                            .children(active.then(|| div().child("✓")))
                                    }))
                            }))
                            .child(
                                div()
                                    .px(px(14.0))
                                    .py(px(9.5))
                                    .border_t_1()
                                    .border_color(rgba(tokens.hairline))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(div().text_size(px(13.0)).child("布局变体"))
                                    .child(
                                        div()
                                            .id("kb-var-dd")
                                            .min_w(px(210.0))
                                            .h(px(30.0))
                                            .px(px(11.0))
                                            .rounded(px(9.0))
                                            .bg(rgba(select_bg))
                                            .border_1()
                                            .border_color(rgba(tokens.hairline))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(8.0))
                                            .text_size(px(12.0))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.active_field = ActiveField::None;
                                                this.dropdown = if this.dropdown == OpenDropdown::KeyboardVariant {
                                                    OpenDropdown::None
                                                } else {
                                                    OpenDropdown::KeyboardVariant
                                                };
                                                cx.notify();
                                            }))
                                            .child(cur_variant.name)
                                            .child(
                                                div()
                                                    .text_size(px(10.0))
                                                    .text_color(rgba(tokens.text_muted))
                                                    .child("▾"),
                                            ),
                                    ),
                            )
                            .children((self.dropdown == OpenDropdown::KeyboardVariant).then(|| {
                                div()
                                    .mx(px(14.0))
                                    .mb(px(8.0))
                                    .rounded(px(10.0))
                                    .bg(rgba(select_bg))
                                    .border_1()
                                    .border_color(rgba(tokens.hairline))
                                    .flex()
                                    .flex_col()
                                    .children(cur_layout.variants.iter().enumerate().map(
                                        |(i, v)| {
                                            let active = v.id == cur_variant.id;
                                            let vid = v.id;
                                            div()
                                                .id(("kb-vopt", i))
                                                .px(px(12.0))
                                                .py(px(7.0))
                                                .when(i > 0, |d| {
                                                    d.border_t_1()
                                                        .border_color(rgba(tokens.hairline))
                                                })
                                                .bg(rgba(if active {
                                                    tokens.accent_fill
                                                } else {
                                                    0x00000000
                                                }) )
                                                .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                                .cursor_pointer()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .text_size(px(12.0))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.config.keyboard_variant = vid.to_string();
                                                    this.dropdown = OpenDropdown::None;
                                                    cx.notify();
                                                }))
                                                .child(v.name)
                                                .children(active.then(|| div().child("✓")))
                                        },
                                    ))
                            }))
                            .child(
                                div()
                                    .px(px(14.0))
                                    .py(px(9.5))
                                    .border_t_1()
                                    .border_color(rgba(tokens.hairline))
                                    .child(self.render_text_input(
                                        "kb-test-in",
                                        ActiveField::KeyboardTest,
                                        &self.kb_test_input,
                                        "输入字符测试键盘…",
                                        false,
                                        false,
                                        tokens,
                                        cx,
                                    )),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_network(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let wifi_on = self.wifi_enabled;
        let networks = self.wifi_list.clone();

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("网络"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgba(tokens.text_muted))
                            .child("可跳过，离线安装"),
                    ),
            )
            .child(
                div()
                    .rounded(px(14.0))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(14.0))
                            .py(px(11.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("Wi-Fi"),
                            )
                            .child(ios_toggle(
                                "inst-wifi-sw",
                                wifi_on,
                                tokens,
                                cx.listener(move |this, _, _, cx| {
                                    let target = !wifi_on;
                                    this.wifi_enabled = target;
                                    if !target {
                                        this.connected_ssid.clear();
                                        this.pending_wifi_ssid.clear();
                                        this.sync_mock_wifi_list();
                                    }
                                    if !this.mock_mode {
                                        cx.spawn(async move |this, cx| {
                                            let _ = cx
                                                .background_executor()
                                                .spawn(async move { set_wifi_radio(target) })
                                                .await;
                                            let _ = this.update(cx, |app, cx| app.refresh_real_wifi(cx));
                                        })
                                        .detach();
                                    }
                                    cx.notify();
                                }),
                            )),
                    )
                    .children(wifi_on.then(|| {
                        div()
                            .flex()
                            .flex_col()
                            .children(networks.into_iter().enumerate().map(
                                |(i, (ssid, dev_name, signal, secured, connected))| {
                                    let is_pending = self.pending_wifi_ssid == ssid;
                                    let ssid_btn = ssid.clone();
                                    div()
                                        .px(px(14.0))
                                        .py(px(9.5))
                                        .border_t_1()
                                        .border_color(rgba(tokens.hairline))
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(8.0))
                                                        .child(
                                                            div()
                                                                .text_size(px(13.0))
                                                                .font_weight(FontWeight::MEDIUM)
                                                                .child(ssid),
                                                        )
                                                        .children(connected.then(|| {
                                                            badge_pill("已连接", true, tokens)
                                                        })),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(10.0))
                                                        .child(
                                                            div()
                                                                .text_size(px(11.5))
                                                                .text_color(rgba(tokens.text_muted))
                                                                .child(format!(
                                                                    "{}{signal}%",
                                                                    if secured { "🔒 " } else { "" }
                                                                )),
                                                        )
                                                        .child(action_button(
                                                            ("inst-wifi-act", i),
                                                            if connected { "断开" } else { "连接" },
                                                            false,
                                                            tokens,
                                                            cx.listener(move |this, _, _, cx| {
                                                                if connected {
                                                                    this.connected_ssid.clear();
                                                                    this.pending_wifi_ssid.clear();
                                                                    if this.mock_mode {
                                                                        this.sync_mock_wifi_list();
                                                                    } else {
                                                                        let d = dev_name.clone();
                                                                        cx.spawn(async move |this, cx| {
                                                                            let _ = cx
                                                                                .background_executor()
                                                                                .spawn(async move {
                                                                                    disconnect_wifi_nmcli(&d)
                                                                                })
                                                                                .await;
                                                                            let _ = this.update(cx, |app, cx| {
                                                                                app.refresh_real_wifi(cx)
                                                                            });
                                                                        })
                                                                        .detach();
                                                                    }
                                                                } else if !secured {
                                                                    this.pending_wifi_ssid =
                                                                        ssid_btn.clone();
                                                                    this.wifi_password_buf.clear();
                                                                    this.submit_wifi_join(cx);
                                                                    return;
                                                                } else {
                                                                    this.pending_wifi_ssid =
                                                                        ssid_btn.clone();
                                                                    this.wifi_password_buf.clear();
                                                                    this.active_field =
                                                                        ActiveField::WifiPassword;
                                                                }
                                                                cx.notify();
                                                            }),
                                                        )),
                                                ),
                                        )
                                        .children(is_pending.then(|| {
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(
                                                    div().flex_1().child(self.render_text_input(
                                                        ("inst-wifi-pw", i),
                                                        ActiveField::WifiPassword,
                                                        &self.wifi_password_buf,
                                                        "密码",
                                                        true,
                                                        false,
                                                        tokens,
                                                        cx,
                                                    )),
                                                )
                                                .child(action_button(
                                                    ("inst-wifi-join", i),
                                                    "加入",
                                                    true,
                                                    tokens,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.submit_wifi_join(cx);
                                                    }),
                                                ))
                                        }))
                                },
                            ))
                    })),
            )
            .into_any_element()
    }

    fn render_disk(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let selected_size = self
            .selected_disk()
            .map(|d| format_bytes(d.size_bytes))
            .unwrap_or_else(|| "--".into());
        let (boot_label, boot_color) = match self.config.firmware {
            FirmwareMode::Uefi => ("EFI · 512 MB", 0x3B82F6FF),
            FirmwareMode::Bios => ("BIOS · 1 MB", 0x64748BFF),
        };
        let root_color = if self.config.encrypt_luks2 {
            0x0F766EFF
        } else {
            0x2563EBFF
        };
        let root_label = if self.config.encrypt_luks2 {
            format!("🔒 LUKS2 · ext4 (/) · {selected_size}")
        } else {
            format!("ext4 (/) · {selected_size}")
        };

        let p1_invalid = self.touched_disk
            && self.config.encrypt_luks2
            && self.config.luks_passphrase.is_empty();
        let p2_invalid = self.touched_disk
            && self.config.encrypt_luks2
            && !self.config.luks_passphrase.is_empty()
            && self.config.luks_passphrase != self.luks_pass_confirm;

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("选择目标磁盘"),
            )
            .child(
                div()
                    .rounded(px(14.0))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .flex_col()
                    .children(self.disks.is_empty().then(|| {
                        div()
                            .px(px(14.0))
                            .py(px(14.0))
                            .text_size(px(12.5))
                            .text_color(rgba(tokens.text_muted))
                            .child("未检测到可用目标磁盘")
                    }))
                    .children(self.disks.iter().enumerate().map(|(i, d)| {
                        let selected = self.config.target_disk == d.dev_path;
                        let locked = d.is_locked();
                        let dev = d.dev_path.clone();
                        div()
                            .id(("inst-disk", i))
                            .px(px(14.0))
                            .py(px(11.0))
                            .when(i > 0, |el| {
                                el.border_t_1().border_color(rgba(tokens.hairline))
                            })
                            .bg(rgba(if selected {
                                tokens.accent_fill
                            } else {
                                0x00000000
                            }))
                            .when(!locked, |el| {
                                el.hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                    .cursor_pointer()
                            })
                            .when(locked, |el| el.opacity(0.48))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !locked {
                                    this.config.target_disk = dev.clone();
                                    cx.notify();
                                }
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(d.model.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(rgba(tokens.text_muted))
                                            .child(format!(
                                                "{} · {}",
                                                d.dev_path,
                                                format_bytes(d.size_bytes)
                                            )),
                                    )
                                    .child(badge_pill(d.tag.clone(), selected, tokens)),
                            )
                            .child(radio_dot(selected, tokens))
                    })),
            )
            .child(
                surface_card(tokens).child(
                    div()
                        .h(px(24.0))
                        .rounded(px(7.0))
                        .overflow_hidden()
                        .flex()
                        .gap(px(2.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(0xffffff))
                        .child(
                            div()
                                .px(px(10.0))
                                .bg(rgba(boot_color))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(boot_label),
                        )
                        .children(self.config.encrypt_luks2.then(|| {
                            div()
                                .px(px(10.0))
                                .bg(rgba(0x475569FF))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child("ext4 (/boot) · 1 GB")
                        }))
                        .child(
                            div()
                                .flex_1()
                                .px(px(10.0))
                                .bg(rgba(root_color))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(root_label),
                        ),
                ),
            )
            .child(
                div()
                    .rounded(px(14.0))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(14.0))
                            .py(px(11.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("全盘加密 (LUKS2)"),
                            )
                            .child(ios_toggle(
                                "inst-luks-sw",
                                self.config.encrypt_luks2,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    this.config.encrypt_luks2 = !this.config.encrypt_luks2;
                                    if this.config.encrypt_luks2 {
                                        this.active_field = ActiveField::LuksPass1;
                                    } else {
                                        this.config.luks_passphrase.clear();
                                        this.luks_pass_confirm.clear();
                                        this.active_field = ActiveField::None;
                                    }
                                    cx.notify();
                                }),
                            )),
                    )
                    .children(self.config.encrypt_luks2.then(|| {
                        div()
                            .px(px(14.0))
                            .py(px(12.0))
                            .border_t_1()
                            .border_color(rgba(tokens.hairline))
                            .flex()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(rgba(tokens.text_secondary))
                                            .child("加密口令"),
                                    )
                                    .child(self.render_text_input(
                                        "luks-p1",
                                        ActiveField::LuksPass1,
                                        &self.config.luks_passphrase,
                                        "输入加密口令",
                                        true,
                                        p1_invalid,
                                        tokens,
                                        cx,
                                    ))
                                    .children(p1_invalid.then(|| {
                                        field_error_text("请输入加密口令", tokens)
                                    })),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(rgba(tokens.text_secondary))
                                            .child("确认口令"),
                                    )
                                    .child(self.render_text_input(
                                        "luks-p2",
                                        ActiveField::LuksPass2,
                                        &self.luks_pass_confirm,
                                        "再次输入",
                                        true,
                                        p2_invalid,
                                        tokens,
                                        cx,
                                    ))
                                    .children(p2_invalid.then(|| {
                                        field_error_text("两次输入不一致", tokens)
                                    })),
                            )
                    })),
            )
            .into_any_element()
    }

    fn render_region(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("时区"),
            )
            .child(
                div()
                    .id("inst-tz-scroll")
                    .max_h(px(300.0))
                    .overflow_y_scroll()
                    .rounded(px(14.0))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .flex_col()
                    .children(TIMEZONES.iter().enumerate().map(|(i, tz)| {
                        let selected = self.config.timezone == tz.id;
                        let tz_id = tz.id;
                        div()
                            .id(("inst-tz", i))
                            .px(px(14.0))
                            .py(px(9.5))
                            .when(i > 0, |el| {
                                el.border_t_1().border_color(rgba(tokens.hairline))
                            })
                            .bg(rgba(if selected {
                                tokens.accent_fill
                            } else {
                                0x00000000
                            }))
                            .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.config.timezone = tz_id.to_string();
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(tz.label),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(rgba(tokens.text_muted))
                                            .child(tz.id),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(rgba(tokens.text_secondary))
                                            .child(tz.utc_offset),
                                    )
                                    .child(radio_dot(selected, tokens)),
                            )
                    })),
            )
            .child(
                div()
                    .rounded(px(14.0))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .px(px(14.0))
                    .py(px(11.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child("自动同步网络时间"),
                    )
                    .child(ios_toggle(
                        "inst-ntp-sw",
                        self.config.ntp_enabled,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.config.ntp_enabled = !this.config.ntp_enabled;
                            cx.notify();
                        }),
                    )),
            )
            .into_any_element()
    }

    fn render_account(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let user_err = if self.touched_account {
            validate_username(&self.config.username).err()
        } else {
            None
        };
        let host_err = if self.touched_account {
            validate_hostname(&self.config.hostname).err()
        } else {
            None
        };
        let pass1_err = if self.touched_account && self.config.user_password.is_empty() {
            Some("请输入密码")
        } else {
            None
        };
        let pass2_err = if (self.touched_account || !self.user_pass_confirm.is_empty())
            && !self.config.user_password.is_empty()
            && self.config.user_password != self.user_pass_confirm
            && self.active_field != ActiveField::UserPass2
        {
            Some("两次密码不一致")
        } else {
            None
        };

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("创建账户"),
            )
            .child(
                surface_card(tokens)
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(tokens.text_secondary))
                                    .child("姓名"),
                            )
                            .child(self.render_text_input(
                                "acc-full",
                                ActiveField::FullName,
                                &self.config.full_name,
                                "显示名称",
                                false,
                                false,
                                tokens,
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(rgba(tokens.text_secondary))
                                            .child("用户名"),
                                    )
                                    .child(self.render_text_input(
                                        "acc-user",
                                        ActiveField::Username,
                                        &self.config.username,
                                        "小写字母或数字",
                                        false,
                                        user_err.is_some(),
                                        tokens,
                                        cx,
                                    ))
                                    .children(user_err.map(|msg| field_error_text(msg, tokens))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(rgba(tokens.text_secondary))
                                            .child("设备名"),
                                    )
                                    .child(self.render_text_input(
                                        "acc-host",
                                        ActiveField::Hostname,
                                        &self.config.hostname,
                                        "tandem-pc",
                                        false,
                                        host_err.is_some(),
                                        tokens,
                                        cx,
                                    ))
                                    .children(host_err.map(|msg| field_error_text(msg, tokens))),
                            ),
                    ),
            )
            .child(
                surface_card(tokens)
                    .flex()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(tokens.text_secondary))
                                    .child("密码"),
                            )
                            .child(self.render_text_input(
                                "acc-p1",
                                ActiveField::UserPass1,
                                &self.config.user_password,
                                "输入登录密码",
                                true,
                                pass1_err.is_some(),
                                tokens,
                                cx,
                            ))
                            .children(pass1_err.map(|msg| field_error_text(msg, tokens))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(tokens.text_secondary))
                                    .child("确认密码"),
                            )
                            .child(self.render_text_input(
                                "acc-p2",
                                ActiveField::UserPass2,
                                &self.user_pass_confirm,
                                "再次输入",
                                true,
                                pass2_err.is_some(),
                                tokens,
                                cx,
                            ))
                            .children(pass2_err.map(|msg| field_error_text(msg, tokens))),
                    ),
            )
            .into_any_element()
    }

    fn render_summary(&self, tokens: &ThemeTokens) -> AnyElement {
        let kb = find_keyboard_layout(&self.config.keyboard_layout);
        let kb_var = kb
            .variants
            .iter()
            .find(|v| v.id == self.config.keyboard_variant)
            .unwrap_or(&kb.variants[0]);
        let net_label = if self.connected_ssid.is_empty() {
            "离线".to_string()
        } else {
            self.connected_ssid.clone()
        };
        let disk_summary = self
            .selected_disk()
            .map(|d| format!("{} ({} · {})", d.model, d.dev_path, format_bytes(d.size_bytes)))
            .unwrap_or_else(|| self.config.target_disk.clone());
        let disk_short = self
            .selected_disk()
            .map(|d| format!("{}（{}）", d.dev_path, format_bytes(d.size_bytes)))
            .unwrap_or_else(|| self.config.target_disk.clone());

        let rows: Vec<(&'static str, String)> = vec![
            ("语言", find_language_name(&self.config.language).into()),
            ("键盘", format!("{} · {}", kb.name, kb_var.name)),
            ("网络", net_label),
            ("磁盘", disk_summary),
            (
                "加密",
                if self.config.encrypt_luks2 {
                    "LUKS2 全盘加密".into()
                } else {
                    "未加密".into()
                },
            ),
            ("引导", self.config.firmware.label().into()),
            ("时区", self.config.timezone.clone()),
            (
                "账户",
                format!("{} @ {}", self.config.username, self.config.hostname),
            ),
        ];

        let warn_bg = if tokens.dark { 0xF871711F } else { 0xDC262614 };
        let warn_border = if tokens.dark { 0xF871714D } else { 0xDC26263D };
        let warn_fg = if tokens.dark { 0xFCA5A5FF } else { 0xDC2626FF };

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("确认安装"),
            )
            .child(
                div()
                    .rounded(px(14.0))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .flex_col()
                    .children(rows.into_iter().enumerate().map(|(i, (k, v))| {
                        div()
                            .px(px(14.0))
                            .py(px(9.0))
                            .when(i > 0, |el| {
                                el.border_t_1().border_color(rgba(tokens.hairline))
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .text_size(px(12.5))
                            .child(div().text_color(rgba(tokens.text_muted)).child(k))
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgba(tokens.text_primary))
                                    .child(v),
                            )
                    })),
            )
            .child(
                div()
                    .px(px(14.0))
                    .py(px(10.0))
                    .rounded(px(12.0))
                    .bg(rgba(warn_bg))
                    .border_1()
                    .border_color(rgba(warn_border))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(warn_fg))
                    .child(format!("将清空 {disk_short} 上的全部现有数据")),
            )
            .into_any_element()
    }

    fn render_install(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let is_done = self.run_status == RunStatus::Done;
        let is_failed = self.run_status == RunStatus::Failed;
        let heading = if is_done {
            "安装完成"
        } else if is_failed {
            "安装失败"
        } else {
            "正在安装 TandemOS"
        };
        let bar_color = if is_done {
            tokens.status_ok
        } else if is_failed {
            0xEF4444FF
        } else {
            tokens.running_dot
        };
        let sub = if is_done {
            "可以拔出安装介质并重启".to_string()
        } else if let Some(err) = &self.error_text {
            err.clone()
        } else {
            self.stage_message.clone()
        };

        let visible_stages: Vec<InstallStage> = InstallStage::ALL
            .iter()
            .copied()
            .filter(|st| *st != InstallStage::LuksSetup || self.config.encrypt_luks2)
            .collect();

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(if is_failed {
                                0xEF4444FF
                            } else {
                                tokens.text_primary
                            }))
                            .child(heading),
                    )
                    .children((self.mock_mode && self.run_status == RunStatus::Running).then(|| {
                        action_button(
                            "inst-sim-fail",
                            "模拟失败",
                            false,
                            tokens,
                            cx.listener(|this, _, _, cx| {
                                this.begin_installation(true, cx);
                            }),
                        )
                    })),
            )
            .child(
                surface_card(tokens)
                    .flex()
                    .flex_col()
                    .gap(px(9.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(12.0))
                            .child(div().text_color(rgba(tokens.text_secondary)).child(sub))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(bar_color))
                                    .child(format!("{}%", self.percent)),
                            ),
                    )
                    .child(progress_bar(self.percent as f32 / 100.0, bar_color, tokens)),
            )
            .child(
                div()
                    .rounded(px(14.0))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .flex_col()
                    .children(visible_stages.into_iter().enumerate().map(|(row_i, st)| {
                        let st_idx = st.index();
                        let cur_idx = self.current_stage.index();
                        let done = is_done || st_idx < cur_idx;
                        let cur = !is_done && !is_failed && st_idx == cur_idx;
                        let fail = is_failed && st_idx == cur_idx;
                        let (icon, ic_color) = if done {
                            ("✓", tokens.status_ok)
                        } else if fail {
                            ("!", 0xEF4444FF)
                        } else if cur {
                            ("●", tokens.running_dot)
                        } else {
                            ("○", tokens.text_muted)
                        };
                        div()
                            .px(px(14.0))
                            .py(px(8.5))
                            .when(row_i > 0, |el| {
                                el.border_t_1().border_color(rgba(tokens.hairline))
                            })
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .text_size(px(12.0))
                            .child(
                                div()
                                    .w(px(14.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgba(ic_color))
                                    .child(icon),
                            )
                            .child(
                                div()
                                    .font_weight(if cur {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .child(st.label()),
                            )
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("inst-log-toggle")
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(rgba(tokens.text_muted))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_logs = !this.show_logs;
                                cx.notify();
                            }))
                            .child(if self.show_logs {
                                "隐藏日志 ▲"
                            } else {
                                "查看日志 ▼"
                            }),
                    )
                    .children(self.show_logs.then(|| {
                        div()
                            .id("inst-log-box")
                            .max_h(px(130.0))
                            .overflow_y_scroll()
                            .p(px(10.0))
                            .rounded(px(11.0))
                            .bg(rgba(0x0B1020EE))
                            .text_size(px(11.0))
                            .text_color(rgba(0xDBEAFEFF))
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .children(self.logs.iter().map(|line| div().child(line.clone())))
                    })),
            )
            .into_any_element()
    }

    fn render_footer(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let show_prev = match self.step {
            Step::Welcome => false,
            Step::Install => matches!(self.run_status, RunStatus::Done | RunStatus::Failed),
            _ => true,
        };
        let prev_label = if self.step == Step::Install {
            if self.run_status == RunStatus::Done {
                "试用桌面"
            } else {
                "返回修改"
            }
        } else {
            "上一步"
        };

        let show_skip = self.step == Step::Network && self.connected_ssid.is_empty();

        let next_btn: AnyElement = match self.step {
            Step::Summary => danger_button(
                "inst-install-cta",
                "安装",
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.advance_step(cx);
                }),
            )
            .px(px(18.0))
            .into_any_element(),
            Step::Install => match self.run_status {
                RunStatus::Running | RunStatus::Idle => div()
                    .px(px(16.0))
                    .py(px(6.0))
                    .rounded(px(9.0))
                    .bg(rgba(tokens.pill_inactive_bg))
                    .text_size(px(12.0))
                    .text_color(rgba(tokens.text_muted))
                    .child(format!("{}%", self.percent))
                    .into_any_element(),
                RunStatus::Done => action_button(
                    "inst-reboot",
                    "立即重启",
                    true,
                    tokens,
                    cx.listener(|this, _, window, cx| {
                        if this.mock_mode {
                            window.remove_window();
                            cx.quit();
                        } else {
                            let _ = Command::new("systemctl").arg("reboot").spawn();
                        }
                    }),
                )
                .px(px(16.0))
                .into_any_element(),
                RunStatus::Failed => action_button(
                    "inst-retry",
                    "重试",
                    true,
                    tokens,
                    cx.listener(|this, _, _, cx| {
                        this.begin_installation(false, cx);
                    }),
                )
                .px(px(16.0))
                .into_any_element(),
            },
            _ => {
                let enabled = self.can_advance();
                action_button(
                    "inst-next",
                    "继续",
                    true,
                    tokens,
                    cx.listener(|this, _, _, cx| {
                        this.advance_step(cx);
                    }),
                )
                .px(px(18.0))
                .when(!enabled, |d| d.opacity(0.45))
                .into_any_element()
            }
        };

        div()
            .h(px(56.0))
            .px(px(22.0))
            .border_t_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .items_center()
            .justify_between()
            .child(if show_prev {
                action_button(
                    "inst-prev",
                    prev_label,
                    false,
                    tokens,
                    cx.listener(|this, _, window, cx| {
                        if this.step == Step::Install {
                            if this.run_status == RunStatus::Done {
                                window.remove_window();
                                cx.quit();
                            } else if this.run_status == RunStatus::Failed {
                                this.run_status = RunStatus::Idle;
                                this.step = Step::Summary;
                                cx.notify();
                            }
                        } else if this.step.index() > 0 {
                            this.step = Step::from_index(this.step.index() - 1);
                            this.dropdown = OpenDropdown::None;
                            this.active_field = ActiveField::None;
                            cx.notify();
                        }
                    }),
                )
                .into_any_element()
            } else {
                div().into_any_element()
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .children(show_skip.then(|| {
                        action_button(
                            "inst-skip-net",
                            "跳过",
                            false,
                            tokens,
                            cx.listener(|this, _, _, cx| {
                                this.step = Step::Disk;
                                this.max_visited = this.max_visited.max(Step::Disk.index());
                                cx.notify();
                            }),
                        )
                    }))
                    .child(next_btn),
            )
            .into_any_element()
    }

    fn render_confirm_modal(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let disk_desc = self
            .selected_disk()
            .map(|d| format!("{} ({} · {})", d.model, d.dev_path, format_bytes(d.size_bytes)))
            .unwrap_or_else(|| self.config.target_disk.clone());
        let card_bg = if tokens.dark {
            0x141B2DF8
        } else {
            0xFDFEFFFC
        };

        div()
            .id("inst-modal-backdrop")
            .absolute()
            .inset_0()
            .bg(rgba(0x090E1B70))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.confirm_modal_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("inst-modal-card")
                    .w(px(390.0))
                    .p(px(20.0))
                    .rounded(px(16.0))
                    .bg(rgba(card_bg))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("擦除磁盘并安装？"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgba(tokens.text_secondary))
                                    .child(format!(
                                        "{disk_desc} 上的所有数据将被清除，此操作不可撤销。"
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(8.0))
                            .child(action_button(
                                "inst-modal-cancel",
                                "取消",
                                false,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    this.confirm_modal_open = false;
                                    cx.notify();
                                }),
                            ))
                            .child(danger_button(
                                "inst-modal-ok",
                                "擦除并安装",
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    this.begin_installation(false, cx);
                                }),
                            )),
                    ),
            )
            .into_any_element()
    }
}

impl Focusable for InstallerApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl gpui::Render for InstallerApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.theme.tokens();
        let controls_style = self.controls_style;

        submit_split_window_frost(window, HEADER_HEIGHT, SIDEBAR_WIDTH, &tokens);

        let page_body = match self.step {
            Step::Welcome => self.render_welcome(&tokens, cx),
            Step::Network => self.render_network(&tokens, cx),
            Step::Disk => self.render_disk(&tokens, cx),
            Step::Region => self.render_region(&tokens, cx),
            Step::Account => self.render_account(&tokens, cx),
            Step::Summary => self.render_summary(&tokens),
            Step::Install => self.render_install(&tokens, cx),
        };

        let canvas_bg = rgba(tokens.window_canvas_bg);
        let sidebar_bg = rgba(compositor_overlay_tint(tokens.sidebar_frost.tint_rgba));
        let outer_border = if tokens.dark { 0xFFFFFF2E } else { 0x0F172A20 };
        let running = self.run_status == RunStatus::Running;
        let header_title = if self.mock_mode {
            format!("安装 TandemOS · {}（Mock）", self.step.title())
        } else {
            format!("安装 TandemOS · {}", self.step.title())
        };

        div()
            .id("installer-root")
            .relative()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .rounded(px(tokens.window_radius))
            .border_1()
            .border_color(rgba(outer_border))
            .overflow_hidden()
            .flex()
            .flex_col()
            .text_color(rgba(tokens.text_primary))
            // Independent full-width 38px top titlebar across the entire window
            .child(
                div()
                    .w_full()
                    .bg(sidebar_bg)
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .child(render_window_header(
                        header_title,
                        controls_style,
                        &tokens,
                        move |_, window, cx| {
                            if !running {
                                window.remove_window();
                                cx.quit();
                            }
                        },
                    )),
            )
            // Left-right split body below the top titlebar
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .w(px(SIDEBAR_WIDTH))
                            .h_full()
                            .bg(sidebar_bg)
                            .border_r_1()
                            .border_color(rgba(tokens.hairline))
                            .px(px(12.0))
                            .py(px(10.0))
                            .child(self.render_sidebar(&tokens, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .bg(canvas_bg)
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("inst-body-scroll")
                                    .flex_1()
                                    .min_h_0()
                                    .px(px(24.0))
                                    .py(px(18.0))
                                    .overflow_y_scroll()
                                    .child(page_body),
                            )
                            .child(self.render_footer(&tokens, cx)),
                    ),
            )
            .children(window_resize_handles())
            .children(
                self.confirm_modal_open
                    .then(|| self.render_confirm_modal(&tokens, cx)),
            )
    }
}

// --- Minimal V4 Chrome & Glass Helpers ---

fn rgba_to_argb(rgba_val: u32) -> u32 {
    let r = (rgba_val >> 24) & 0xFF;
    let g = (rgba_val >> 16) & 0xFF;
    let b = (rgba_val >> 8) & 0xFF;
    let a = rgba_val & 0xFF;
    (a << 24) | (r << 16) | (g << 8) | b
}

fn compositor_overlay_tint(tint_rgba: u32) -> u32 {
    let alpha = tint_rgba & 0xFF;
    let reduced = ((alpha as f32) * 0.08).round().clamp(0.0, 18.0) as u32;
    (tint_rgba & 0xFFFFFF00) | reduced
}

fn frost_piece(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
    dark: bool,
    spec: &GlassOpticalSpec,
) -> TandemGlassPiece {
    let mut flags = TANDEM_GLASS_FLAG_CLEAR_BORDER;
    if dark {
        flags |= TANDEM_GLASS_FLAG_DARK;
    }
    TandemGlassPiece {
        x,
        y,
        width,
        height,
        radius,
        corner_style: TANDEM_GLASS_CORNER_CIRCULAR,
        mode: TANDEM_GLASS_MODE_FROST,
        flags,
        blur_sigma: spec.blur_sigma,
        refraction: 0.0,
        saturation: spec.saturation,
        tint_argb: rgba_to_argb(spec.tint_rgba),
        border_strength: spec.border_strength,
        specular: spec.specular,
        pointer_x: -1.0,
        pointer_y: -1.0,
        opacity: 1.0,
    }
}

fn submit_split_window_frost(
    window: &Window,
    _header_height: f32,
    _sidebar_width: f32,
    tokens: &ThemeTokens,
) {
    let vp = window.viewport_size();
    let vw = f32::from(vp.width).max(320.0);
    let vh = f32::from(vp.height).max(240.0);
    let full = frost_piece(
        0.0,
        0.0,
        vw,
        vh,
        tokens.window_radius,
        tokens.dark,
        &tokens.sidebar_frost,
    );
    window.set_glass_pieces(&[full]);
}

fn render_window_header<F>(
    title: String,
    style: WindowControlsStyle,
    tokens: &ThemeTokens,
    on_close: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let title_el = div()
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgba(tokens.text_primary))
        .child(title);

    let controls: AnyElement = match style {
        WindowControlsStyle::RightMinimal => {
            let btn_bg = rgba(tokens.pill_inactive_bg);
            let btn_hover = rgba(tokens.pill_hover_bg);
            let fg = rgba(tokens.text_secondary);
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .id("hdr-min")
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded_full()
                        .bg(btn_bg)
                        .border_1()
                        .border_color(rgba(tokens.hairline))
                        .hover(move |s| s.bg(btn_hover))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.0))
                        .text_color(fg)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, window, _| window.minimize_window())
                        .child("−"),
                )
                .child(
                    div()
                        .id("hdr-max")
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded_full()
                        .bg(btn_bg)
                        .border_1()
                        .border_color(rgba(tokens.hairline))
                        .hover(move |s| s.bg(btn_hover))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.0))
                        .text_color(fg)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, window, _| window.zoom_window())
                        .child("□"),
                )
                .child(
                    div()
                        .id("hdr-close")
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded_full()
                        .bg(btn_bg)
                        .border_1()
                        .border_color(rgba(tokens.hairline))
                        .hover(move |s| s.bg(btn_hover))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.0))
                        .text_color(fg)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(on_close)
                        .child("×"),
                )
                .into_any_element()
        }
        WindowControlsStyle::LeftClassic => div()
            .flex()
            .items_center()
            .gap(px(7.0))
            .child(
                div()
                    .id("hdr-dot-close")
                    .w(px(12.0))
                    .h(px(12.0))
                    .rounded_full()
                    .bg(rgba(0xFF5F56EE))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(on_close),
            )
            .child(
                div()
                    .id("hdr-dot-min")
                    .w(px(12.0))
                    .h(px(12.0))
                    .rounded_full()
                    .bg(rgba(0xFFBD2EEE))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, window, _| window.minimize_window()),
            )
            .child(
                div()
                    .id("hdr-dot-max")
                    .w(px(12.0))
                    .h(px(12.0))
                    .rounded_full()
                    .bg(rgba(0x27C93FEE))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, window, _| window.zoom_window()),
            )
            .into_any_element(),
    };

    let bar = div()
        .id("inst-win-header")
        .w_full()
        .h(px(HEADER_HEIGHT))
        .px(px(14.0))
        .flex()
        .items_center()
        .justify_between()
        .on_mouse_down(MouseButton::Left, |ev: &MouseDownEvent, window, _| {
            if ev.click_count >= 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
        .on_mouse_down(MouseButton::Right, |ev: &MouseDownEvent, window, _| {
            window.show_window_menu(ev.position);
        });

    match style {
        WindowControlsStyle::RightMinimal => bar.child(title_el).child(controls),
        WindowControlsStyle::LeftClassic => bar.child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(controls)
                .child(title_el),
        ),
    }
}

fn window_resize_handles() -> Vec<AnyElement> {
    let edge_px = px(6.0);
    let corner_px = px(10.0);
    let make_edge = |idx: usize, edge: ResizeEdge, cursor: CursorStyle| {
        div()
            .id(("inst-rsz", idx))
            .absolute()
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(edge);
            })
    };
    vec![
        make_edge(0, ResizeEdge::Top, CursorStyle::ResizeUpDown)
            .top_0()
            .left(corner_px)
            .right(corner_px)
            .h(edge_px)
            .into_any_element(),
        make_edge(1, ResizeEdge::Bottom, CursorStyle::ResizeUpDown)
            .bottom_0()
            .left(corner_px)
            .right(corner_px)
            .h(edge_px)
            .into_any_element(),
        make_edge(2, ResizeEdge::Left, CursorStyle::ResizeLeftRight)
            .left_0()
            .top(corner_px)
            .bottom(corner_px)
            .w(edge_px)
            .into_any_element(),
        make_edge(3, ResizeEdge::Right, CursorStyle::ResizeLeftRight)
            .right_0()
            .top(corner_px)
            .bottom(corner_px)
            .w(edge_px)
            .into_any_element(),
        make_edge(4, ResizeEdge::TopLeft, CursorStyle::ResizeUpLeftDownRight)
            .top_0()
            .left_0()
            .w(corner_px)
            .h(corner_px)
            .into_any_element(),
        make_edge(5, ResizeEdge::TopRight, CursorStyle::ResizeUpRightDownLeft)
            .top_0()
            .right_0()
            .w(corner_px)
            .h(corner_px)
            .into_any_element(),
        make_edge(6, ResizeEdge::BottomLeft, CursorStyle::ResizeUpRightDownLeft)
            .bottom_0()
            .left_0()
            .w(corner_px)
            .h(corner_px)
            .into_any_element(),
        make_edge(7, ResizeEdge::BottomRight, CursorStyle::ResizeUpLeftDownRight)
            .bottom_0()
            .right_0()
            .w(corner_px)
            .h(corner_px)
            .into_any_element(),
    ]
}

fn color_badge(glyph: &'static str, bg_rgba: u32, size_px: f32) -> Div {
    div()
        .w(px(size_px))
        .h(px(size_px))
        .rounded(px((size_px * 0.29).round()))
        .bg(rgba(bg_rgba))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px((size_px * 0.52).round()))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0xffffff))
        .child(glyph)
}

fn ios_toggle<F>(
    id: impl Into<ElementId>,
    on: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let track_bg = if on {
        0x30C85AFF
    } else if tokens.dark {
        0x40475CFF
    } else {
        0xCBD2DEFF
    };
    div()
        .id(id)
        .w(px(40.0))
        .h(px(22.0))
        .p(px(2.0))
        .rounded_full()
        .bg(rgba(track_bg))
        .cursor_pointer()
        .flex()
        .items_center()
        .when(on, |el| el.justify_end())
        .on_click(on_click)
        .child(
            div()
                .w(px(18.0))
                .h(px(18.0))
                .rounded_full()
                .bg(rgb(0xffffff)),
        )
}

fn action_button<F>(
    id: impl Into<ElementId>,
    label: &'static str,
    primary: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let bg = if primary {
        tokens.accent_fill
    } else {
        tokens.pill_inactive_bg
    };
    let fg = if primary {
        tokens.accent_text
    } else {
        tokens.text_primary
    };
    let hover = tokens.pill_hover_bg;
    div()
        .id(id)
        .px(px(11.0))
        .py(px(5.5))
        .rounded(px(9.0))
        .bg(rgba(bg))
        .border_1()
        .border_color(rgba(tokens.hairline))
        .hover(move |s| s.bg(rgba(hover)))
        .cursor_pointer()
        .text_size(px(12.0))
        .font_weight(if primary {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgba(fg))
        .on_click(on_click)
        .child(label)
}

fn danger_button<F>(
    id: impl Into<ElementId>,
    label: &'static str,
    tokens: &ThemeTokens,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let bg = if tokens.dark { 0xEF444438 } else { 0xEF44441F };
    let hover = if tokens.dark { 0xEF444455 } else { 0xEF444432 };
    let fg = if tokens.dark { 0xFCA5A5FF } else { 0xB91C1CFF };
    let border = if tokens.dark { 0xEF444466 } else { 0xDC262640 };
    div()
        .id(id)
        .px(px(11.0))
        .py(px(5.5))
        .rounded(px(9.0))
        .bg(rgba(bg))
        .border_1()
        .border_color(rgba(border))
        .hover(move |s| s.bg(rgba(hover)))
        .cursor_pointer()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgba(fg))
        .on_click(on_click)
        .child(label)
}

fn surface_card(tokens: &ThemeTokens) -> Div {
    div()
        .p(px(14.0))
        .rounded(px(tokens.card_radius))
        .bg(rgba(tokens.widget_bg))
        .border_1()
        .border_color(rgba(tokens.hairline))
}

fn badge_pill(text: impl Into<SharedString>, accent: bool, tokens: &ThemeTokens) -> Div {
    let bg = if accent {
        tokens.accent_fill
    } else {
        tokens.pill_inactive_bg
    };
    let fg = if accent {
        tokens.accent_text
    } else {
        tokens.text_secondary
    };
    div()
        .px(px(8.0))
        .py(px(2.5))
        .rounded_full()
        .bg(rgba(bg))
        .text_size(px(11.0))
        .text_color(rgba(fg))
        .child(text.into())
}

fn progress_bar(fraction: f32, fill_rgba: u32, tokens: &ThemeTokens) -> Div {
    let pct = (fraction.clamp(0.0, 1.0) * 100.0).round();
    let track = if tokens.dark {
        0xFFFFFF1E
    } else {
        0x0F172A18
    };
    div()
        .w_full()
        .h(px(6.0))
        .rounded_full()
        .bg(rgba(track))
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(gpui::relative(pct / 100.0))
                .rounded_full()
                .bg(rgba(fill_rgba)),
        )
}

fn radio_dot(selected: bool, tokens: &ThemeTokens) -> Div {
    let border = if selected {
        tokens.running_dot
    } else {
        tokens.hairline
    };
    div()
        .w(px(16.0))
        .h(px(16.0))
        .rounded_full()
        .border_1()
        .border_color(rgba(border))
        .flex()
        .items_center()
        .justify_center()
        .children(selected.then(|| {
            div()
                .w(px(8.0))
                .h(px(8.0))
                .rounded_full()
                .bg(rgba(tokens.running_dot))
        }))
}

fn field_error_text(msg: &'static str, tokens: &ThemeTokens) -> Div {
    let fg = if tokens.dark { 0xF87171FF } else { 0xDC2626FF };
    div()
        .text_size(px(11.0))
        .text_color(rgba(fg))
        .child(msg)
}

fn configure_renderer(pref: RendererPreference) {
    if std::env::var_os("GPUI_RENDERER").is_some() || std::env::var_os("WACOS_RENDERER").is_some()
    {
        return;
    }
    let target = match pref {
        RendererPreference::Wgpu => gpui_platform::Renderer::Wgpu,
        #[cfg(feature = "skia")]
        RendererPreference::SkiaAuto => {
            gpui_platform::Renderer::Skia(gpui_platform::SkiaBackend::Auto)
        }
        #[cfg(feature = "skia")]
        RendererPreference::SkiaVulkan => {
            gpui_platform::Renderer::Skia(gpui_platform::SkiaBackend::Vulkan)
        }
        #[cfg(feature = "skia")]
        RendererPreference::SkiaGl => gpui_platform::Renderer::Skia(gpui_platform::SkiaBackend::Gl),
        #[cfg(feature = "skia")]
        RendererPreference::SkiaCpu => {
            gpui_platform::Renderer::Skia(gpui_platform::SkiaBackend::Cpu)
        }
        #[cfg(not(feature = "skia"))]
        _ => gpui_platform::Renderer::Wgpu,
    };
    let _ = gpui_platform::set_renderer(target);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "Usage: tandem-installer [--mock] [--dark|--light] [--left-controls|--right-controls]"
        );
        return;
    }

    let settings = config_path()
        .as_deref()
        .and_then(|p| ShellSettings::load(p).ok())
        .unwrap_or_default();
    configure_renderer(settings.renderer);

    let mock_flag = args.iter().any(|a| a == "--mock");
    let theme = if args.iter().any(|a| a == "--dark") {
        DesktopTheme::ObsidianPrism
    } else if args.iter().any(|a| a == "--light") {
        DesktopTheme::DaylightPorcelain
    } else {
        settings.theme
    };
    let controls = if args.iter().any(|a| a == "--left-controls") {
        WindowControlsStyle::LeftClassic
    } else if args.iter().any(|a| a == "--right-controls") {
        WindowControlsStyle::RightMinimal
    } else {
        settings.window_controls
    };

    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(920.0), px(620.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(SharedString::from("安装 TandemOS")),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            window_decorations: Some(WindowDecorations::Client),
            window_background: WindowBackgroundAppearance::Blurred,
            focus: true,
            app_id: Some("tandem-installer".into()),
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            cx.new(|cx| InstallerApp::new(theme, controls, mock_flag, window, cx))
        })
        .detach();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk_valid(cfg: &InstallConfig, disks: &[TargetDisk], luks_confirm: &str) -> bool {
        let Some(disk) = disks.iter().find(|d| d.dev_path == cfg.target_disk) else {
            return false;
        };
        if disk.is_locked() {
            return false;
        }
        if cfg.encrypt_luks2 {
            return !cfg.luks_passphrase.is_empty() && cfg.luks_passphrase == luks_confirm;
        }
        true
    }

    fn account_valid(cfg: &InstallConfig, pass_confirm: &str) -> bool {
        validate_username(&cfg.username).is_ok()
            && validate_hostname(&cfg.hostname).is_ok()
            && !cfg.user_password.is_empty()
            && cfg.user_password == pass_confirm
    }

    #[test]
    fn step_metadata_and_keyboard_catalog_invariants_hold() {
        assert_eq!(Step::ALL.len(), 7);
        for (i, st) in Step::ALL.iter().copied().enumerate() {
            assert_eq!(st.index(), i);
            assert_eq!(Step::from_index(i), st);
            assert!(!st.title().is_empty());
            assert!(!st.glyph().is_empty());
        }
        assert_eq!(Step::from_index(999), Step::Welcome);

        // Every keyboard layout must expose at least 1 valid variant and pass strict validation
        for kb in KEYBOARD_LAYOUTS {
            assert!(!kb.variants.is_empty(), "layout {} has no variants", kb.code);
            for v in kb.variants {
                assert!(
                    tandem_core::installer::validate_keyboard(kb.code, v.id).is_ok(),
                    "catalog entry ({}, {}) failed validator",
                    kb.code,
                    v.id
                );
            }
        }
        for lang in LANGUAGES {
            assert!(tandem_core::installer::validate_locale(lang.locale).is_ok());
        }
        for tz in TIMEZONES {
            assert!(tandem_core::installer::validate_timezone(tz.id).is_ok());
        }
    }

    #[test]
    fn disk_and_account_gating_enforce_locks_confirmation_and_unrestricted_length() {
        let disks = mock_disks();
        let mut cfg = InstallConfig {
            target_disk: "/dev/sda".into(), // locked Live USB
            ..InstallConfig::default()
        };
        assert!(!disk_valid(&cfg, &disks, ""));

        cfg.target_disk = "/dev/vda".into();
        assert!(disk_valid(&cfg, &disks, ""));

        // Enable LUKS2: empty or mismatched blocked; 1-char matching allowed
        cfg.encrypt_luks2 = true;
        assert!(!disk_valid(&cfg, &disks, ""));
        cfg.luks_passphrase = "1".into();
        assert!(!disk_valid(&cfg, &disks, "2"));
        assert!(disk_valid(&cfg, &disks, "1"));

        // Account step: 1-char and 300-char passwords both pass when confirmation matches
        assert!(!account_valid(&cfg, ""));
        cfg.user_password = "x".into();
        assert!(!account_valid(&cfg, "y"));
        assert!(account_valid(&cfg, "x"));

        let huge = "p".repeat(300);
        cfg.user_password = huge.clone();
        assert!(account_valid(&cfg, &huge));

        // UTF-8 CJK backspace popping never panics or corrupts scalar boundaries
        let mut full_name = String::from("张伟🙂");
        full_name.pop();
        assert_eq!(full_name, "张伟");
        full_name.pop();
        assert_eq!(full_name, "张");
    }

    #[test]
    fn theme_color_conversions_preserve_alpha_channel_bounds() {
        assert_eq!(rgba_to_argb(0x112233FF), 0xFF112233);
        assert_eq!(rgba_to_argb(0xAABBCC00), 0x00AABBCC);
        let reduced = compositor_overlay_tint(0xF5F8FCFF);
        assert_eq!(reduced & 0xFFFFFF00, 0xF5F8FC00);
        assert!((reduced & 0xFF) <= 18);
    }
}
