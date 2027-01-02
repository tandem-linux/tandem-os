//! Built-in TandemOS `密码与密钥` (`keyring`) native GPUI application.
//!
//! macOS Sequoia Passwords / Keychain 3-pane layout (`1000 x 620`, `three_pane_shell`):
//! - Pane 1 (`160px` frosted sidebar): 4 calm category rows (`SSH 密钥`, `GPG 密钥`, `网络`, `钥匙串状态`)
//!   with plain right-aligned counts.
//! - Pane 2 (`236px` item list): minimal `"搜索"` input + compact `+` button and clean 2-line list rows.
//! - Pane 3 (`flex_1()` detail sheet): calm `20px` semibold title + single quiet subtitle, followed by
//!   one Apple grouped inset card with `1px` hairline rows.

use crate::apps::common::{
    KeyEditResult, action_button, apply_text_key, close_builtin_window, format_bytes,
    open_standard_window, seg_tab, segmented_bar, three_pane_shell,
};
use crate::state::ShellStore;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, Stateful, Window, WindowHandle, div, prelude::*, px, rgba,
};
use std::path::{Path, PathBuf};
use tandem_core::{
    apps::keyring::{
        self as keyring_core, GpgKeyInfo, KeyringSnapshot, LocalVaultFile, NetworkProfileInfo,
        NetworkProfileKind, SecretItemMeta, SecurityCheckItem, SecurityCheckLevel, SshKeyInfo,
        SshPermissionStatus,
    },
    catalog,
    clipboard::write_wayland_clipboard,
    theme::ThemeTokens,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyringSection {
    Ssh,
    Gpg,
    Network,
    VaultStatus,
}

impl KeyringSection {
    const ALL: &'static [Self] = &[Self::Ssh, Self::Gpg, Self::Network, Self::VaultStatus];

    fn title(self) -> &'static str {
        match self {
            Self::Ssh => "SSH 密钥",
            Self::Gpg => "GPG 密钥",
            Self::Network => "网络",
            Self::VaultStatus => "钥匙串状态",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NetworkFilter {
    All,
    Wifi,
    Vpn,
    Ethernet,
}

impl NetworkFilter {
    const ALL: &'static [Self] = &[Self::All, Self::Wifi, Self::Vpn, Self::Ethernet];

    fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Wifi => "Wi-Fi",
            Self::Vpn => "VPN",
            Self::Ethernet => "有线",
        }
    }

    fn matches(self, kind: NetworkProfileKind) -> bool {
        match self {
            Self::All => true,
            Self::Wifi => kind == NetworkProfileKind::Wifi,
            Self::Vpn => matches!(kind, NetworkProfileKind::Vpn | NetworkProfileKind::WireGuard),
            Self::Ethernet => kind == NetworkProfileKind::Ethernet,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VaultTarget {
    Overview,
    SecretSearch,
    LocalVault(usize),
    CheckItem(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActiveInput {
    None,
    VaultFilter,
    SshName,
    SshComment,
    SecretQuery,
}

pub struct KeyringApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    section: KeyringSection,
    snapshot: KeyringSnapshot,
    initialized: bool,
    loading: bool,
    filter_query: String,
    selected_ssh: usize,
    selected_gpg: usize,
    selected_network: usize,
    selected_vault: VaultTarget,
    creating_ssh: bool,
    generating_ssh: bool,
    ssh_name_input: String,
    ssh_comment_input: String,
    network_filter: NetworkFilter,
    secret_query_input: String,
    secret_searching: bool,
    secret_results: Option<Vec<SecretItemMeta>>,
    secret_error: Option<String>,
    active_input: ActiveInput,
    copied_tag: Option<String>,
    error_message: Option<String>,
}

impl KeyringApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let mut app = Self {
            store,
            focus_handle,
            section: KeyringSection::Ssh,
            snapshot: KeyringSnapshot::default(),
            initialized: false,
            loading: true,
            filter_query: String::new(),
            selected_ssh: 0,
            selected_gpg: 0,
            selected_network: 0,
            selected_vault: VaultTarget::Overview,
            creating_ssh: false,
            generating_ssh: false,
            ssh_name_input: String::new(),
            ssh_comment_input: String::new(),
            network_filter: NetworkFilter::All,
            secret_query_input: String::new(),
            secret_searching: false,
            secret_results: None,
            secret_error: None,
            active_input: ActiveInput::None,
            copied_tag: None,
            error_message: None,
        };
        app.refresh(cx);
        app
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.error_message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let snap = cx
                .background_executor()
                .spawn(async move { KeyringSnapshot::load() })
                .await;
            let _ = this.update(cx, |app, cx| {
                let ssh_n = snap.ssh_keys.len();
                let gpg_n = snap.gpg_keys.len();
                let net_n = snap.network_profiles.len();
                app.snapshot = snap;
                app.initialized = true;
                app.loading = false;
                if app.selected_ssh >= ssh_n {
                    app.selected_ssh = 0;
                }
                if app.selected_gpg >= gpg_n {
                    app.selected_gpg = 0;
                }
                if app.selected_network >= net_n {
                    app.selected_network = 0;
                }
                app.clamp_vault_target();
                cx.notify();
            });
        })
        .detach();
    }

    fn clamp_vault_target(&mut self) {
        match self.selected_vault {
            VaultTarget::LocalVault(idx) if idx >= self.snapshot.local_vaults.len() => {
                self.selected_vault = VaultTarget::Overview;
            }
            VaultTarget::CheckItem(idx) if idx >= self.snapshot.checklist.len() => {
                self.selected_vault = VaultTarget::Overview;
            }
            _ => {}
        }
    }

    fn is_copied(&self, tag: &str) -> bool {
        self.copied_tag.as_deref() == Some(tag)
    }

    fn copy_to_clipboard(&mut self, content: String, tag: String, cx: &mut Context<Self>) {
        if content.trim().is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { write_wayland_clipboard(&content) })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(()) => {
                        app.copied_tag = Some(tag);
                        app.error_message = None;
                    }
                    Err(err) => {
                        app.error_message = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_ssh_create_form(&mut self, cx: &mut Context<Self>) {
        self.section = KeyringSection::Ssh;
        self.creating_ssh = true;
        self.error_message = None;
        self.copied_tag = None;
        self.active_input = ActiveInput::SshName;
        if self.ssh_name_input.is_empty() {
            self.ssh_name_input = "id_ed25519_tandem".into();
        }
        if self.ssh_comment_input.is_empty() {
            let user = std::env::var("USER").unwrap_or_else(|_| "user".into());
            self.ssh_comment_input = format!("{user}@tandem");
        }
        cx.notify();
    }

    fn close_ssh_create_form(&mut self, cx: &mut Context<Self>) {
        self.creating_ssh = false;
        self.error_message = None;
        if matches!(
            self.active_input,
            ActiveInput::SshName | ActiveInput::SshComment
        ) {
            self.active_input = ActiveInput::None;
        }
        cx.notify();
    }

    fn submit_create_ssh_key(&mut self, cx: &mut Context<Self>) {
        if self.generating_ssh {
            return;
        }
        let name = match keyring_core::validate_ssh_key_name(&self.ssh_name_input) {
            Ok(valid) => valid,
            Err(err) => {
                self.error_message = Some(err);
                cx.notify();
                return;
            }
        };
        let comment = self.ssh_comment_input.trim().to_string();
        self.generating_ssh = true;
        self.error_message = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let ssh_dir = keyring_core::default_ssh_dir();
                    let created = keyring_core::generate_ed25519_key(&ssh_dir, &name, &comment)?;
                    let snap = KeyringSnapshot::load();
                    Ok::<(SshKeyInfo, KeyringSnapshot), String>((created, snap))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.generating_ssh = false;
                match outcome {
                    Ok((created, snap)) => {
                        let new_idx = snap
                            .ssh_keys
                            .iter()
                            .position(|k| k.name == created.name)
                            .unwrap_or(0);
                        app.snapshot = snap;
                        app.initialized = true;
                        app.section = KeyringSection::Ssh;
                        app.selected_ssh = new_idx;
                        app.filter_query.clear();
                        app.creating_ssh = false;
                        app.active_input = ActiveInput::None;
                        app.ssh_name_input.clear();
                        app.ssh_comment_input.clear();
                        app.copied_tag = None;
                        app.error_message = None;
                    }
                    Err(err) => {
                        app.error_message = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn fix_ssh_permission(&mut self, path: PathBuf, key_name: String, cx: &mut Context<Self>) {
        self.error_message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    keyring_core::fix_ssh_key_permissions(&path)?;
                    Ok::<KeyringSnapshot, String>(KeyringSnapshot::load())
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                match outcome {
                    Ok(snap) => {
                        if let Some(pos) = snap.ssh_keys.iter().position(|k| k.name == key_name) {
                            app.selected_ssh = pos;
                        }
                        app.snapshot = snap;
                        app.error_message = None;
                    }
                    Err(err) => {
                        app.error_message = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn run_secret_search(&mut self, cx: &mut Context<Self>) {
        if self.secret_searching {
            return;
        }
        let query = self.secret_query_input.trim().to_string();
        self.secret_searching = true;
        self.secret_error = None;
        self.copied_tag = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { keyring_core::search_secret_items(&query) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.secret_searching = false;
                match outcome {
                    Ok(items) => {
                        app.secret_results = Some(items);
                        app.secret_error = None;
                    }
                    Err(err) => {
                        app.secret_results = None;
                        app.secret_error = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn filtered_ssh_indices(&self) -> Vec<usize> {
        let q = self.filter_query.trim().to_ascii_lowercase();
        self.snapshot
            .ssh_keys
            .iter()
            .enumerate()
            .filter(|(_, k)| {
                q.is_empty()
                    || k.name.to_ascii_lowercase().contains(&q)
                    || k.comment.to_ascii_lowercase().contains(&q)
                    || k.key_type.to_ascii_lowercase().contains(&q)
                    || k.fingerprint.to_ascii_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn active_ssh_index(&self, filtered: &[usize]) -> Option<usize> {
        if filtered.contains(&self.selected_ssh) {
            Some(self.selected_ssh)
        } else {
            filtered.first().copied()
        }
    }

    fn filtered_gpg_indices(&self) -> Vec<usize> {
        let q = self.filter_query.trim().to_ascii_lowercase();
        self.snapshot
            .gpg_keys
            .iter()
            .enumerate()
            .filter(|(_, k)| {
                q.is_empty()
                    || k.name.to_ascii_lowercase().contains(&q)
                    || k.email.to_ascii_lowercase().contains(&q)
                    || k.primary_uid.to_ascii_lowercase().contains(&q)
                    || k.key_id.to_ascii_lowercase().contains(&q)
                    || k.fingerprint.to_ascii_lowercase().contains(&q)
                    || k.algorithm.to_ascii_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn active_gpg_index(&self, filtered: &[usize]) -> Option<usize> {
        if filtered.contains(&self.selected_gpg) {
            Some(self.selected_gpg)
        } else {
            filtered.first().copied()
        }
    }

    fn filtered_network_indices(&self) -> Vec<usize> {
        let q = self.filter_query.trim().to_ascii_lowercase();
        self.snapshot
            .network_profiles
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                self.network_filter.matches(p.kind)
                    && (q.is_empty()
                        || p.name.to_ascii_lowercase().contains(&q)
                        || p.uuid.to_ascii_lowercase().contains(&q)
                        || p.raw_type.to_ascii_lowercase().contains(&q)
                        || p.kind.label().to_ascii_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn active_network_index(&self, filtered: &[usize]) -> Option<usize> {
        if filtered.contains(&self.selected_network) {
            Some(self.selected_network)
        } else {
            filtered.first().copied()
        }
    }

    fn filtered_vault_targets(&self) -> Vec<VaultTarget> {
        let q = self.filter_query.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        if q.is_empty() || "钥匙串概览 守护进程 gnome-keyring ssh-agent 状态".contains(&q)
        {
            out.push(VaultTarget::Overview);
        }
        if q.is_empty() || "条目查询 secret service secret-tool libsecret".contains(&q) {
            out.push(VaultTarget::SecretSearch);
        }
        for (idx, vault) in self.snapshot.local_vaults.iter().enumerate() {
            if q.is_empty()
                || vault.name.to_ascii_lowercase().contains(&q)
                || "钥匙串 密钥库".contains(&q)
            {
                out.push(VaultTarget::LocalVault(idx));
            }
        }
        for (idx, item) in self.snapshot.checklist.iter().enumerate() {
            if q.is_empty()
                || item.title.to_ascii_lowercase().contains(&q)
                || item.detail.to_ascii_lowercase().contains(&q)
                || item.id.to_ascii_lowercase().contains(&q)
            {
                out.push(VaultTarget::CheckItem(idx));
            }
        }
        if out.is_empty() {
            out.push(VaultTarget::Overview);
        }
        out
    }

    fn active_vault_target(&self, filtered: &[VaultTarget]) -> VaultTarget {
        if filtered.contains(&self.selected_vault) {
            self.selected_vault
        } else {
            filtered.first().copied().unwrap_or(VaultTarget::Overview)
        }
    }

    fn step_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.copied_tag = None;
        match self.section {
            KeyringSection::Ssh => {
                let list = self.filtered_ssh_indices();
                if let Some(cur) = self.active_ssh_index(&list)
                    && let Some(pos) = list.iter().position(|&x| x == cur)
                {
                    let next = (pos as isize + delta).clamp(0, list.len() as isize - 1) as usize;
                    self.selected_ssh = list[next];
                    self.creating_ssh = false;
                    cx.notify();
                }
            }
            KeyringSection::Gpg => {
                let list = self.filtered_gpg_indices();
                if let Some(cur) = self.active_gpg_index(&list)
                    && let Some(pos) = list.iter().position(|&x| x == cur)
                {
                    let next = (pos as isize + delta).clamp(0, list.len() as isize - 1) as usize;
                    self.selected_gpg = list[next];
                    cx.notify();
                }
            }
            KeyringSection::Network => {
                let list = self.filtered_network_indices();
                if let Some(cur) = self.active_network_index(&list)
                    && let Some(pos) = list.iter().position(|&x| x == cur)
                {
                    let next = (pos as isize + delta).clamp(0, list.len() as isize - 1) as usize;
                    self.selected_network = list[next];
                    cx.notify();
                }
            }
            KeyringSection::VaultStatus => {
                let list = self.filtered_vault_targets();
                let cur = self.active_vault_target(&list);
                if let Some(pos) = list.iter().position(|&x| x == cur) {
                    let next = (pos as isize + delta).clamp(0, list.len() as isize - 1) as usize;
                    self.selected_vault = list[next];
                    cx.notify();
                }
            }
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control
            && (key.eq_ignore_ascii_case("w") || key.eq_ignore_ascii_case("q"))
        {
            close_builtin_window(&self.store, catalog::KEYRING_ID, window, cx);
            return;
        }
        if ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("r") {
            self.refresh(cx);
            return;
        }
        if ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("f") {
            self.active_input = ActiveInput::VaultFilter;
            cx.notify();
            return;
        }
        if ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("n") {
            self.open_ssh_create_form(cx);
            return;
        }

        if self.active_input != ActiveInput::None {
            if key == "tab"
                && self.creating_ssh
                && matches!(
                    self.active_input,
                    ActiveInput::SshName | ActiveInput::SshComment
                )
            {
                self.active_input = match self.active_input {
                    ActiveInput::SshName => ActiveInput::SshComment,
                    _ => ActiveInput::SshName,
                };
                cx.notify();
                return;
            }
            let edit = match self.active_input {
                ActiveInput::VaultFilter => apply_text_key(&mut self.filter_query, ev),
                ActiveInput::SshName => apply_text_key(&mut self.ssh_name_input, ev),
                ActiveInput::SshComment => apply_text_key(&mut self.ssh_comment_input, ev),
                ActiveInput::SecretQuery => apply_text_key(&mut self.secret_query_input, ev),
                ActiveInput::None => KeyEditResult::Ignored,
            };
            match edit {
                KeyEditResult::Changed => cx.notify(),
                KeyEditResult::Escape => match self.active_input {
                    ActiveInput::SshName | ActiveInput::SshComment => {
                        self.close_ssh_create_form(cx);
                    }
                    ActiveInput::VaultFilter => {
                        if !self.filter_query.is_empty() {
                            self.filter_query.clear();
                        } else {
                            self.active_input = ActiveInput::None;
                        }
                        cx.notify();
                    }
                    ActiveInput::SecretQuery | ActiveInput::None => {
                        self.active_input = ActiveInput::None;
                        cx.notify();
                    }
                },
                KeyEditResult::Submit => match self.active_input {
                    ActiveInput::SshName | ActiveInput::SshComment => {
                        self.submit_create_ssh_key(cx);
                    }
                    ActiveInput::SecretQuery => {
                        self.run_secret_search(cx);
                    }
                    ActiveInput::VaultFilter | ActiveInput::None => {
                        self.active_input = ActiveInput::None;
                        cx.notify();
                    }
                },
                KeyEditResult::Ignored => {}
            }
            return;
        }

        match key {
            "escape" => {
                if self.creating_ssh {
                    self.close_ssh_create_form(cx);
                } else if !self.filter_query.is_empty() {
                    self.filter_query.clear();
                    cx.notify();
                }
            }
            "up" => self.step_selection(-1, cx),
            "down" => self.step_selection(1, cx),
            "/" => {
                self.active_input = ActiveInput::VaultFilter;
                cx.notify();
            }
            _ => {}
        }
    }

    fn section_count_text(&self, section: KeyringSection) -> String {
        if !self.initialized {
            return String::new();
        }
        match section {
            KeyringSection::Ssh => self.snapshot.ssh_keys.len().to_string(),
            KeyringSection::Gpg => self.snapshot.gpg_keys.len().to_string(),
            KeyringSection::Network => self.snapshot.network_profiles.len().to_string(),
            KeyringSection::VaultStatus => self.snapshot.checklist.len().to_string(),
        }
    }

    /// Pane 1 (`160px`): 4 clean Apple sidebar rows with subtle plain counts on the right.
    fn render_vault_rail(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let hover_bg = tokens.pill_hover_bg;

        div()
            .flex_1()
            .min_h_0()
            .pt(px(4.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .children(
                KeyringSection::ALL
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(idx, sec)| {
                        let active = self.section == sec;
                        let bg = if active {
                            tokens.accent_fill
                        } else {
                            0x00000000
                        };
                        let fg = if active {
                            tokens.accent_text
                        } else {
                            tokens.text_primary
                        };
                        let count_fg = if active {
                            tokens.accent_text
                        } else {
                            tokens.text_muted
                        };

                        div()
                            .id(("vault-cat", idx))
                            .w_full()
                            .px(px(10.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(rgba(bg))
                            .when(!active, move |el| el.hover(move |s| s.bg(rgba(hover_bg))))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.section = sec;
                                this.copied_tag = None;
                                this.error_message = None;
                                if sec != KeyringSection::Ssh {
                                    this.creating_ssh = false;
                                }
                                if sec != KeyringSection::VaultStatus
                                    && this.active_input == ActiveInput::SecretQuery
                                {
                                    this.active_input = ActiveInput::None;
                                }
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .min_w_0()
                                    .text_size(px(13.0))
                                    .font_weight(if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(rgba(fg))
                                    .truncate()
                                    .child(sec.title()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(count_fg))
                                    .flex_shrink_0()
                                    .child(self.section_count_text(sec)),
                            )
                    }),
            )
            .into_any_element()
    }

    /// Pane 2 (`236px`): Clean `"搜索"` input + compact `+` button + clean 2-line list rows.
    fn render_middle_list(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let filter_active = self.active_input == ActiveInput::VaultFilter;
        let filter_border = if filter_active {
            tokens.running_dot
        } else {
            tokens.hairline
        };
        let filter_display = if filter_active {
            format!("{}▏", self.filter_query)
        } else if self.filter_query.is_empty() {
            "搜索".into()
        } else {
            self.filter_query.clone()
        };
        let filter_fg = if !filter_active && self.filter_query.is_empty() {
            tokens.text_muted
        } else {
            tokens.text_primary
        };
        let hover_bg = tokens.pill_hover_bg;
        let creating_open = self.creating_ssh && self.section == KeyringSection::Ssh;
        let plus_bg = if creating_open {
            tokens.accent_fill
        } else {
            tokens.pill_inactive_bg
        };
        let plus_fg = if creating_open {
            tokens.accent_text
        } else {
            tokens.text_primary
        };

        let search_row = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .id("pane2-filter-box")
                    .flex_1()
                    .min_w_0()
                    .h(px(28.0))
                    .px(px(9.0))
                    .rounded(px(7.5))
                    .bg(rgba(tokens.pill_inactive_bg))
                    .border_1()
                    .border_color(rgba(filter_border))
                    .hover(move |s| s.bg(rgba(hover_bg)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.active_input = ActiveInput::VaultFilter;
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.0))
                            .text_color(rgba(filter_fg))
                            .truncate()
                            .child(filter_display),
                    )
                    .children((!self.filter_query.is_empty()).then(|| {
                        div()
                            .id("pane2-filter-clear")
                            .px(px(3.0))
                            .rounded(px(4.0))
                            .text_size(px(12.0))
                            .text_color(rgba(tokens.text_muted))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.filter_query.clear();
                                cx.notify();
                            }))
                            .child("×")
                    })),
            )
            .child(
                div()
                    .id("pane2-new-ssh-btn")
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded(px(7.5))
                    .bg(rgba(plus_bg))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .hover(move |s| s.bg(rgba(hover_bg)))
                    .cursor_pointer()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(15.5))
                    .text_color(rgba(plus_fg))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.creating_ssh && this.section == KeyringSection::Ssh {
                            this.close_ssh_create_form(cx);
                        } else {
                            this.open_ssh_create_form(cx);
                            window.focus(&this.focus_handle, cx);
                        }
                    }))
                    .child("+"),
            );

        let mut header = div()
            .p(px(10.0))
            .border_b_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(search_row);

        if self.section == KeyringSection::Network {
            let tabs = NetworkFilter::ALL
                .iter()
                .copied()
                .enumerate()
                .map(|(idx, filter)| {
                    seg_tab(
                        ("net-seg-tab", idx),
                        filter.label(),
                        self.network_filter == filter,
                        tokens,
                        cx.listener(move |this, _, _, cx| {
                            this.network_filter = filter;
                            this.selected_network = 0;
                            this.copied_tag = None;
                            cx.notify();
                        }),
                    )
                    .px(px(8.0))
                    .py(px(3.5))
                    .text_size(px(11.0))
                    .into_any_element()
                })
                .collect();
            header = header.child(segmented_bar(tabs, tokens));
        }

        let list_items = self.render_middle_items(tokens, cx);

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(header)
            .child(
                div()
                    .id(("pane2-list-scroll", self.section as usize))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(8.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(list_items),
            )
            .into_any_element()
    }

    fn render_middle_items(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        if !self.initialized && self.loading {
            return quiet_list_empty("正在加载…", tokens).into_any_element();
        }

        match self.section {
            KeyringSection::Ssh => {
                let indices = self.filtered_ssh_indices();
                let active_idx = self.active_ssh_index(&indices);
                if indices.is_empty() {
                    return quiet_list_empty(
                        if self.snapshot.ssh_keys.is_empty() {
                            "无 SSH 密钥"
                        } else {
                            "无匹配结果"
                        },
                        tokens,
                    )
                    .into_any_element();
                }
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .children(indices.into_iter().map(|orig_idx| {
                        let key = &self.snapshot.ssh_keys[orig_idx];
                        let selected = !self.creating_ssh && active_idx == Some(orig_idx);
                        render_ssh_list_row(orig_idx, key, selected, tokens, cx)
                    }))
                    .into_any_element()
            }
            KeyringSection::Gpg => {
                if !self.snapshot.status.gpg_available {
                    return quiet_list_empty("未安装 GnuPG", tokens).into_any_element();
                }
                let indices = self.filtered_gpg_indices();
                let active_idx = self.active_gpg_index(&indices);
                if indices.is_empty() {
                    return quiet_list_empty(
                        if self.snapshot.gpg_keys.is_empty() {
                            "无 GPG 密钥"
                        } else {
                            "无匹配结果"
                        },
                        tokens,
                    )
                    .into_any_element();
                }
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .children(indices.into_iter().map(|orig_idx| {
                        let key = &self.snapshot.gpg_keys[orig_idx];
                        let selected = active_idx == Some(orig_idx);
                        render_gpg_list_row(orig_idx, key, selected, tokens, cx)
                    }))
                    .into_any_element()
            }
            KeyringSection::Network => {
                if !self.snapshot.status.nmcli_available {
                    return quiet_list_empty("未安装 NetworkManager", tokens).into_any_element();
                }
                let indices = self.filtered_network_indices();
                let active_idx = self.active_network_index(&indices);
                if indices.is_empty() {
                    return quiet_list_empty("无匹配结果", tokens).into_any_element();
                }
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .children(indices.into_iter().map(|orig_idx| {
                        let profile = &self.snapshot.network_profiles[orig_idx];
                        let selected = active_idx == Some(orig_idx);
                        render_network_list_row(orig_idx, profile, selected, tokens, cx)
                    }))
                    .into_any_element()
            }
            KeyringSection::VaultStatus => {
                let targets = self.filtered_vault_targets();
                let active_target = self.active_vault_target(&targets);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .children(targets.into_iter().enumerate().map(|(list_idx, target)| {
                        let selected = active_target == target;
                        self.render_vault_list_row(list_idx, target, selected, tokens, cx)
                    }))
                    .into_any_element()
            }
        }
    }

    fn render_vault_list_row(
        &self,
        list_idx: usize,
        target: VaultTarget,
        selected: bool,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> StatefulRow {
        let (title, sub, warn) = match target {
            VaultTarget::Overview => {
                let warns = self
                    .snapshot
                    .checklist
                    .iter()
                    .filter(|c| c.level == SecurityCheckLevel::Warn)
                    .count();
                (
                    "钥匙串概览".to_string(),
                    if warns == 0 {
                        "全部检查项正常".to_string()
                    } else {
                        format!("{warns} 项需关注")
                    },
                    warns > 0,
                )
            }
            VaultTarget::SecretSearch => {
                let sub = match &self.secret_results {
                    Some(items) => format!("{} 个条目", items.len()),
                    None => "Secret Service 元数据".into(),
                };
                ("条目查询".to_string(), sub, false)
            }
            VaultTarget::LocalVault(idx) => {
                let vault = &self.snapshot.local_vaults[idx];
                let size_str = format_bytes(vault.size_bytes);
                let sub = if vault.is_default {
                    format!("默认钥匙串 · {size_str}")
                } else {
                    size_str
                };
                (vault.name.clone(), sub, false)
            }
            VaultTarget::CheckItem(idx) => {
                let item = &self.snapshot.checklist[idx];
                (
                    item.title.clone(),
                    item.level.label().to_string(),
                    item.level == SecurityCheckLevel::Warn,
                )
            }
        };

        clean_two_line_row(
            ("pane2-vault-item", list_idx),
            title,
            sub,
            selected,
            warn.then_some(0xF59E0BFF),
            tokens,
            cx.listener(move |this, _, _, cx| {
                this.selected_vault = target;
                this.copied_tag = None;
                cx.notify();
            }),
        )
    }

    /// Pane 3 (`flex_1()`): Clean Apple Detail Sheet (no top breadcrumb bar, no bottom status bar).
    fn render_right_inspector(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let body = match self.section {
            KeyringSection::Ssh => self.render_ssh_inspector(tokens, cx),
            KeyringSection::Gpg => self.render_gpg_inspector(tokens, cx),
            KeyringSection::Network => self.render_network_inspector(tokens, cx),
            KeyringSection::VaultStatus => self.render_vault_inspector(tokens, cx),
        };

        let mut content = div()
            .id(("pane3-inspector-scroll", self.section as usize))
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .px(px(28.0))
            .py(px(24.0))
            .flex()
            .flex_col()
            .gap(px(18.0));

        if let Some(err) = &self.error_message {
            let err_bg = if tokens.dark { 0xEF444424 } else { 0xFEE2E2CC };
            let err_fg = if tokens.dark { 0xFCA5A5FF } else { 0xB91C1CFF };
            content = content.child(
                div()
                    .px(px(14.0))
                    .py(px(9.0))
                    .rounded(px(9.0))
                    .bg(rgba(err_bg))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.0))
                            .text_color(rgba(err_fg))
                            .whitespace_normal()
                            .child(err.clone()),
                    )
                    .child(
                        div()
                            .id("error-banner-dismiss")
                            .px(px(4.0))
                            .cursor_pointer()
                            .text_size(px(13.0))
                            .text_color(rgba(err_fg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.error_message = None;
                                cx.notify();
                            }))
                            .child("×"),
                    ),
            );
        }

        content.child(body).into_any_element()
    }

    fn render_ssh_inspector(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        if self.creating_ssh {
            return self.render_ssh_create_sheet(tokens, cx);
        }

        if !self.initialized && self.loading {
            return quiet_detail_empty("正在读取 SSH 密钥…", None, tokens);
        }

        let indices = self.filtered_ssh_indices();
        let Some(active_idx) = self.active_ssh_index(&indices) else {
            let action = self.snapshot.ssh_keys.is_empty().then(|| {
                action_button(
                    "ssh-empty-new-btn",
                    "新建",
                    true,
                    tokens,
                    cx.listener(|this, _, window, cx| {
                        this.open_ssh_create_form(cx);
                        window.focus(&this.focus_handle, cx);
                    }),
                )
                .into_any_element()
            });
            let msg = if self.snapshot.ssh_keys.is_empty() {
                "暂无 SSH 密钥"
            } else {
                "未找到匹配的密钥"
            };
            return quiet_detail_empty(msg, action, tokens);
        };

        let key = &self.snapshot.ssh_keys[active_idx];
        self.render_ssh_detail(key, tokens, cx)
    }

    fn render_ssh_create_sheet(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let preview_name = if self.ssh_name_input.trim().is_empty() {
            "id_ed25519"
        } else {
            self.ssh_name_input.trim()
        };

        let rows = vec![
            grouped_input_row(
                "名称",
                "ssh-name-input",
                &self.ssh_name_input,
                "id_ed25519",
                self.active_input == ActiveInput::SshName,
                tokens,
                cx.listener(|this, _, window, cx| {
                    this.active_input = ActiveInput::SshName;
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }),
            ),
            grouped_input_row(
                "注释",
                "ssh-comment-input",
                &self.ssh_comment_input,
                "user@host",
                self.active_input == ActiveInput::SshComment,
                tokens,
                cx.listener(|this, _, window, cx| {
                    this.active_input = ActiveInput::SshComment;
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }),
            ),
            grouped_value_row(
                "文件位置",
                format!("~/.ssh/{preview_name}"),
                true,
                None,
                tokens,
            ),
        ];

        div()
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(detail_header(
                "新建 SSH 密钥".into(),
                "Ed25519 · 256 位".into(),
                false,
                None,
                tokens,
            ))
            .child(grouped_card(rows, tokens))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(action_button(
                        "ssh-create-cancel",
                        "取消",
                        false,
                        tokens,
                        cx.listener(|this, _, _, cx| this.close_ssh_create_form(cx)),
                    ))
                    .child(action_button(
                        "ssh-create-submit",
                        if self.generating_ssh { "新建中…" } else { "新建" },
                        true,
                        tokens,
                        cx.listener(|this, _, _, cx| this.submit_create_ssh_key(cx)),
                    )),
            )
            .into_any_element()
    }

    fn render_ssh_detail(
        &self,
        key: &SshKeyInfo,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let algo = ssh_algorithm_display(key);
        let perm_text = match key.permission {
            SshPermissionStatus::Secure(mode) => format!("私钥权限正常 ({mode:04o})"),
            SshPermissionStatus::TooPermissive(mode) => format!("私钥权限过宽 ({mode:04o})"),
            SshPermissionStatus::PublicOnly => "仅公钥".into(),
        };
        let subtitle = match key.bits {
            Some(bits) => format!("{algo} · {bits} 位 · {perm_text}"),
            None => format!("{algo} · {perm_text}"),
        };
        let unsafe_perm = key.permission.is_warning();

        let fix_action = if unsafe_perm {
            key.private_path.clone().map(|priv_path| {
                let fix_name = key.name.clone();
                action_button(
                    "cert-ssh-fix-perm",
                    "修复权限",
                    true,
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.fix_ssh_permission(priv_path.clone(), fix_name.clone(), cx);
                    }),
                )
                .into_any_element()
            })
        } else {
            None
        };

        let comment_val = if key.comment.is_empty() {
            "无".to_string()
        } else {
            key.comment.clone()
        };

        let fp_val = if key.fingerprint.trim().is_empty() {
            "不可用".to_string()
        } else {
            wrap_monospace_block(&key.fingerprint, 52)
        };
        let fp_action = (!key.fingerprint.trim().is_empty()).then(|| {
            let fp_copy = key.fingerprint.clone();
            let label = if self.is_copied("ssh-fp") {
                "已拷贝"
            } else {
                "拷贝"
            };
            action_button(
                "cert-ssh-copy-fp",
                label,
                false,
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.copy_to_clipboard(fp_copy.clone(), "ssh-fp".into(), cx);
                }),
            )
            .into_any_element()
        });

        let has_pub = !key.public_key.trim().is_empty();
        let pub_val = format_pubkey_preview(&key.public_key);
        let pub_action = has_pub.then(|| {
            let pub_copy = key.public_key.clone();
            let label = if self.is_copied("ssh-pub") {
                "已拷贝"
            } else {
                "拷贝公钥"
            };
            action_button(
                "cert-ssh-copy-pub",
                label,
                false,
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.copy_to_clipboard(pub_copy.clone(), "ssh-pub".into(), cx);
                }),
            )
            .into_any_element()
        });

        let location = key
            .private_path
            .as_deref()
            .or(key.pub_path.as_deref())
            .map(tilde_path)
            .unwrap_or_else(|| "未知".into());

        let rows = vec![
            grouped_value_row("注释", comment_val, false, None, tokens),
            grouped_value_row("SHA-256 指纹", fp_val, true, fp_action, tokens),
            grouped_value_row("公钥", pub_val, true, pub_action, tokens),
            grouped_value_row("文件位置", location, true, None, tokens),
        ];

        div()
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(detail_header(
                key.name.clone(),
                subtitle,
                unsafe_perm,
                fix_action,
                tokens,
            ))
            .child(grouped_card(rows, tokens))
            .into_any_element()
    }

    fn render_gpg_inspector(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        if !self.initialized && self.loading {
            return quiet_detail_empty("正在读取 GPG 密钥…", None, tokens);
        }
        if !self.snapshot.status.gpg_available {
            return quiet_detail_empty("未安装 GnuPG", None, tokens);
        }
        let indices = self.filtered_gpg_indices();
        let Some(active_idx) = self.active_gpg_index(&indices) else {
            let msg = if self.snapshot.gpg_keys.is_empty() {
                "暂无 GPG 密钥"
            } else {
                "未找到匹配的密钥"
            };
            return quiet_detail_empty(msg, None, tokens);
        };

        let key = &self.snapshot.gpg_keys[active_idx];
        let title = gpg_display_title(key);
        let subtitle = match key.bits {
            Some(bits) if bits > 0 => {
                format!("{} · {bits} 位 · {}", key.algorithm, key.status_label())
            }
            _ => format!("{} · {}", key.algorithm, key.status_label()),
        };

        let uid_text = if !key.uids.is_empty() {
            key.uids.join("\n")
        } else if !key.email.is_empty() {
            key.email.clone()
        } else {
            "无".into()
        };

        let id_action = (!key.key_id.is_empty()).then(|| {
            let id_copy = key.key_id.clone();
            let label = if self.is_copied("gpg-id") {
                "已拷贝"
            } else {
                "拷贝"
            };
            action_button(
                "cert-gpg-copy-id",
                label,
                false,
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.copy_to_clipboard(id_copy.clone(), "gpg-id".into(), cx);
                }),
            )
            .into_any_element()
        });

        let fp_raw = if key.fingerprint.is_empty() {
            key.key_id.clone()
        } else {
            key.fingerprint.clone()
        };
        let fp_display = if key.fingerprint.is_empty() {
            key.key_id.clone()
        } else {
            key.formatted_fingerprint()
        };
        let fp_action = (!fp_raw.is_empty()).then(|| {
            let label = if self.is_copied("gpg-fp") {
                "已拷贝"
            } else {
                "拷贝"
            };
            action_button(
                "cert-gpg-copy-fp",
                label,
                false,
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.copy_to_clipboard(fp_raw.clone(), "gpg-fp".into(), cx);
                }),
            )
            .into_any_element()
        });

        let expires = if key.expires.is_empty() || key.expires == "-" {
            "永不过期".into()
        } else {
            key.expires.clone()
        };

        let rows = vec![
            grouped_value_row("用户标识", uid_text, false, None, tokens),
            grouped_value_row("密钥 ID", key.key_id.clone(), true, id_action, tokens),
            grouped_value_row("指纹", fp_display, true, fp_action, tokens),
            grouped_value_row("创建日期", key.created.clone(), false, None, tokens),
            grouped_value_row("到期日期", expires, false, None, tokens),
            grouped_value_row("信任等级", gpg_validity_label(&key.validity), false, None, tokens),
        ];

        div()
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(detail_header(
                title,
                subtitle,
                key.expired || key.revoked,
                None,
                tokens,
            ))
            .child(grouped_card(rows, tokens))
            .into_any_element()
    }

    fn render_network_inspector(
        &self,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.initialized && self.loading {
            return quiet_detail_empty("正在读取网络配置…", None, tokens);
        }
        if !self.snapshot.status.nmcli_available {
            return quiet_detail_empty("未安装 NetworkManager", None, tokens);
        }
        let indices = self.filtered_network_indices();
        let Some(active_idx) = self.active_network_index(&indices) else {
            return quiet_detail_empty("暂无网络记录", None, tokens);
        };

        let profile = &self.snapshot.network_profiles[active_idx];
        let subtitle = format!("{} · 系统加密托管", profile.kind.label());

        let uuid_action = (!profile.uuid.is_empty()).then(|| {
            let uuid_copy = profile.uuid.clone();
            let label = if self.is_copied("net-uuid") {
                "已拷贝"
            } else {
                "拷贝"
            };
            action_button(
                "cert-net-copy-uuid",
                label,
                false,
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.copy_to_clipboard(uuid_copy.clone(), "net-uuid".into(), cx);
                }),
            )
            .into_any_element()
        });

        let rows = vec![
            grouped_value_row("类型", profile.kind.label().to_string(), false, None, tokens),
            grouped_value_row("接口协议", profile.raw_type.clone(), true, None, tokens),
            grouped_value_row("标识符", profile.uuid.clone(), true, uuid_action, tokens),
            grouped_value_row(
                "凭据存储",
                "口令由系统安全托管，不显示明文".into(),
                false,
                None,
                tokens,
            ),
        ];

        div()
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(detail_header(
                profile.name.clone(),
                subtitle,
                false,
                None,
                tokens,
            ))
            .child(grouped_card(rows, tokens))
            .into_any_element()
    }

    fn render_vault_inspector(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let targets = self.filtered_vault_targets();
        match self.active_vault_target(&targets) {
            VaultTarget::Overview => self.render_vault_overview_sheet(tokens, cx),
            VaultTarget::SecretSearch => self.render_secret_search_sheet(tokens, cx),
            VaultTarget::LocalVault(idx) => {
                if let Some(vault) = self.snapshot.local_vaults.get(idx) {
                    render_local_vault_detail(vault, tokens)
                } else {
                    self.render_vault_overview_sheet(tokens, cx)
                }
            }
            VaultTarget::CheckItem(idx) => {
                if let Some(item) = self.snapshot.checklist.get(idx) {
                    render_check_item_detail(item, tokens, cx)
                } else {
                    self.render_vault_overview_sheet(tokens, cx)
                }
            }
        }
    }

    fn render_vault_overview_sheet(
        &self,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let status = &self.snapshot.status;
        let total_checks = self.snapshot.checklist.len();
        let pass_checks = self
            .snapshot
            .checklist
            .iter()
            .filter(|c| c.level == SecurityCheckLevel::Pass)
            .count();
        let warn_checks = self
            .snapshot
            .checklist
            .iter()
            .filter(|c| c.level == SecurityCheckLevel::Warn)
            .count();

        let subtitle = format!(
            "通过 {pass_checks}/{total_checks} 项检查 · {} 个本地钥匙串",
            self.snapshot.local_vaults.len()
        );
        let refresh_btn = action_button(
            "overview-refresh-btn",
            if self.loading { "刷新中…" } else { "刷新" },
            false,
            tokens,
            cx.listener(|this, _, _, cx| this.refresh(cx)),
        )
        .into_any_element();

        let agent_text = if status.ssh_agent.socket_exists {
            match status.ssh_agent.loaded_keys {
                Some(n) => format!("运行中 · 已加载 {n} 把密钥"),
                None => "运行中".into(),
            }
        } else {
            "未运行".into()
        };

        let ssh_dir_text = if !status.ssh_dir.exists {
            "未创建".into()
        } else if let Some(mode) = status.ssh_dir.mode {
            if status.ssh_dir.permissions_secure {
                format!("正常 ({mode:04o})")
            } else {
                format!("过宽 ({mode:04o})")
            }
        } else {
            "已就绪".into()
        };

        let toolchain = format!(
            "ssh-keygen {} · gpg {} · nmcli {}",
            if status.ssh_keygen_available { "可用" } else { "未安装" },
            if status.gpg_available { "可用" } else { "未安装" },
            if status.nmcli_available { "可用" } else { "未安装" },
        );

        let service_rows = vec![
            grouped_value_row(
                "钥匙串守护",
                status.gnome_keyring.label().to_string(),
                false,
                None,
                tokens,
            ),
            grouped_value_row(
                "检索工具",
                if status.secret_tool_available {
                    "可用".into()
                } else {
                    "未安装".into()
                },
                false,
                None,
                tokens,
            ),
            grouped_value_row("SSH 代理", agent_text, false, None, tokens),
            grouped_value_row("SSH 目录", ssh_dir_text, false, None, tokens),
            grouped_value_row("命令行工具", toolchain, false, None, tokens),
        ];

        let hover_bg = tokens.pill_hover_bg;
        let check_rows: Vec<AnyElement> = self
            .snapshot
            .checklist
            .iter()
            .enumerate()
            .map(|(idx, item)| {
                let status_fg = if item.level == SecurityCheckLevel::Warn {
                    warn_text_color(tokens)
                } else {
                    tokens.text_muted
                };
                div()
                    .id(("overview-check-row", idx))
                    .w_full()
                    .px(px(18.0))
                    .py(px(12.5))
                    .hover(move |s| s.bg(rgba(hover_bg)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_vault = VaultTarget::CheckItem(idx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_size(px(12.5))
                            .text_color(rgba(tokens.text_primary))
                            .truncate()
                            .child(item.title.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .flex_shrink_0()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgba(status_fg))
                                    .child(item.level.label()),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(rgba(tokens.text_muted))
                                    .child("›"),
                            ),
                    )
                    .into_any_element()
            })
            .collect();

        let mut page = div()
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(detail_header(
                "钥匙串概览".into(),
                subtitle,
                warn_checks > 0,
                Some(refresh_btn),
                tokens,
            ))
            .child(grouped_card(service_rows, tokens));

        if !check_rows.is_empty() {
            page = page.child(grouped_card(check_rows, tokens));
        }

        page.into_any_element()
    }

    fn render_secret_search_sheet(
        &self,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let presets: &[(&str, &str)] = &[
            ("全部", ""),
            ("GitHub", "service=github"),
            ("SSH", "service=ssh"),
        ];

        let query_active = self.active_input == ActiveInput::SecretQuery;
        let border = if query_active {
            tokens.running_dot
        } else {
            tokens.hairline
        };
        let display = if query_active {
            format!("{}▏", self.secret_query_input)
        } else if self.secret_query_input.is_empty() {
            "搜索".into()
        } else {
            self.secret_query_input.clone()
        };
        let text_fg = if !query_active && self.secret_query_input.is_empty() {
            tokens.text_muted
        } else {
            tokens.text_primary
        };
        let hover_bg = tokens.pill_hover_bg;

        let toolbar = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .id("secret-query-input")
                    .flex_1()
                    .min_w_0()
                    .h(px(30.0))
                    .px(px(10.0))
                    .rounded(px(8.0))
                    .bg(rgba(tokens.pill_inactive_bg))
                    .border_1()
                    .border_color(rgba(border))
                    .hover(move |s| s.bg(rgba(hover_bg)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .text_size(px(12.5))
                    .text_color(rgba(text_fg))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.active_input = ActiveInput::SecretQuery;
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }))
                    .child(display),
            )
            .children(
                presets
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(idx, (label, query_val))| {
                        action_button(
                            ("secret-preset", idx),
                            label,
                            false,
                            tokens,
                            cx.listener(move |this, _, _, cx| {
                                this.secret_query_input = query_val.to_string();
                                this.active_input = ActiveInput::None;
                                this.run_secret_search(cx);
                            }),
                        )
                    }),
            )
            .child(action_button(
                "secret-search-btn",
                if self.secret_searching {
                    "查询中…"
                } else {
                    "查询"
                },
                true,
                tokens,
                cx.listener(|this, _, _, cx| this.run_secret_search(cx)),
            ));

        let mut page = div()
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(detail_header(
                "条目查询".into(),
                "Secret Service 只读元数据".into(),
                false,
                None,
                tokens,
            ))
            .child(toolbar);

        if let Some(err) = &self.secret_error {
            page = page.child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgba(if tokens.dark { 0xFCA5A5FF } else { 0xB91C1CFF }))
                    .child(err.clone()),
            );
        } else if let Some(results) = &self.secret_results {
            if results.is_empty() {
                page = page.child(
                    div()
                        .py(px(16.0))
                        .text_size(px(12.5))
                        .text_color(rgba(tokens.text_muted))
                        .child("无匹配条目"),
                );
            } else {
                let rows: Vec<AnyElement> = results
                    .iter()
                    .take(24)
                    .enumerate()
                    .map(|(idx, item)| {
                        let title = if item.label.is_empty() {
                            item.object_path.clone()
                        } else {
                            item.label.clone()
                        };
                        let obj_copy = item.object_path.clone();
                        let copy_tag = format!("secret-{idx}");
                        let btn_label = if self.is_copied(&copy_tag) {
                            "已拷贝"
                        } else {
                            "拷贝"
                        };
                        let mut meta_parts = Vec::new();
                        if !item.schema.is_empty() {
                            meta_parts.push(item.schema.clone());
                        }
                        for (k, v) in &item.attributes {
                            meta_parts.push(format!("{k}={v}"));
                        }
                        let meta_line = meta_parts.join(" · ");

                        div()
                            .px(px(18.0))
                            .py(px(12.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgba(tokens.text_primary))
                                            .truncate()
                                            .child(title),
                                    )
                                    .children((!meta_line.is_empty()).then(|| {
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(rgba(tokens.text_muted))
                                            .truncate()
                                            .child(meta_line)
                                    })),
                            )
                            .child(
                                action_button(
                                    ("secret-copy-path", idx),
                                    btn_label,
                                    false,
                                    tokens,
                                    cx.listener(move |this, _, _, cx| {
                                        this.copy_to_clipboard(
                                            obj_copy.clone(),
                                            copy_tag.clone(),
                                            cx,
                                        );
                                    }),
                                )
                                .flex_shrink_0(),
                            )
                            .into_any_element()
                    })
                    .collect();
                page = page.child(grouped_card(rows, tokens));
            }
        }

        page.into_any_element()
    }
}

type StatefulRow = Stateful<Div>;

impl Focusable for KeyringApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_keyring_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<KeyringApp>>> {
    open_standard_window(
        "密码与密钥",
        "tandem-keyring",
        1000.0,
        620.0,
        move |window, cx| KeyringApp::new(store, window, cx),
        cx,
    )
}

impl Render for KeyringApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (tokens, controls) = {
            let state = self.store.read(cx);
            (state.tokens(), state.window_controls_style())
        };
        let store_close = self.store.clone();
        let left_rail = self.render_vault_rail(&tokens, cx);
        let middle_list = self.render_middle_list(&tokens, cx);
        let right_inspector = self.render_right_inspector(&tokens, cx);

        three_pane_shell(
            window,
            "keyring",
            "密码与密钥",
            160.0,
            236.0,
            controls,
            &tokens,
            left_rail,
            middle_list,
            right_inspector,
            move |_, window, cx| {
                close_builtin_window(&store_close, catalog::KEYRING_ID, window, cx)
            },
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}

fn render_ssh_list_row(
    orig_idx: usize,
    key: &SshKeyInfo,
    selected: bool,
    tokens: &ThemeTokens,
    cx: &mut Context<KeyringApp>,
) -> StatefulRow {
    let sub = if key.comment.is_empty() {
        ssh_algorithm_display(key).to_string()
    } else {
        key.comment.clone()
    };
    let dot = key.permission.is_warning().then_some(0xF59E0BFF);

    clean_two_line_row(
        ("pane2-ssh-item", orig_idx),
        key.name.clone(),
        sub,
        selected,
        dot,
        tokens,
        cx.listener(move |this, _, _, cx| {
            this.selected_ssh = orig_idx;
            this.creating_ssh = false;
            this.copied_tag = None;
            cx.notify();
        }),
    )
}

fn render_gpg_list_row(
    orig_idx: usize,
    key: &GpgKeyInfo,
    selected: bool,
    tokens: &ThemeTokens,
    cx: &mut Context<KeyringApp>,
) -> StatefulRow {
    let sub = if !key.email.is_empty() {
        key.email.clone()
    } else if !key.key_id.is_empty() {
        key.key_id.clone()
    } else {
        key.algorithm.clone()
    };
    let dot = if key.revoked {
        Some(0xEF4444FF)
    } else if key.expired {
        Some(0xF59E0BFF)
    } else {
        None
    };

    clean_two_line_row(
        ("pane2-gpg-item", orig_idx),
        gpg_display_title(key),
        sub,
        selected,
        dot,
        tokens,
        cx.listener(move |this, _, _, cx| {
            this.selected_gpg = orig_idx;
            this.copied_tag = None;
            cx.notify();
        }),
    )
}

fn render_network_list_row(
    orig_idx: usize,
    profile: &NetworkProfileInfo,
    selected: bool,
    tokens: &ThemeTokens,
    cx: &mut Context<KeyringApp>,
) -> StatefulRow {
    clean_two_line_row(
        ("pane2-net-item", orig_idx),
        profile.name.clone(),
        profile.kind.label().to_string(),
        selected,
        None,
        tokens,
        cx.listener(move |this, _, _, cx| {
            this.selected_network = orig_idx;
            this.copied_tag = None;
            cx.notify();
        }),
    )
}

fn render_local_vault_detail(vault: &LocalVaultFile, tokens: &ThemeTokens) -> AnyElement {
    let mode_secure = vault.mode.is_none_or(|m| m & 0o077 == 0);
    let perm_text = match vault.mode {
        Some(m) if mode_secure => format!("正常 ({m:04o})"),
        Some(m) => format!("过宽 ({m:04o})"),
        None => "未知".into(),
    };
    let kind_label = if vault.is_default {
        "默认登录钥匙串"
    } else {
        "独立钥匙串"
    };
    let size_text = format_bytes(vault.size_bytes);
    let subtitle = format!("{kind_label} · {size_text}");

    let rows = vec![
        grouped_value_row("类型", kind_label.into(), false, None, tokens),
        grouped_value_row("大小", size_text, false, None, tokens),
        grouped_value_row("文件权限", perm_text, false, None, tokens),
        grouped_value_row("解锁方式", "随登录会话解锁".into(), false, None, tokens),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(detail_header(
            vault.name.clone(),
            subtitle,
            !mode_secure,
            None,
            tokens,
        ))
        .child(grouped_card(rows, tokens))
        .into_any_element()
}

fn render_check_item_detail(
    item: &SecurityCheckItem,
    tokens: &ThemeTokens,
    cx: &mut Context<KeyringApp>,
) -> AnyElement {
    let jump_action = if item.id == "ssh-perms" || item.id == "ssh-dir" {
        Some(
            action_button(
                "check-jump-ssh",
                "查看",
                false,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.section = KeyringSection::Ssh;
                    cx.notify();
                }),
            )
            .into_any_element(),
        )
    } else if item.id == "gpg-expiry" {
        Some(
            action_button(
                "check-jump-gpg",
                "查看",
                false,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.section = KeyringSection::Gpg;
                    cx.notify();
                }),
            )
            .into_any_element(),
        )
    } else {
        None
    };

    let rows = vec![
        grouped_value_row("状态", item.level.label().to_string(), false, None, tokens),
        grouped_value_row("详情", item.detail.clone(), false, None, tokens),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(detail_header(
            item.title.clone(),
            item.level.label().to_string(),
            item.level == SecurityCheckLevel::Warn,
            jump_action,
            tokens,
        ))
        .child(grouped_card(rows, tokens))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn clean_two_line_row<F>(
    id: (&'static str, usize),
    title: String,
    subtitle: String,
    selected: bool,
    status_dot: Option<u32>,
    tokens: &ThemeTokens,
    on_click: F,
) -> StatefulRow
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let bg = if selected {
        tokens.accent_fill
    } else {
        0x00000000
    };
    let title_fg = if selected {
        tokens.accent_text
    } else {
        tokens.text_primary
    };
    let hover = tokens.pill_hover_bg;

    div()
        .id(id)
        .w_full()
        .px(px(10.0))
        .py(px(7.5))
        .rounded(px(8.0))
        .bg(rgba(bg))
        .when(!selected, move |el| el.hover(move |s| s.bg(rgba(hover))))
        .cursor_pointer()
        .flex()
        .flex_col()
        .gap(px(2.5))
        .on_click(on_click)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .text_size(px(13.0))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(rgba(title_fg))
                        .truncate()
                        .child(title),
                )
                .children(status_dot.map(|dot_rgba| {
                    div()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded_full()
                        .bg(rgba(dot_rgba))
                        .flex_shrink_0()
                })),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(rgba(tokens.text_muted))
                .truncate()
                .child(subtitle),
        )
}

fn detail_header(
    title: String,
    subtitle: String,
    warn_subtitle: bool,
    right_action: Option<AnyElement>,
    tokens: &ThemeTokens,
) -> Div {
    let sub_color = if warn_subtitle {
        warn_text_color(tokens)
    } else {
        tokens.text_muted
    };

    div()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(tokens.text_primary))
                        .truncate()
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(rgba(sub_color))
                        .child(subtitle),
                ),
        )
        .children(right_action)
}

fn grouped_card(rows: Vec<AnyElement>, tokens: &ThemeTokens) -> Div {
    let hairline = tokens.hairline;
    div()
        .w_full()
        .rounded(px(12.0))
        .bg(rgba(tokens.widget_bg))
        .border_1()
        .border_color(rgba(hairline))
        .overflow_hidden()
        .flex()
        .flex_col()
        .children(rows.into_iter().enumerate().map(|(idx, row)| {
            div()
                .w_full()
                .when(idx > 0, move |el| {
                    el.border_t_1().border_color(rgba(hairline))
                })
                .child(row)
        }))
}

fn grouped_value_row(
    label: &'static str,
    value: String,
    monospace: bool,
    action: Option<AnyElement>,
    tokens: &ThemeTokens,
) -> AnyElement {
    let mut val_el = div()
        .flex_1()
        .min_w_0()
        .text_size(px(12.5))
        .line_height(px(18.5))
        .text_color(rgba(tokens.text_primary))
        .whitespace_normal();
    if monospace {
        val_el = val_el.font_family("monospace").text_size(px(12.0));
    }

    div()
        .px(px(18.0))
        .py(px(13.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(14.0))
        .child(
            div()
                .w(px(92.0))
                .flex_shrink_0()
                .text_size(px(12.5))
                .text_color(rgba(tokens.text_muted))
                .child(label),
        )
        .child(val_el.child(value))
        .children(action)
        .into_any_element()
}

fn grouped_input_row<F>(
    label: &'static str,
    id: impl Into<ElementId>,
    value: &str,
    placeholder: &'static str,
    active: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> AnyElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let border = if active {
        tokens.running_dot
    } else {
        tokens.hairline
    };
    let display = if active {
        format!("{value}▏")
    } else if value.is_empty() {
        placeholder.to_string()
    } else {
        value.to_string()
    };
    let fg = if !active && value.is_empty() {
        tokens.text_muted
    } else {
        tokens.text_primary
    };
    let hover = tokens.pill_hover_bg;

    div()
        .px(px(18.0))
        .py(px(10.0))
        .flex()
        .items_center()
        .gap(px(14.0))
        .child(
            div()
                .w(px(92.0))
                .flex_shrink_0()
                .text_size(px(12.5))
                .text_color(rgba(tokens.text_muted))
                .child(label),
        )
        .child(
            div()
                .id(id)
                .flex_1()
                .min_w_0()
                .h(px(30.0))
                .px(px(10.0))
                .rounded(px(7.5))
                .bg(rgba(tokens.pill_inactive_bg))
                .border_1()
                .border_color(rgba(border))
                .hover(move |s| s.bg(rgba(hover)))
                .cursor_pointer()
                .flex()
                .items_center()
                .overflow_hidden()
                .text_size(px(12.5))
                .text_color(rgba(fg))
                .on_click(on_click)
                .child(display),
        )
        .into_any_element()
}

fn quiet_list_empty(text: &'static str, tokens: &ThemeTokens) -> Div {
    div()
        .py(px(28.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.0))
        .text_color(rgba(tokens.text_muted))
        .child(text)
}

fn quiet_detail_empty(
    title: &'static str,
    action: Option<AnyElement>,
    tokens: &ThemeTokens,
) -> AnyElement {
    div()
        .py(px(72.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(14.0))
                .text_color(rgba(tokens.text_muted))
                .child(title),
        )
        .children(action)
        .into_any_element()
}

fn ssh_algorithm_display(key: &SshKeyInfo) -> &'static str {
    match key.key_type.to_ascii_lowercase().as_str() {
        "ssh-ed25519" | "ed25519" => "Ed25519",
        "sk-ssh-ed25519@openssh.com" | "ed25519-sk" => "Ed25519-SK",
        "ssh-rsa" | "rsa" => "RSA",
        "ecdsa-sha2-nistp256"
        | "ecdsa-sha2-nistp384"
        | "ecdsa-sha2-nistp521"
        | "ecdsa" => "ECDSA",
        "sk-ecdsa-sha2-nistp256@openssh.com" | "ecdsa-sk" => "ECDSA-SK",
        "ssh-dss" | "dsa" => "DSA",
        _ => "SSH",
    }
}

fn format_pubkey_preview(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "无公钥文件".into();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    const LINE_LEN: usize = 50;
    if chars.len() <= LINE_LEN {
        return trimmed.to_string();
    }
    if chars.len() <= LINE_LEN * 2 {
        let first: String = chars[..LINE_LEN].iter().collect();
        let second: String = chars[LINE_LEN..].iter().collect();
        return format!("{first}\n{second}");
    }
    let first: String = chars[..LINE_LEN].iter().collect();
    let mid: String = chars[LINE_LEN..LINE_LEN + 22].iter().collect();
    let tail: String = chars[chars.len() - 24..].iter().collect();
    format!("{first}\n{mid}…{tail}")
}

fn wrap_monospace_block(raw: &str, line_width: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || line_width == 0 {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= line_width {
        return trimmed.to_string();
    }
    chars
        .chunks(line_width)
        .map(|chunk| chunk.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

fn warn_text_color(tokens: &ThemeTokens) -> u32 {
    if tokens.dark { 0xFCD34DFF } else { 0xB45309FF }
}

fn tilde_path(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME")
        && !home.is_empty()
        && let Ok(rel) = path.strip_prefix(home)
    {
        let rel_str = rel.display().to_string();
        if rel_str.is_empty() {
            return "~".into();
        }
        return format!("~/{rel_str}");
    }
    path.display().to_string()
}

fn gpg_display_title(key: &GpgKeyInfo) -> String {
    if !key.name.is_empty() {
        key.name.clone()
    } else if !key.primary_uid.is_empty() {
        key.primary_uid.clone()
    } else if !key.key_id.is_empty() {
        format!("GPG {}", key.key_id)
    } else {
        "OpenPGP 公钥".into()
    }
}

fn gpg_validity_label(code: &str) -> String {
    match code {
        "u" => "终极信任".into(),
        "f" => "完全信任".into(),
        "m" => "部分信任".into(),
        "e" => "已过期".into(),
        "r" => "已吊销".into(),
        "n" => "无信任标记".into(),
        "-" | "q" | "" => "未知".into(),
        other => other.to_string(),
    }
}
