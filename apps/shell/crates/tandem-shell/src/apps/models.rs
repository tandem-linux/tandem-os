//! Built-in TandemOS `本地模型` (`models`) GPUI application.
//!
//! Apple Human Interface Guidelines (macOS Sequoia / Tahoe) single-canvas preferences sheet:
//! - Calm 3-column hardware summary card (`处理器` | `可用内存` | `推理加速`)
//! - 4-row grouped inset card for default capability routing (`默认模型分配`)
//! - Clean 2-column model library (`推荐模型` | `已下载` | `高级设置`)

use crate::apps::common::{
    action_button, close_builtin_window, format_bytes, ios_toggle, open_standard_window,
    progress_bar, seg_tab, segmented_bar, single_canvas_shell, surface_card,
};
use crate::state::{ShellStore, open_files_window};
use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, SharedString, Window, WindowHandle, div, prelude::*, px, rgba,
};
use std::path::{Path, PathBuf};
use tandem_core::{
    apps::models::{
        self, ComputeProfile, GpuDevice, IDLE_UNLOAD_PRESETS, InferenceBackend, LocalModelFile,
        ModelRole, ModelRuntimeConfig, RecommendedModelStatus,
    },
    catalog,
    clipboard::write_wayland_clipboard,
    files::open_with_default_app,
    theme::ThemeTokens,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WorkspaceMode {
    Catalog,
    Installed,
    Scheduler,
}

pub struct ModelsApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    mode: WorkspaceMode,
    user_selected_mode: bool,
    role_filter: Option<ModelRole>,
    compute: ComputeProfile,
    installed: Vec<LocalModelFile>,
    catalog: Vec<RecommendedModelStatus>,
    scan_dirs: Vec<PathBuf>,
    config: ModelRuntimeConfig,
    config_path: Option<PathBuf>,
    scanning: bool,
    copied_path: Option<String>,
}

impl ModelsApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let config_path = models::config_path();
        let config = config_path
            .as_deref()
            .and_then(|path| ModelRuntimeConfig::load(path).ok())
            .unwrap_or_default();

        let scan_dirs = models::default_model_dirs();
        let catalog = models::resolve_recommended_models(&[]);
        let mut app = Self {
            store,
            focus_handle,
            mode: WorkspaceMode::Catalog,
            user_selected_mode: false,
            role_filter: None,
            compute: ComputeProfile::default(),
            installed: Vec::new(),
            catalog,
            scan_dirs,
            config,
            config_path,
            scanning: false,
            copied_path: None,
        };
        app.refresh_all(cx);
        app
    }

    fn refresh_all(&mut self, cx: &mut Context<Self>) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let dirs = self.scan_dirs.clone();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let (profile, scanned) = cx
                .background_executor()
                .spawn(async move {
                    let profile = models::probe_compute_profile();
                    let scanned = models::scan_model_dirs(&dirs);
                    (profile, scanned)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.scanning = false;
                let found = scanned.len();
                app.compute = profile;
                app.catalog = models::resolve_recommended_models(&scanned);
                app.installed = scanned;

                if !app.user_selected_mode {
                    app.mode = if found == 0 {
                        WorkspaceMode::Catalog
                    } else {
                        WorkspaceMode::Installed
                    };
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_config(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.config_path.as_deref() {
            let _ = self.config.save(path);
        }
        cx.notify();
    }

    fn select_backend(&mut self, backend: InferenceBackend, cx: &mut Context<Self>) {
        if self.config.backend == backend {
            return;
        }
        self.config.backend = backend;
        self.save_config(cx);
    }

    fn toggle_active_model(&mut self, model: &LocalModelFile, cx: &mut Context<Self>) {
        if self.config.is_active_model(model) {
            self.config.set_active_for_role(model.role, None);
        } else {
            let path_str = model.path.to_string_lossy().to_string();
            self.config.set_active_for_role(model.role, Some(path_str));
        }
        self.save_config(cx);
    }

    fn focus_role_slot(&mut self, role: ModelRole, cx: &mut Context<Self>) {
        self.user_selected_mode = true;
        let matching_installed = self.installed.iter().any(|m| m.role == role);
        if matching_installed {
            self.role_filter = Some(role);
            self.mode = WorkspaceMode::Installed;
        } else {
            self.role_filter = None;
            self.mode = WorkspaceMode::Catalog;
        }
        cx.notify();
    }

    fn copy_path(&mut self, path_text: String, cx: &mut Context<Self>) {
        self.store.read(cx).clipboard.push(path_text.clone());
        self.copied_path = Some(path_text.clone());
        cx.notify();

        cx.spawn(async move |_, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { write_wayland_clipboard(&path_text) })
                .await;
        })
        .detach();
    }

    fn open_models_dir(&mut self, cx: &mut Context<Self>) {
        let dir = models::primary_user_model_dir();
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let files_open = self.store.read(cx).files_handle.is_some();
        if !files_open {
            self.store.update(cx, |s, _| {
                s.files_initial_dir = Some(dir);
            });
            open_files_window(&self.store, cx);
            return;
        }

        let store = self.store.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { open_with_default_app(&dir) })
                .await;
            let _ = this.update(cx, |_, cx| {
                if res.is_err() {
                    open_files_window(&store, cx);
                }
            });
        })
        .detach();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control
            && (key.eq_ignore_ascii_case("w") || key.eq_ignore_ascii_case("q"))
        {
            let store = self.store.clone();
            close_builtin_window(&store, catalog::MODELS_ID, window, cx);
            return;
        }
        if key == "f5" || (ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("r")) {
            self.refresh_all(cx);
            return;
        }
        if ev.keystroke.modifiers.control {
            match key {
                "1" => {
                    self.user_selected_mode = true;
                    self.mode = WorkspaceMode::Catalog;
                    cx.notify();
                }
                "2" => {
                    self.user_selected_mode = true;
                    self.mode = WorkspaceMode::Installed;
                    cx.notify();
                }
                "3" => {
                    self.user_selected_mode = true;
                    self.mode = WorkspaceMode::Scheduler;
                    cx.notify();
                }
                _ => {}
            }
        }
    }

    /// Top Hardware Summary: one cohesive surface card divided into 3 columns by `1px` vertical hairlines.
    fn render_hardware_summary(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let cpu_name = clean_cpu_name(&self.compute.cpu_model);
        let ram_text = if self.compute.total_ram_bytes > 0 {
            format!(
                "{} / {}",
                format_bytes(self.compute.available_ram_bytes),
                format_bytes(self.compute.total_ram_bytes)
            )
        } else {
            "—".to_string()
        };
        let avail_ram_frac = if self.compute.total_ram_bytes == 0 {
            0.0
        } else {
            (self.compute.available_ram_bytes as f64 / self.compute.total_ram_bytes as f64)
                .clamp(0.0, 1.0) as f32
        };
        let gpu_name = clean_gpu_name(&self.compute.gpus);

        let backend_tabs: Vec<AnyElement> = InferenceBackend::ALL
            .iter()
            .enumerate()
            .map(|(idx, &backend)| {
                seg_tab(
                    ("models-hw-backend", idx),
                    backend_tab_label(backend),
                    self.config.backend == backend,
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.select_backend(backend, cx);
                    }),
                )
                .into_any_element()
            })
            .collect();

        let col_cpu = div()
            .flex_1()
            .min_w_0()
            .px(px(18.0))
            .py(px(14.0))
            .border_r_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgba(tokens.text_muted))
                    .child("处理器"),
            )
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(tokens.text_primary))
                    .overflow_hidden()
                    .child(cpu_name),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgba(tokens.text_muted))
                    .child(format!("{} 线程", self.compute.cpu_cores)),
            );

        let col_ram = div()
            .flex_1()
            .min_w_0()
            .px(px(18.0))
            .py(px(14.0))
            .border_r_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgba(tokens.text_muted))
                    .child("可用内存"),
            )
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(tokens.text_primary))
                    .overflow_hidden()
                    .child(ram_text),
            )
            .child(
                div()
                    .h(px(18.0))
                    .flex()
                    .items_center()
                    .child(progress_bar(avail_ram_frac, tokens.running_dot, tokens)),
            );

        let col_accel = div()
            .flex_1()
            .min_w_0()
            .px(px(18.0))
            .py(px(14.0))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgba(tokens.text_muted))
                    .child("推理加速"),
            )
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(tokens.text_primary))
                    .overflow_hidden()
                    .child(gpu_name),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(segmented_bar(backend_tabs, tokens)),
            );

        div()
            .w_full()
            .flex_shrink_0()
            .rounded(px(13.0))
            .bg(rgba(tokens.widget_bg))
            .border_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .child(col_cpu)
            .child(col_ram)
            .child(col_accel)
            .into_any_element()
    }

    /// Default Model Slots: one clean 4-row Apple-HIG grouped inset card titled `"默认模型分配"`.
    fn render_default_slots(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let role_count = ModelRole::ALL.len();
        let rows = ModelRole::ALL.iter().enumerate().map(|(idx, &role)| {
            let bound_path = self.config.active_for_role(role).map(str::to_string);
            let bound_name = bound_path.as_deref().map(|raw_path| {
                if let Some(matched) = self.catalog.iter().find(|entry| {
                    entry
                        .installed_file
                        .as_ref()
                        .is_some_and(|f| f.path.to_string_lossy() == raw_path)
                }) {
                    return matched.model.display_name.to_string();
                }
                let fname = Path::new(raw_path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| raw_path.to_string());
                truncate_chars(&fname, 38)
            });
            let is_bound = bound_name.is_some();

            let mut trailing = div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(rgba(if is_bound {
                            tokens.text_primary
                        } else {
                            tokens.text_muted
                        }))
                        .child(bound_name.unwrap_or_else(|| "未设置".to_string())),
                )
                .child(subtle_text_pill(
                    ("models-slot-change", idx),
                    "更改",
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.focus_role_slot(role, cx);
                    }),
                ));

            if is_bound {
                trailing = trailing.child(subtle_text_pill(
                    ("models-slot-clear", idx),
                    "清除",
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.config.set_active_for_role(role, None);
                        this.save_config(cx);
                    }),
                ));
            }

            div()
                .w_full()
                .px(px(18.0))
                .py(px(10.0))
                .when(idx + 1 < role_count, |el| {
                    el.border_b_1().border_color(rgba(tokens.hairline))
                })
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(tokens.text_primary))
                        .child(role_capability_name(role)),
                )
                .child(trailing)
        });

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(7.0))
            .child(
                div()
                    .pl(px(4.0))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(tokens.text_muted))
                    .child("默认模型分配"),
            )
            .child(
                div()
                    .w_full()
                    .rounded(px(13.0))
                    .bg(rgba(tokens.widget_bg))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            .into_any_element()
    }

    /// Model Library Section: header bar (`推荐模型` | `已下载` | `高级设置` + `"打开模型文件夹"`) and content.
    fn render_library_section(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let mode_tabs = vec![
            seg_tab(
                "models-tab-catalog",
                "推荐模型",
                self.mode == WorkspaceMode::Catalog,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.user_selected_mode = true;
                    this.mode = WorkspaceMode::Catalog;
                    cx.notify();
                }),
            )
            .into_any_element(),
            seg_tab(
                "models-tab-installed",
                "已下载",
                self.mode == WorkspaceMode::Installed,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.user_selected_mode = true;
                    this.mode = WorkspaceMode::Installed;
                    cx.notify();
                }),
            )
            .into_any_element(),
            seg_tab(
                "models-tab-advanced",
                "高级设置",
                self.mode == WorkspaceMode::Scheduler,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.user_selected_mode = true;
                    this.mode = WorkspaceMode::Scheduler;
                    cx.notify();
                }),
            )
            .into_any_element(),
        ];

        let header_bar = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(segmented_bar(mode_tabs, tokens))
            .child(action_button(
                "models-open-folder",
                "打开模型文件夹",
                false,
                tokens,
                cx.listener(|this, _, _, cx| this.open_models_dir(cx)),
            ));

        let content = match self.mode {
            WorkspaceMode::Catalog => self.render_catalog_grid(tokens, cx),
            WorkspaceMode::Installed => self.render_installed_grid(tokens, cx),
            WorkspaceMode::Scheduler => self.render_advanced_settings(tokens, cx),
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(header_bar)
            .child(content)
            .into_any_element()
    }

    fn render_catalog_grid(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let primary_dir = models::primary_user_model_dir();

        let rows: Vec<AnyElement> = self
            .catalog
            .chunks(2)
            .enumerate()
            .map(|(row_idx, chunk)| {
                let mut row = div()
                    .id(("models-cat-row", row_idx))
                    .w_full()
                    .flex()
                    .gap(px(12.0))
                    .children(chunk.iter().enumerate().map(|(col_idx, item)| {
                        let idx = row_idx * 2 + col_idx;
                        self.render_catalog_card(idx, item, &primary_dir, tokens, cx)
                    }));
                if chunk.len() == 1 {
                    row = row.child(
                        div()
                            .id(("models-cat-spacer", row_idx))
                            .flex_1()
                            .min_w_0(),
                    );
                }
                row.into_any_element()
            })
            .collect();

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .children(rows)
            .into_any_element()
    }

    fn render_catalog_card(
        &self,
        idx: usize,
        item: &RecommendedModelStatus,
        primary_dir: &Path,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rec = &item.model;
        let installed = item.installed_file.clone();
        let is_active = installed
            .as_ref()
            .is_some_and(|f| self.config.is_active_model(f));

        let clean_size = rec.footprint_label.trim_start_matches("约 ").trim();
        let metadata = format!(
            "{clean_size} · {} · 建议 {} GB 内存",
            rec.quantization, rec.min_ram_gib
        );

        let action: AnyElement = if let Some(file) = installed {
            action_button(
                ("models-cat-action", idx),
                if is_active { "当前默认" } else { "设为默认" },
                false,
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.toggle_active_model(&file, cx);
                }),
            )
            .into_any_element()
        } else {
            let copy_path_str = primary_dir
                .join(rec.expected_filename)
                .to_string_lossy()
                .to_string();
            let copied = self.copied_path.as_deref() == Some(copy_path_str.as_str());
            action_button(
                ("models-cat-action", idx),
                if copied { "已拷贝" } else { "拷贝路径" },
                false,
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.copy_path(copy_path_str.clone(), cx);
                }),
            )
            .into_any_element()
        };

        surface_card(tokens)
            .id(("models-spec-card", idx))
            .flex_1()
            .min_w_0()
            .px(px(16.0))
            .py(px(14.0))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .overflow_hidden()
                                    .when(is_active, |el| {
                                        el.child(
                                            div()
                                                .w(px(6.0))
                                                .h(px(6.0))
                                                .rounded_full()
                                                .bg(rgba(tokens.status_ok)),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgba(tokens.text_primary))
                                            .overflow_hidden()
                                            .child(rec.display_name),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(tokens.text_muted))
                                    .overflow_hidden()
                                    .child(metadata),
                            ),
                    )
                    .child(action),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgba(tokens.text_secondary))
                    .overflow_hidden()
                    .child(truncate_chars(rec.integration_role, 42)),
            )
            .into_any_element()
    }

    fn render_installed_grid(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        if self.installed.is_empty() {
            return div()
                .w_full()
                .py(px(36.0))
                .px(px(20.0))
                .rounded(px(13.0))
                .bg(rgba(tokens.widget_bg))
                .border_1()
                .border_color(rgba(tokens.hairline))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgba(tokens.text_muted))
                        .child(if self.scanning {
                            "正在扫描本地模型…"
                        } else {
                            "暂无已下载模型"
                        }),
                )
                .child(action_button(
                    "models-empty-rescan",
                    if self.scanning { "扫描中…" } else { "重新扫描" },
                    false,
                    tokens,
                    cx.listener(|this, _, _, cx| this.refresh_all(cx)),
                ))
                .into_any_element();
        }

        let filtered: Vec<LocalModelFile> = self
            .installed
            .iter()
            .filter(|m| self.role_filter.is_none_or(|role| m.role == role))
            .cloned()
            .collect();

        let mut filter_tabs: Vec<AnyElement> = Vec::with_capacity(ModelRole::ALL.len() + 1);
        filter_tabs.push(
            seg_tab(
                "models-role-filter-all",
                "全部",
                self.role_filter.is_none(),
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.role_filter = None;
                    cx.notify();
                }),
            )
            .into_any_element(),
        );
        for (idx, &role) in ModelRole::ALL.iter().enumerate() {
            filter_tabs.push(
                seg_tab(
                    ("models-role-filter", idx),
                    role_short_filter_name(role),
                    self.role_filter == Some(role),
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.role_filter = Some(role);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }

        let body: AnyElement = if filtered.is_empty() {
            div()
                .w_full()
                .py(px(30.0))
                .px(px(20.0))
                .rounded(px(13.0))
                .bg(rgba(tokens.widget_bg))
                .border_1()
                .border_color(rgba(tokens.hairline))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgba(tokens.text_muted))
                        .child("当前类别暂无本地模型"),
                )
                .child(action_button(
                    "models-empty-show-all",
                    "显示全部",
                    false,
                    tokens,
                    cx.listener(|this, _, _, cx| {
                        this.role_filter = None;
                        cx.notify();
                    }),
                ))
                .into_any_element()
        } else {
            let rows: Vec<AnyElement> = filtered
                .chunks(2)
                .enumerate()
                .map(|(row_idx, chunk)| {
                    let mut row = div()
                        .id(("models-inst-row", row_idx))
                        .w_full()
                        .flex()
                        .gap(px(12.0))
                        .children(chunk.iter().enumerate().map(|(col_idx, model)| {
                            let idx = row_idx * 2 + col_idx;
                            self.render_installed_card(idx, model, tokens, cx)
                        }));
                    if chunk.len() == 1 {
                        row = row.child(
                            div()
                                .id(("models-inst-spacer", row_idx))
                                .flex_1()
                                .min_w_0(),
                        );
                    }
                    row.into_any_element()
                })
                .collect();

            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .children(rows)
                .into_any_element()
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(segmented_bar(filter_tabs, tokens)),
            )
            .child(body)
            .into_any_element()
    }

    fn render_installed_card(
        &self,
        idx: usize,
        model: &LocalModelFile,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_active = self.config.is_active_model(model);
        let model_for_btn = model.clone();

        let metadata = if model.quantization == "未标注" {
            format!(
                "{} · {} · {}",
                format_bytes(model.size_bytes),
                model.format.label(),
                role_capability_name(model.role)
            )
        } else {
            format!(
                "{} · {} · {}",
                format_bytes(model.size_bytes),
                model.quantization,
                role_capability_name(model.role)
            )
        };

        let matched_catalog = self.catalog.iter().find(|entry| {
            entry
                .installed_file
                .as_ref()
                .is_some_and(|f| f.path == model.path)
        });
        let display_title = matched_catalog.map_or_else(
            || truncate_chars(&model.name, 32),
            |entry| entry.model.display_name.to_string(),
        );
        let description = matched_catalog.map_or_else(
            || format!("{} 本地模型", model.format.label()),
            |entry| truncate_chars(entry.model.integration_role, 42),
        );

        surface_card(tokens)
            .id(("models-inst-card", idx))
            .flex_1()
            .min_w_0()
            .px(px(16.0))
            .py(px(14.0))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .overflow_hidden()
                                    .when(is_active, |el| {
                                        el.child(
                                            div()
                                                .w(px(6.0))
                                                .h(px(6.0))
                                                .rounded_full()
                                                .bg(rgba(tokens.status_ok)),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgba(tokens.text_primary))
                                            .overflow_hidden()
                                            .child(display_title),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(tokens.text_muted))
                                    .overflow_hidden()
                                    .child(metadata),
                            ),
                    )
                    .child(action_button(
                        ("models-inst-bind", idx),
                        if is_active { "当前默认" } else { "设为默认" },
                        false,
                        tokens,
                        cx.listener(move |this, _, _, cx| {
                            this.toggle_active_model(&model_for_btn, cx);
                        }),
                    )),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgba(tokens.text_secondary))
                    .overflow_hidden()
                    .child(description),
            )
            .into_any_element()
    }

    /// Advanced Settings: one clean Apple-HIG grouped inset card with `1px` hairline row dividers.
    fn render_advanced_settings(
        &self,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let max_cores = self.compute.cpu_cores.clamp(1, 64);

        let unload_tabs: Vec<AnyElement> = IDLE_UNLOAD_PRESETS
            .iter()
            .enumerate()
            .map(|(idx, &(secs, _, _))| {
                let label = match secs {
                    0 => "从不".to_string(),
                    60 => "1 分钟".to_string(),
                    300 => "5 分钟".to_string(),
                    other => models::idle_unload_label(other),
                };
                seg_tab(
                    ("models-adv-unload", idx),
                    label,
                    self.config.idle_unload_secs == secs,
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.config.idle_unload_secs = secs;
                        this.save_config(cx);
                    }),
                )
                .into_any_element()
            })
            .collect();

        let thread_stepper = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(stepper_btn(
                "models-threads-dec",
                "−",
                tokens,
                cx.listener(|this, _, _, cx| {
                    let next = this.config.max_threads.saturating_sub(1).max(1);
                    this.config.set_max_threads(next);
                    this.save_config(cx);
                }),
            ))
            .child(
                div()
                    .w(px(58.0))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(tokens.text_primary))
                    .flex()
                    .justify_center()
                    .child(format!("{} 线程", self.config.max_threads)),
            )
            .child(stepper_btn(
                "models-threads-inc",
                "+",
                tokens,
                cx.listener(move |this, _, _, cx| {
                    let next = (this.config.max_threads + 1).min(max_cores);
                    this.config.set_max_threads(next);
                    this.save_config(cx);
                }),
            ))
            .into_any_element();

        let index_actions = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(action_button(
                "models-adv-rescan",
                if self.scanning { "扫描中…" } else { "重新扫描" },
                false,
                tokens,
                cx.listener(|this, _, _, cx| this.refresh_all(cx)),
            ))
            .child(action_button(
                "models-adv-reset",
                "恢复默认",
                false,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.config = ModelRuntimeConfig::default();
                    this.save_config(cx);
                }),
            ))
            .into_any_element();

        let rows = [
            inset_setting_row(
                "单模型互斥锁",
                "同一时间仅在内存中保留一个大型模型",
                tokens,
                ios_toggle(
                    "models-mutex-toggle",
                    self.config.mutex_lock_enabled,
                    tokens,
                    cx.listener(|this, _, _, cx| {
                        this.config.mutex_lock_enabled = !this.config.mutex_lock_enabled;
                        this.save_config(cx);
                    }),
                )
                .into_any_element(),
            ),
            inset_setting_row(
                "空闲自动卸载",
                "模型闲置超时后自动释放内存",
                tokens,
                segmented_bar(unload_tabs, tokens).into_any_element(),
            ),
            inset_setting_row(
                "推理线程上限",
                format!("本机共 {max_cores} 线程"),
                tokens,
                thread_stepper,
            ),
            inset_setting_row(
                "本地模型索引",
                if self.scanning {
                    "正在扫描本地模型…".to_string()
                } else {
                    format!("已发现 {} 个本地模型", self.installed.len())
                },
                tokens,
                index_actions,
            ),
        ];

        let row_len = rows.len();
        let mut card = div()
            .w_full()
            .rounded(px(13.0))
            .bg(rgba(tokens.widget_bg))
            .border_1()
            .border_color(rgba(tokens.hairline))
            .overflow_hidden()
            .flex()
            .flex_col();

        for (idx, row) in rows.into_iter().enumerate() {
            let mut wrap = div().w_full().child(row);
            if idx + 1 < row_len {
                wrap = wrap.border_b_1().border_color(rgba(tokens.hairline));
            }
            card = card.child(wrap);
        }

        let backend_note: Option<&'static str> = match self.config.backend {
            InferenceBackend::Cuda if !self.compute.has_nvidia_gpu() => {
                Some("当前未检测到 NVIDIA 显卡，运行时将自动回退至处理器推理。")
            }
            InferenceBackend::Vulkan if !self.compute.vulkan_icd_present => {
                Some("当前未检测到 Vulkan 驱动，运行时将自动回退至处理器推理。")
            }
            _ => None,
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(card)
            .children(backend_note.map(|note| {
                div()
                    .pl(px(4.0))
                    .text_size(px(11.5))
                    .text_color(rgba(tokens.text_muted))
                    .child(note)
            }))
            .into_any_element()
    }
}

impl Focusable for ModelsApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_models_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<ModelsApp>>> {
    open_standard_window(
        "本地模型",
        "tandem-models",
        1040.0,
        650.0,
        move |window, cx| ModelsApp::new(store, window, cx),
        cx,
    )
}

impl Render for ModelsApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let controls = state.window_controls_style();
        let store_close = self.store.clone();

        let hardware_summary = self.render_hardware_summary(&tokens, cx);
        let default_slots = self.render_default_slots(&tokens, cx);
        let library_section = self.render_library_section(&tokens, cx);

        let body = div()
            .id("models-main-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .px(px(20.0))
            .py(px(18.0))
            .child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(hardware_summary)
                    .child(default_slots)
                    .child(library_section),
            )
            .into_any_element();

        single_canvas_shell(
            window,
            "models",
            "本地模型",
            controls,
            &tokens,
            None,
            body,
            move |_, window, cx| close_builtin_window(&store_close, catalog::MODELS_ID, window, cx),
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}

fn backend_tab_label(backend: InferenceBackend) -> &'static str {
    match backend {
        InferenceBackend::Auto => "自动",
        InferenceBackend::Cpu => "CPU",
        InferenceBackend::Cuda => "CUDA",
        InferenceBackend::Vulkan => "Vulkan",
    }
}

fn role_capability_name(role: ModelRole) -> &'static str {
    match role {
        ModelRole::Llm => "对话与任务规划",
        ModelRole::Embedding => "文本语义向量",
        ModelRole::Vision => "图像与视觉检索",
        ModelRole::Asr => "语音转写",
    }
}

fn role_short_filter_name(role: ModelRole) -> &'static str {
    match role {
        ModelRole::Llm => "对话",
        ModelRole::Embedding => "向量",
        ModelRole::Vision => "视觉",
        ModelRole::Asr => "语音",
    }
}

fn clean_cpu_name(raw: &str) -> String {
    let stripped = raw
        .replace("(R)", "")
        .replace("(r)", "")
        .replace("(TM)", "")
        .replace("(tm)", "")
        .replace(['®', '™'], "");
    let before_freq = stripped.split(" @ ").next().unwrap_or(&stripped);
    let before_with = before_freq.split(" w/ ").next().unwrap_or(before_freq);
    let collapsed = before_with.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed
        .strip_suffix(" CPU")
        .or_else(|| collapsed.strip_suffix(" Processor"))
        .unwrap_or(&collapsed)
        .trim();
    let final_name = if trimmed.is_empty() {
        raw.trim()
    } else {
        trimmed
    };
    truncate_chars(final_name, 30)
}

fn clean_gpu_name(gpus: &[GpuDevice]) -> String {
    let Some(primary) = gpus.first() else {
        return "多核处理器".to_string();
    };
    let raw = primary.name.trim();
    let base = if let Some((head, tail)) = raw.split_once(" (")
        && (tail.starts_with("0x") || tail.starts_with("card"))
    {
        head.trim()
    } else {
        raw
    };
    let vram_suffix = primary
        .vram_total_bytes
        .filter(|&b| b > 0)
        .map(|b| format!(" · {}", format_bytes(b)))
        .unwrap_or_default();
    truncate_chars(&format!("{base}{vram_suffix}"), 30)
}

fn subtle_text_pill<F>(
    id: impl Into<ElementId>,
    label: &'static str,
    tokens: &ThemeTokens,
    on_click: F,
) -> AnyElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let hover = tokens.pill_hover_bg;
    div()
        .id(id)
        .px(px(10.0))
        .py(px(3.0))
        .rounded_full()
        .bg(rgba(tokens.pill_inactive_bg))
        .border_1()
        .border_color(rgba(tokens.hairline))
        .hover(move |s| s.bg(rgba(hover)))
        .cursor_pointer()
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgba(tokens.text_secondary))
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

fn inset_setting_row(
    title: &'static str,
    subtitle: impl Into<SharedString>,
    tokens: &ThemeTokens,
    control: AnyElement,
) -> AnyElement {
    div()
        .w_full()
        .px(px(18.0))
        .py(px(12.0))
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
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(tokens.text_primary))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgba(tokens.text_muted))
                        .child(subtitle.into()),
                ),
        )
        .child(control)
        .into_any_element()
}

fn stepper_btn<F>(
    id: &'static str,
    label: &'static str,
    tokens: &ThemeTokens,
    on_click: F,
) -> AnyElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let hover_bg = tokens.pill_hover_bg;
    div()
        .id(id)
        .w(px(24.0))
        .h(px(24.0))
        .rounded(px(7.0))
        .bg(rgba(tokens.pill_inactive_bg))
        .border_1()
        .border_color(rgba(tokens.hairline))
        .hover(move |s| s.bg(rgba(hover_bg)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgba(tokens.text_primary))
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = text.chars().take(keep).collect();
    out.push('…');
    out
}
