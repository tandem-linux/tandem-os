//! Built-in TandemOS `隐私与安全性` (`audit`) GPUI application.
//!
//! Modeled after macOS System Settings → Privacy & Security:
//! - Split frosted sidebar (`940 × 600`, `216px` left rail) listing authorized subjects,
//!   `活动记录`, `沙盒扩展`, and a single bottom global revoke action.
//! - Calm subject capability pane with a top session switch and a single grouped
//!   inset card with `1px` hairline dividers for the 8 permission scopes.
//! - Hairline activity timeline with short local timestamps (`HH:MM`) and subtle
//!   right-aligned decision labels.

use crate::{
    apps::common::{
        KeyEditResult, action_button, app_shell_layout, apply_text_key, close_builtin_window,
        danger_button, format_bytes, ios_toggle, open_standard_window, seg_tab, segmented_bar,
    },
    state::ShellStore,
};
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    Stateful, Window, WindowHandle, div, prelude::*, px, rgba,
};
use std::path::PathBuf;
use tandem_core::{
    apps::audit::{
        AgentGrant, AgentKind, AuditDecision, AuditEvent, AuditStore, ChecklistPluginInfo,
        ChecklistProfile, DEFAULT_CHECKLIST_REGISTRY, PermissionScope, SandboxRuntimeStatus,
        probe_sandbox_runtime, scan_checklist_plugins,
    },
    catalog,
    clipboard::write_wayland_clipboard,
    theme::ThemeTokens,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AuditNav {
    Subject(usize),
    ActivityLog,
    SandboxExtensions,
}

pub struct AuditApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    audit_store: AuditStore,
    nav: AuditNav,
    plugins: Vec<ChecklistPluginInfo>,
    sandbox: SandboxRuntimeStatus,
    scanning: bool,
    decision_filter: Option<AuditDecision>,
    search_query: String,
    search_focused: bool,
    copied_recent: bool,
}

impl AuditApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let audit_store = AuditStore::load_default();
        let sandbox = SandboxRuntimeStatus {
            bwrap_available: false,
            bwrap_version: None,
            prlimit_available: false,
            registry_dir: PathBuf::from(DEFAULT_CHECKLIST_REGISTRY),
            registry_exists: false,
            registry_root_owned: false,
            registry_mode_safe: false,
        };

        let mut app = Self {
            store,
            focus_handle,
            audit_store,
            nav: AuditNav::Subject(0),
            plugins: Vec::new(),
            sandbox,
            scanning: true,
            decision_filter: None,
            search_query: String::new(),
            search_focused: false,
            copied_recent: false,
        };
        app.refresh_environment(false, cx);
        app
    }

    fn refresh_environment(&mut self, reload_store: bool, cx: &mut Context<Self>) {
        self.scanning = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (reloaded_store, plugins, sandbox) = cx
                .background_executor()
                .spawn(async move {
                    let store_opt = reload_store.then(AuditStore::load_default);
                    let reg = PathBuf::from(DEFAULT_CHECKLIST_REGISTRY);
                    let plugins = scan_checklist_plugins(&reg);
                    let sandbox = probe_sandbox_runtime(&reg);
                    (store_opt, plugins, sandbox)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Some(fresh) = reloaded_store {
                    app.audit_store = fresh;
                    if let AuditNav::Subject(idx) = app.nav
                        && !app.audit_store.grants.is_empty()
                        && idx >= app.audit_store.grants.len()
                    {
                        app.nav = AuditNav::Subject(0);
                    }
                }
                app.plugins = plugins;
                app.sandbox = sandbox;
                app.scanning = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn emergency_revoke(&mut self, cx: &mut Context<Self>) {
        if let Ok(summary) = self.audit_store.revoke_all_active_sessions() {
            self.copied_recent = false;
            let body = if summary.affected_subjects.is_empty() {
                "当前无活动会话或写入授权".to_string()
            } else {
                format!(
                    "已关闭 {} 个活动会话并收回 {} 项修改权限",
                    summary.revoked_sessions, summary.revoked_scopes
                )
            };
            self.store.update(cx, |s, cx| {
                s.notifications
                    .push_local("隐私与安全性", "已撤销全部活动授权", &body);
                cx.notify();
            });
        }
        cx.notify();
    }

    fn toggle_grant_scope(
        &mut self,
        grant_id: &str,
        scope: PermissionScope,
        cx: &mut Context<Self>,
    ) {
        if self.audit_store.toggle_scope(grant_id, scope).is_ok() {
            self.copied_recent = false;
        }
        cx.notify();
    }

    fn toggle_grant_session(&mut self, grant_id: &str, cx: &mut Context<Self>) {
        if self.audit_store.toggle_session(grant_id).is_ok() {
            self.copied_recent = false;
        }
        cx.notify();
    }

    fn copy_audit_summary(&mut self, cx: &mut Context<Self>) {
        let text = self.audit_store.export_audit_summary();
        if write_wayland_clipboard(&text).is_ok() {
            self.copied_recent = true;
            cx.notify();
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control && (key == "w" || key == "q") {
            close_builtin_window(&self.store, catalog::AUDIT_ID, window, cx);
            return;
        }
        if ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("r") {
            self.refresh_environment(true, cx);
            return;
        }

        if !self.search_focused {
            if key == "/" {
                self.nav = AuditNav::ActivityLog;
                self.search_focused = true;
                cx.notify();
                return;
            }
            if !ev.keystroke.modifiers.control
                && !ev.keystroke.modifiers.alt
                && !ev.keystroke.modifiers.platform
            {
                let target_nav = match key {
                    "1" if !self.audit_store.grants.is_empty() => Some(AuditNav::Subject(0)),
                    "2" if self.audit_store.grants.len() > 1 => Some(AuditNav::Subject(1)),
                    "3" if self.audit_store.grants.len() > 2 => Some(AuditNav::Subject(2)),
                    "4" => Some(AuditNav::ActivityLog),
                    "5" => Some(AuditNav::SandboxExtensions),
                    _ => None,
                };
                if let Some(next_nav) = target_nav {
                    self.nav = next_nav;
                    cx.notify();
                    return;
                }
            }
            if self.nav == AuditNav::ActivityLog {
                if key == "escape"
                    && (!self.search_query.is_empty() || self.decision_filter.is_some())
                {
                    self.search_query.clear();
                    self.decision_filter = None;
                    cx.notify();
                    return;
                }
                if key == "backspace" && !self.search_query.is_empty() {
                    self.search_query.pop();
                    self.search_focused = true;
                    cx.notify();
                    return;
                }
            }
        }

        if self.search_focused {
            match apply_text_key(&mut self.search_query, ev) {
                KeyEditResult::Changed => {
                    self.copied_recent = false;
                    cx.notify();
                }
                KeyEditResult::Submit => {
                    self.search_focused = false;
                    cx.notify();
                }
                KeyEditResult::Escape => {
                    if !self.search_query.is_empty() {
                        self.search_query.clear();
                    } else {
                        self.search_focused = false;
                    }
                    cx.notify();
                }
                KeyEditResult::Ignored => {}
            }
        }
    }

    fn render_sidebar(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let hover_bg = tokens.pill_hover_bg;
        let inactive_dot = if tokens.dark {
            0xFFFFFF24
        } else {
            0x0F172A1E
        };

        let mut subject_rows: Vec<Stateful<Div>> =
            Vec::with_capacity(self.audit_store.grants.len());
        for (idx, grant) in self.audit_store.grants.iter().enumerate() {
            let selected = self.nav == AuditNav::Subject(idx);
            let dot_color = if grant.active_session {
                tokens.status_ok
            } else {
                inactive_dot
            };

            subject_rows.push(
                div()
                    .id(("audit-nav-subject", idx))
                    .w_full()
                    .px(px(10.0))
                    .py(px(7.5))
                    .rounded(px(8.0))
                    .bg(rgba(if selected {
                        tokens.accent_fill
                    } else {
                        0x00000000
                    }))
                    .when(!selected, |el| el.hover(move |s| s.bg(rgba(hover_bg))))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.nav = AuditNav::Subject(idx);
                        this.search_focused = false;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.0))
                            .font_weight(if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgba(if selected {
                                tokens.accent_text
                            } else {
                                tokens.text_primary
                            }))
                            .child(subject_title(grant.kind)),
                    )
                    .child(
                        div()
                            .w(px(6.5))
                            .h(px(6.5))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(rgba(dot_color)),
                    ),
            );
        }

        let activity_selected = self.nav == AuditNav::ActivityLog;
        let sandbox_selected = self.nav == AuditNav::SandboxExtensions;

        let activity_row = div()
            .id("audit-nav-activity")
            .w_full()
            .px(px(10.0))
            .py(px(7.5))
            .rounded(px(8.0))
            .bg(rgba(if activity_selected {
                tokens.accent_fill
            } else {
                0x00000000
            }))
            .when(!activity_selected, |el| {
                el.hover(move |s| s.bg(rgba(hover_bg)))
            })
            .cursor_pointer()
            .flex()
            .items_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.nav = AuditNav::ActivityLog;
                cx.notify();
            }))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(if activity_selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(rgba(if activity_selected {
                        tokens.accent_text
                    } else {
                        tokens.text_primary
                    }))
                    .child("活动记录"),
            );

        let sandbox_row = div()
            .id("audit-nav-sandbox")
            .w_full()
            .px(px(10.0))
            .py(px(7.5))
            .rounded(px(8.0))
            .bg(rgba(if sandbox_selected {
                tokens.accent_fill
            } else {
                0x00000000
            }))
            .when(!sandbox_selected, |el| {
                el.hover(move |s| s.bg(rgba(hover_bg)))
            })
            .cursor_pointer()
            .flex()
            .items_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.nav = AuditNav::SandboxExtensions;
                this.search_focused = false;
                cx.notify();
            }))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(if sandbox_selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(rgba(if sandbox_selected {
                        tokens.accent_text
                    } else {
                        tokens.text_primary
                    }))
                    .child("沙盒扩展"),
            );

        let has_active_grants = self.audit_store.active_grant_count() > 0
            || self
                .audit_store
                .grants
                .iter()
                .any(|g| g.elevated_scope_count() > 0);

        let revoke_control: AnyElement = if has_active_grants {
            danger_button(
                "audit-revoke-all",
                "撤销全部活动授权",
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.emergency_revoke(cx);
                }),
            )
            .w_full()
            .flex()
            .justify_center()
            .into_any_element()
        } else {
            action_button(
                "audit-revoke-all",
                "撤销全部活动授权",
                false,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.emergency_revoke(cx);
                }),
            )
            .w_full()
            .flex()
            .justify_center()
            .into_any_element()
        };

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .children(subject_rows)
                    .child(
                        div()
                            .my(px(6.0))
                            .mx(px(6.0))
                            .h(px(1.0))
                            .bg(rgba(tokens.hairline)),
                    )
                    .child(activity_row)
                    .child(sandbox_row),
            )
            .child(div().pt(px(8.0)).w_full().child(revoke_control))
            .into_any_element()
    }

    fn render_subject_pane(
        &self,
        requested_idx: usize,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let grants_len = self.audit_store.grants.len();
        if grants_len == 0 {
            return div()
                .flex_1()
                .min_h_0()
                .w_full()
                .p(px(24.0))
                .child(
                    grouped_inset_card(tokens).p(px(18.0)).child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgba(tokens.text_muted))
                            .child("当前未配置任何授权主体"),
                    ),
                )
                .into_any_element();
        }

        let selected_idx = requested_idx.min(grants_len - 1);
        let grant = &self.audit_store.grants[selected_idx];
        let active = grant.active_session;
        let grant_id_for_session = grant.id.clone();

        let header = div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(
                div()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(tokens.text_primary))
                    .child(subject_title(grant.kind)),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgba(tokens.text_muted))
                    .child(subject_subtitle(grant)),
            );

        let session_card = grouped_inset_card(tokens)
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(tokens.text_primary))
                    .child("允许会话访问"),
            )
            .child(ios_toggle(
                ("audit-session-toggle", selected_idx),
                active,
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.toggle_grant_session(&grant_id_for_session, cx);
                }),
            ));

        let total_scopes = PermissionScope::ALL.len();
        let mut scope_rows: Vec<Stateful<Div>> = Vec::with_capacity(total_scopes);
        for (si, &scope) in PermissionScope::ALL.iter().enumerate() {
            let enabled = grant.has_scope(scope);
            let grant_id_for_scope = grant.id.clone();

            let row = div()
                .id(("audit-scope-row", selected_idx * 16 + si))
                .w_full()
                .px(px(16.0))
                .py(px(11.0))
                .when(si + 1 < total_scopes, |el| {
                    el.border_b_1().border_color(rgba(tokens.hairline))
                })
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgba(if active {
                                    tokens.text_primary
                                } else {
                                    tokens.text_secondary
                                }))
                                .child(scope_title(scope)),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(rgba(tokens.text_muted))
                                .child(scope_plain_description(scope)),
                        ),
                )
                .child(
                    div().flex_shrink_0().child(ios_toggle(
                        ("audit-scope-toggle", selected_idx * 16 + si),
                        enabled,
                        tokens,
                        cx.listener(move |this, _, _, cx| {
                            this.toggle_grant_scope(&grant_id_for_scope, scope, cx);
                        }),
                    )),
                );

            scope_rows.push(row);
        }

        let scopes_card = grouped_inset_card(tokens)
            .flex()
            .flex_col()
            .children(scope_rows);

        div()
            .id("audit-subject-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .px(px(24.0))
            .py(px(20.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(header)
            .child(session_card)
            .child(scopes_card)
            .into_any_element()
    }

    fn render_activity_pane(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let seg_items: Vec<AnyElement> = vec![
            seg_tab(
                ("audit-seg", 0_usize),
                "全部",
                self.decision_filter.is_none(),
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.decision_filter = None;
                    cx.notify();
                }),
            )
            .into_any_element(),
            seg_tab(
                ("audit-seg", 1_usize),
                "已允许",
                self.decision_filter == Some(AuditDecision::Allowed),
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.decision_filter = Some(AuditDecision::Allowed);
                    cx.notify();
                }),
            )
            .into_any_element(),
            seg_tab(
                ("audit-seg", 2_usize),
                "已拦截",
                self.decision_filter == Some(AuditDecision::Denied),
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.decision_filter = Some(AuditDecision::Denied);
                    cx.notify();
                }),
            )
            .into_any_element(),
            seg_tab(
                ("audit-seg", 3_usize),
                "已撤销",
                self.decision_filter == Some(AuditDecision::Revoked),
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.decision_filter = Some(AuditDecision::Revoked);
                    cx.notify();
                }),
            )
            .into_any_element(),
        ];

        let search_border = if self.search_focused {
            tokens.accent_text
        } else {
            tokens.hairline
        };
        let search_display = if self.search_query.is_empty() {
            if self.search_focused {
                "|".to_string()
            } else {
                "搜索".to_string()
            }
        } else if self.search_focused {
            format!("{}|", self.search_query)
        } else {
            self.search_query.clone()
        };
        let hover_bg = tokens.pill_hover_bg;

        let search_field = div()
            .w(px(176.0))
            .h(px(30.0))
            .rounded(px(8.0))
            .bg(rgba(tokens.pill_inactive_bg))
            .border_1()
            .border_color(rgba(search_border))
            .flex()
            .items_center()
            .overflow_hidden()
            .child(
                div()
                    .id("audit-search-input")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px(px(10.0))
                    .hover(move |s| s.bg(rgba(hover_bg)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.search_focused = true;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(rgba(if self.search_query.is_empty() {
                                tokens.text_muted
                            } else {
                                tokens.text_primary
                            }))
                            .child(search_display),
                    ),
            )
            .when(!self.search_query.is_empty(), |el| {
                el.child(
                    div()
                        .id("audit-search-clear")
                        .h_full()
                        .px(px(8.0))
                        .hover(move |s| s.bg(rgba(hover_bg)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .text_color(rgba(tokens.text_muted))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.search_query.clear();
                            cx.notify();
                        }))
                        .child("×"),
                )
            });

        let matched = self
            .audit_store
            .filter_events(self.decision_filter, &self.search_query);
        let has_filters = self.decision_filter.is_some() || !self.search_query.is_empty();

        let list_body: AnyElement = if matched.is_empty() {
            grouped_inset_card(tokens)
                .py(px(32.0))
                .px(px(20.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgba(tokens.text_muted))
                        .child("暂无匹配的活动记录"),
                )
                .when(has_filters, |el| {
                    el.child(action_button(
                        "audit-reset-filters",
                        "清除",
                        false,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.decision_filter = None;
                            this.search_query.clear();
                            this.search_focused = false;
                            cx.notify();
                        }),
                    ))
                })
                .into_any_element()
        } else {
            let total = matched.len();
            let mut rows: Vec<Stateful<Div>> = Vec::with_capacity(total);
            for (idx, ev) in matched.into_iter().enumerate() {
                rows.push(render_activity_row(idx, idx + 1 < total, ev, tokens));
            }
            grouped_inset_card(tokens)
                .flex()
                .flex_col()
                .children(rows)
                .into_any_element()
        };

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(24.0))
                    .pt(px(20.0))
                    .pb(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(tokens.text_primary))
                                    .child("活动记录"),
                            )
                            .child(action_button(
                                "audit-copy-log",
                                if self.copied_recent { "已复制" } else { "复制" },
                                false,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    this.copy_audit_summary(cx);
                                }),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(segmented_bar(seg_items, tokens))
                            .child(search_field),
                    ),
            )
            .child(
                div()
                    .id("audit-activity-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .px(px(24.0))
                    .pb(px(20.0))
                    .flex()
                    .flex_col()
                    .child(list_body),
            )
            .into_any_element()
    }

    fn render_sandbox_pane(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_primary))
                            .child("沙盒扩展"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgba(tokens.text_muted))
                            .child("第三方扩展均在无网络隔离环境中受限运行"),
                    ),
            )
            .child(action_button(
                "audit-refresh-sandbox",
                if self.scanning { "刷新中" } else { "刷新" },
                false,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.refresh_environment(true, cx);
                }),
            ));

        let (bwrap_label, bwrap_ok) = if self.scanning {
            ("检测中", None)
        } else if self.sandbox.bwrap_available {
            ("已就绪", Some(true))
        } else {
            ("未安装", Some(false))
        };

        let (prlimit_label, prlimit_ok) = if self.scanning {
            ("检测中", None)
        } else if self.sandbox.prlimit_available {
            ("已启用", Some(true))
        } else {
            ("不可用", Some(false))
        };

        let (registry_label, registry_ok) = if self.scanning {
            ("检测中", None)
        } else if !self.sandbox.registry_exists {
            ("仅内置扩展", Some(true))
        } else if self.sandbox.registry_root_owned && self.sandbox.registry_mode_safe {
            ("校验通过", Some(true))
        } else {
            ("权限异常", Some(false))
        };

        let runtime_card = grouped_inset_card(tokens)
            .flex()
            .flex_col()
            .child(sandbox_kv_row(
                "进程隔离引擎",
                bwrap_label,
                bwrap_ok,
                true,
                tokens,
            ))
            .child(sandbox_kv_row(
                "资源配额限制",
                prlimit_label,
                prlimit_ok,
                true,
                tokens,
            ))
            .child(sandbox_kv_row(
                "扩展目录校验",
                registry_label,
                registry_ok,
                false,
                tokens,
            ));

        let extensions_card: AnyElement = if self.plugins.is_empty() {
            grouped_inset_card(tokens)
                .px(px(16.0))
                .py(px(16.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgba(tokens.text_muted))
                        .child("未安装第三方扩展"),
                )
                .into_any_element()
        } else {
            let total = self.plugins.len();
            let mut rows: Vec<Stateful<Div>> = Vec::with_capacity(total);
            for (idx, plugin) in self.plugins.iter().enumerate() {
                rows.push(render_plugin_row(idx, idx + 1 < total, plugin, tokens));
            }
            grouped_inset_card(tokens)
                .flex()
                .flex_col()
                .children(rows)
                .into_any_element()
        };

        let extensions_section = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .px(px(4.0))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(tokens.text_muted))
                    .child("已安装扩展"),
            )
            .child(extensions_card);

        div()
            .id("audit-sandbox-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .px(px(24.0))
            .py(px(20.0))
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(header)
            .child(runtime_card)
            .child(extensions_section)
            .into_any_element()
    }
}

impl Focusable for AuditApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Open the native TandemOS `隐私与安全性` window (`940 × 600`, Wayland `app_id = "tandem-audit"`).
pub fn open_audit_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<AuditApp>>> {
    open_standard_window(
        "隐私与安全性",
        "tandem-audit",
        940.0,
        600.0,
        move |window, cx| AuditApp::new(store, window, cx),
        cx,
    )
}

impl Render for AuditApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (tokens, controls) = {
            let state = self.store.read(cx);
            (state.tokens(), state.window_controls_style())
        };
        let store_close = self.store.clone();

        let sidebar_body = self.render_sidebar(&tokens, cx);
        let main_body = match self.nav {
            AuditNav::Subject(idx) => self.render_subject_pane(idx, &tokens, cx),
            AuditNav::ActivityLog => self.render_activity_pane(&tokens, cx),
            AuditNav::SandboxExtensions => self.render_sandbox_pane(&tokens, cx),
        };

        app_shell_layout(
            window,
            "audit",
            "隐私与安全性",
            "",
            216.0,
            controls,
            &tokens,
            sidebar_body,
            main_body,
            move |_, window, cx| close_builtin_window(&store_close, catalog::AUDIT_ID, window, cx),
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}

fn grouped_inset_card(tokens: &ThemeTokens) -> Div {
    div()
        .w_full()
        .rounded(px(12.0))
        .bg(rgba(tokens.widget_bg))
        .border_1()
        .border_color(rgba(tokens.hairline))
        .overflow_hidden()
}

fn subject_title(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::BuiltinAssistant => "本机 AI 助手",
        AgentKind::LocalMcpHost => "MCP 本地桥接",
        AgentKind::ThirdPartyChecklist => "清单扩展",
    }
}

fn subject_subtitle(grant: &AgentGrant) -> &'static str {
    if !grant.active_session {
        return match grant.kind {
            AgentKind::ThirdPartyChecklist => "仅在单次确认后生效",
            AgentKind::BuiltinAssistant | AgentKind::LocalMcpHost => "当前会话访问已关闭",
        };
    }
    match grant.kind {
        AgentKind::BuiltinAssistant => "仅在当前登录会话内有效",
        AgentKind::LocalMcpHost => "空闲 30 分钟后自动结束会话",
        AgentKind::ThirdPartyChecklist => "仅在单次确认后生效",
    }
}

fn scope_title(scope: PermissionScope) -> &'static str {
    match scope {
        PermissionScope::WindowRead => "窗口状态读取",
        PermissionScope::WindowLayout => "窗口布局调整",
        PermissionScope::FilesRead => "选定目录读取",
        PermissionScope::FilesWrite => "选定文件修改",
        PermissionScope::ClipboardRead => "剪贴板读取",
        PermissionScope::AudioControl => "音频音量调节",
        PermissionScope::Notifications => "发送桌面通知",
        PermissionScope::ChecklistCopy => "清单副本核对",
    }
}

fn scope_plain_description(scope: PermissionScope) -> &'static str {
    match scope {
        PermissionScope::WindowRead => "查看当前活动窗口标题与工作区状态",
        PermissionScope::WindowLayout => "调整窗口平铺排布、焦点与工作区位置",
        PermissionScope::FilesRead => "读取已选定目录与文件的基本信息",
        PermissionScope::FilesWrite => "在已选定目录中创建、移动、重命名或删除文件",
        PermissionScope::ClipboardRead => "读取剪贴板中的当前文本内容",
        PermissionScope::AudioControl => "调节系统输出音量与静音状态",
        PermissionScope::Notifications => "在通知中心显示提醒与任务回执",
        PermissionScope::ChecklistCopy => "经确认后创建或归档清单任务副本",
    }
}

fn clean_actor_name(raw: &str) -> &str {
    if raw.contains("org.tandem.assistant") {
        "本机 AI 助手"
    } else if raw.contains("org.tandem.aci.mcp") {
        "MCP 本地桥接"
    } else if raw.contains("tandem.checklist.sandbox") {
        "清单扩展"
    } else if raw.contains("系统安全策略") {
        "系统安全策略"
    } else {
        raw.split_once(" (").map_or(raw, |(head, _)| head).trim()
    }
}

fn format_short_time(epoch_secs: u64) -> String {
    if let Ok(seconds) = i64::try_from(epoch_secs)
        && let Ok(dt) = gio::glib::DateTime::from_unix_local(seconds)
        && let Ok(hm) = dt.format("%H:%M")
    {
        return hm.to_string();
    }
    let secs_in_day = epoch_secs % 86_400;
    format!(
        "{:02}:{:02}",
        secs_in_day / 3_600,
        (secs_in_day % 3_600) / 60
    )
}

fn decision_status_label(decision: AuditDecision, dark: bool) -> (&'static str, u32) {
    match decision {
        AuditDecision::Allowed => ("已允许", if dark { 0x34D399FF } else { 0x059669FF }),
        AuditDecision::Denied => ("已拦截", if dark { 0xFBBF24FF } else { 0xD97706FF }),
        AuditDecision::Revoked => ("已撤销", if dark { 0xF87171FF } else { 0xDC2626FF }),
    }
}

fn render_activity_row(
    idx: usize,
    has_divider: bool,
    ev: &AuditEvent,
    tokens: &ThemeTokens,
) -> Stateful<Div> {
    let (status_text, status_fg) = decision_status_label(ev.decision, tokens.dark);
    let subtitle = format!("{} · {}", clean_actor_name(&ev.actor), scope_title(ev.scope));

    div()
        .id(("audit-event-row", idx))
        .w_full()
        .px(px(16.0))
        .py(px(11.0))
        .when(has_divider, |el| {
            el.border_b_1().border_color(rgba(tokens.hairline))
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(px(14.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(14.0))
                .child(
                    div()
                        .w(px(42.0))
                        .flex_shrink_0()
                        .text_size(px(12.0))
                        .text_color(rgba(tokens.text_muted))
                        .child(format_short_time(ev.timestamp_epoch)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgba(tokens.text_primary))
                                .child(ev.action.clone()),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(rgba(tokens.text_muted))
                                .child(subtitle),
                        ),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(status_fg))
                .child(status_text),
        )
}

fn sandbox_kv_row(
    title: &'static str,
    value: &'static str,
    status_ok: Option<bool>,
    has_divider: bool,
    tokens: &ThemeTokens,
) -> Div {
    let value_color = match status_ok {
        None => tokens.text_muted,
        Some(true) => tokens.text_secondary,
        Some(false) => {
            if tokens.dark {
                0xFBBF24FF
            } else {
                0xD97706FF
            }
        }
    };

    div()
        .w_full()
        .px(px(16.0))
        .py(px(11.5))
        .when(has_divider, |el| {
            el.border_b_1().border_color(rgba(tokens.hairline))
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(tokens.text_primary))
                .child(title),
        )
        .child(
            div()
                .text_size(px(12.5))
                .text_color(rgba(value_color))
                .child(value),
        )
}

fn checklist_profile_label(profile: ChecklistProfile) -> &'static str {
    match profile {
        ChecklistProfile::V1 => "标准清单协议",
        ChecklistProfile::V2 => "支持副本核对",
        ChecklistProfile::Unknown => "未知协议",
    }
}

fn render_plugin_row(
    idx: usize,
    has_divider: bool,
    plugin: &ChecklistPluginInfo,
    tokens: &ThemeTokens,
) -> Stateful<Div> {
    let trusted = plugin.is_trusted();
    let status_fg = if trusted {
        if tokens.dark { 0x34D399FF } else { 0x059669FF }
    } else if tokens.dark {
        0xFBBF24FF
    } else {
        0xD97706FF
    };

    let meta_text = if let Some(first_warn) = plugin.hygiene_warnings.first() {
        format!("{} · {first_warn}", checklist_profile_label(plugin.profile))
    } else if plugin.provider_present {
        format!(
            "{} · {}",
            checklist_profile_label(plugin.profile),
            format_bytes(plugin.provider_size)
        )
    } else {
        checklist_profile_label(plugin.profile).to_string()
    };

    div()
        .id(("audit-sandbox-plugin", idx))
        .w_full()
        .px(px(16.0))
        .py(px(11.0))
        .when(has_divider, |el| {
            el.border_b_1().border_color(rgba(tokens.hairline))
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(px(14.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(tokens.text_primary))
                        .child(plugin.name.clone()),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.5))
                        .text_color(rgba(tokens.text_muted))
                        .child(meta_text),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(status_fg))
                .child(if trusted { "已验证" } else { "未通过校验" }),
        )
}
